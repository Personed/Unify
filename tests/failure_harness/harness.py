"""Controlled fault-injection primitives for disposable Unify validation fixtures.

The harness never removes pre-existing native locks and never writes outside the
fixture root except when a test explicitly writes to /dev/full.
"""

from __future__ import annotations

import contextlib
import errno
import hashlib
import json
import os
import signal
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


@dataclass
class PlanAttestation:
    state_digest: str
    expires_at: float


class InterruptedTCPServer(socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def server_bind(self):
        super().server_bind()
        self.port = self.server_address[1]


class ResetHandler(socketserver.BaseRequestHandler):
    def handle(self):
        with contextlib.suppress(OSError):
            self.request.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\0" * 8)
        self.request.close()


class FailureHarness:
    def __init__(self, root: Path):
        self.root = root
        self.native = root / "native"
        self.home = root / "home" / "user"
        self.locks = root / "locks"
        for directory in (self.native, self.home, self.locks):
            directory.mkdir(parents=True, exist_ok=True)

    def create_fixture(self) -> None:
        (self.native / "installed.json").write_text(
            json.dumps({"packages": {"fixture-app": "1.0"}}, sort_keys=True), encoding="utf-8"
        )
        (self.home / "important-data.txt").write_text("dados do usuário preservados\n", encoding="utf-8")

    def state_digest(self) -> str:
        return sha256_file(self.native / "installed.json")

    def snapshot(self) -> dict[str, str]:
        return {
            str(path.relative_to(self.root)): sha256_file(path)
            for path in sorted(self.root.rglob("*"))
            if path.is_file()
        }

    def assert_user_data_preserved(self, before: dict[str, str]) -> None:
        key = "home/user/important-data.txt"
        assert before.get(key) == self.snapshot().get(key), "dados do usuário foram alterados"

    @contextlib.contextmanager
    def external_lock(self, name: str = "native.lock"):
        path = self.locks / name
        if path.exists():
            raise FileExistsError(f"lock externo já existia; não será removido: {path}")
        path.write_text(str(os.getpid()), encoding="ascii")
        try:
            yield path
        finally:
            path.unlink()

    @contextlib.contextmanager
    def interrupted_network(self):
        server = InterruptedTCPServer(("127.0.0.1", 0), ResetHandler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.port}/"
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)

    def disk_full_target(self) -> Path:
        path = Path("/dev/full")
        if not path.exists():
            raise FileNotFoundError("/dev/full indisponível neste ambiente")
        return path

    def write_probe(self, path: Path, payload: bytes) -> None:
        with path.open("wb") as handle:
            handle.write(payload)

    def attest_plan(self, ttl_seconds: float = 60) -> PlanAttestation:
        return PlanAttestation(self.state_digest(), time.time() + ttl_seconds)

    def validate_plan(self, plan: PlanAttestation) -> None:
        if time.time() >= plan.expires_at:
            raise ValueError("plano expirado")
        if self.state_digest() != plan.state_digest:
            raise ValueError("plano obsoleto: estado nativo mudou")

    def mutate_native_state(self) -> None:
        path = self.native / "installed.json"
        data = json.loads(path.read_text(encoding="utf-8"))
        data["packages"]["other"] = "2.0"
        path.write_text(json.dumps(data, sort_keys=True), encoding="utf-8")


class AuthorizationFixture:
    """Deterministic policy fixture; real Polkit proof remains a provider matrix item."""

    def __init__(self, allowed: set[str] | None = None, denied: set[str] | None = None):
        self.allowed = allowed or set()
        self.denied = denied or set()

    def authorize(self, action: str) -> str:
        if action in self.allowed:
            return "authorized"
        if action in self.denied:
            return "denied"
        return "challenge_required"


def cancellation_outcome(phase: str, capability: str) -> str:
    if phase in {"queued", "validating", "dispatching"} and capability != "not_supported":
        return "cancelled"
    if phase in {"provider_transaction", "verifying"}:
        if capability == "cooperative":
            return "deferred"
        return "rejected"
    return "rejected"


class RestartProbe:
    def __init__(self, root: Path):
        self.root = root
        self.journal = root / "restart-probe.log"
        self.process: subprocess.Popen[str] | None = None

    def start(self) -> None:
        code = (
            "import sys,pathlib,time; p=pathlib.Path(sys.argv[1]);"
            "p.open('a').write('start\\n');"
            "time.sleep(30)"
        )
        before = self.restart_count()
        self.process = subprocess.Popen(
            [sys.executable, "-c", code, str(self.journal)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        deadline = time.time() + 2
        while self.restart_count() == before and time.time() < deadline:
            time.sleep(0.01)
        if self.restart_count() == before:
            raise RuntimeError("probe não registrou inicialização")

    def kill(self) -> None:
        assert self.process is not None
        self.process.send_signal(signal.SIGKILL)
        self.process.wait(timeout=5)

    def restart_count(self) -> int:
        if not self.journal.exists():
            return 0
        return self.journal.read_text(encoding="utf-8").count("start")

    def stop(self) -> None:
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=5)
