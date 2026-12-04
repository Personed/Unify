#!/usr/bin/env python3
"""Run the controlled failure-injection fixture and print a JSON evidence report."""

import argparse
import errno
import hashlib
import json
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

from harness import AuthorizationFixture, FailureHarness, RestartProbe, cancellation_outcome


def artifact_digest(value: str) -> str:
    path = Path(value)
    if path.is_file():
        digest = hashlib.sha256()
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        return digest.hexdigest()
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def run(artifact: str) -> dict:
    with tempfile.TemporaryDirectory() as temporary:
        harness = FailureHarness(Path(temporary))
        harness.create_fixture()
        before = harness.snapshot()
        state_before = harness.state_digest()
        results = {}

        preexisting = harness.locks / "preexisting.lock"
        preexisting.write_text("não remover", encoding="utf-8")
        with harness.external_lock() as lock:
            results["external_lock"] = {"injected": lock.exists()}
        results["external_lock"]["removed_owned_lock"] = not lock.exists()
        results["external_lock"]["preexisting_preserved"] = preexisting.read_text(encoding="utf-8") == "não remover"

        with harness.interrupted_network() as url:
            try:
                urllib.request.urlopen(url, timeout=2)
                interrupted = False
            except (OSError, urllib.error.URLError):
                interrupted = True
        results["network_interruption"] = {"observed": interrupted}

        try:
            harness.write_probe(harness.disk_full_target(), b"x" * 4096)
            enospc = False
        except OSError as error:
            enospc = error.errno == errno.ENOSPC
        results["disk_full"] = {"enospc": enospc}

        plan = harness.attest_plan()
        harness.validate_plan(plan)
        harness.mutate_native_state()
        try:
            harness.validate_plan(plan)
            stale_rejected = False
        except ValueError as error:
            stale_rejected = "plano obsoleto" in str(error)
        results["stale_plan"] = {"rejected": stale_rejected}

        policy = AuthorizationFixture(allowed={"update"}, denied={"install"})
        results["authorization_denied"] = {
            "authorized": policy.authorize("update"),
            "denied": policy.authorize("install"),
            "challenge": policy.authorize("remove"),
        }

        results["cancellation_phase"] = {
            "queued_before_provider_start": cancellation_outcome("queued", "before_provider_start"),
            "transaction_before_provider_start": cancellation_outcome("provider_transaction", "before_provider_start"),
            "transaction_cooperative": cancellation_outcome("provider_transaction", "cooperative"),
        }

        probe = RestartProbe(harness.root)
        try:
            probe.start()
            probe.kill()
            probe.start()
            probe.stop()
        finally:
            probe.stop()
        results["restart"] = {
            "starts": probe.restart_count(),
            "success_marker_absent": not (harness.root / "success").exists(),
        }

        harness.assert_user_data_preserved(before)
        checks = [
            results["external_lock"]["injected"],
            results["external_lock"]["removed_owned_lock"],
            results["external_lock"]["preexisting_preserved"],
            results["network_interruption"]["observed"],
            results["disk_full"]["enospc"],
            results["stale_plan"]["rejected"],
            results["authorization_denied"]["denied"] == "denied",
            results["cancellation_phase"]["transaction_before_provider_start"] == "rejected",
            results["restart"]["starts"] == 2,
            results["restart"]["success_marker_absent"],
        ]
        return {
            "schemaVersion": 1,
            "artifact": {"reference": artifact, "sha256": artifact_digest(artifact)},
            "result": "passed" if all(checks) else "failed",
            "stateDigestBefore": state_before,
            "stateDigestAfter": harness.state_digest(),
            "userDataPreserved": True,
            "scenarios": results,
            "note": "fixture controlada; não aprova provider nem capability",
        }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("artifact", help="arquivo ou referência da candidato/artefato exercido")
    args = parser.parse_args()
    print(json.dumps(run(args.artifact), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
