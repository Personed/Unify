#!/usr/bin/env python3
"""Mede a CLI do Unify com inventários descartáveis, em Linux."""
import argparse
import hashlib
import json
import math
import os
import platform
import re
import statistics
import subprocess
import tempfile
from pathlib import Path

APPIMAGE_HEADER = b"\x7fELF\x02\x01\x01\0AI\x02"
FIXTURE_PREFIX = "UnifyBench"


def positive_int(value):
    number = int(value)
    if number < 1:
        raise argparse.ArgumentTypeError("informe um inteiro positivo")
    return number


def git_sha(value):
    if not re.fullmatch(r"[0-9a-f]{40}", value):
        raise argparse.ArgumentTypeError("informe o SHA Git completo do build")
    return value


def run_cli(monitor, binary, environment, database, command, *arguments):
    metrics = database.parent / "metrics.txt"
    invocation = [monitor, metrics, binary, "--db", database, "--json", command, *arguments]
    result = subprocess.run(invocation, env=environment, capture_output=True)
    if result.returncode != 0:
        detail = (result.stderr.strip() or result.stdout.strip())[:2048].decode(errors="replace")
        raise RuntimeError(f"{command} retornou {result.returncode}. {detail}")
    reply = json.loads(result.stdout)

    contract = reply.get("contract", {})
    if (
        contract.get("name") != "unify.cli"
        or contract.get("version") != 1
        or reply.get("command") != command
        or reply.get("status") != "ok"
        or reply.get("errors") != []
    ):
        raise RuntimeError(f"{command} produziu uma resposta incompatível ou parcial")
    elapsed_ms, cpu_ms, peak_rss_kib = metrics.read_text().split()
    sample = {
        "elapsed_ms": float(elapsed_ms),
        "cpu_ms": float(cpu_ms),
        "peak_rss_kib": int(peak_rss_kib),
    }
    return reply["data"], sample


def scan_sources(data, expected):
    sources = [
        {**row["source"], "status": row["status"], "installations": row.get("installations")}
        for row in data["sources"]
    ]
    images = [
        row for row in sources if row["provider"] == "appimage" and row["scope"] == "user"
    ]
    if len(images) != 1 or images[0]["status"] != "updated" or images[0]["installations"] != expected:
        raise RuntimeError(f"o scan deve encontrar {expected} AppImages sintéticas")
    return sources


def summarize(samples):
    summary = {}
    for metric in samples[0]:
        ordered = sorted(sample[metric] for sample in samples)
        summary[metric] = {
            "median": round(statistics.median(ordered), 3),
            "p95": ordered[math.ceil(0.95 * len(ordered)) - 1],
        }
    return {"samples": samples, "summary": summary}


def benchmark(monitor, binary, root, count, samples, watch_samples, watch_cycles, poll_ms):
    home = root / "home"
    images = root / "images"
    home.mkdir()
    images.mkdir()
    environment = dict(os.environ, HOME=str(home), LC_ALL="C")
    for key in ("DATA_HOME", "DATA_DIRS", "CONFIG_HOME", "CONFIG_DIRS", "CACHE_HOME", "STATE_HOME"):
        path = root / key.lower()
        path.mkdir()
        environment[f"XDG_{key}"] = str(path)

    for index in range(count):
        path = images / f"{FIXTURE_PREFIX}{index:05d}.AppImage"
        path.write_bytes(APPIMAGE_HEADER + index.to_bytes(8, "big"))

    warm_database = root / "warm.sqlite3"
    scan_arguments = ("--appimage-dir", images)
    query = f"{FIXTURE_PREFIX}{count // 2:05d}"
    seeded, _ = run_cli(monitor, binary, environment, warm_database, "scan", *scan_arguments)
    providers = scan_sources(seeded, count)
    scenarios = ("doctor_cold", "doctor_warm", "scan_cold", "scan_warm", "search_warm", "watch_static")
    measurements = {scenario: [] for scenario in scenarios}

    for index in range(samples):
        for scenario, database, minimum in (
            ("doctor_cold", root / f"cold-doctor-{index}.sqlite3", 0),
            ("doctor_warm", warm_database, count),
        ):
            data, sample = run_cli(monitor, binary, environment, database, "doctor")
            if data["integrity_check"] != ["ok"] or data["installation_count"] < minimum:
                raise RuntimeError("inventário incompatível com a verificação de integridade")
            measurements[scenario].append(sample)

        for scenario, database in (
            ("scan_cold", root / f"cold-scan-{index}.sqlite3"),
            ("scan_warm", warm_database),
        ):
            data, sample = run_cli(monitor, binary, environment, database, "scan", *scan_arguments)
            if scan_sources(data, count) != providers:
                raise RuntimeError("as fontes do ambiente mudaram durante a coleta")
            measurements[scenario].append(sample)

        data, sample = run_cli(monitor, binary, environment, warm_database, "search", query.lower())
        if [row["application"]["name"] for row in data["applications"]] != [query]:
            raise RuntimeError("a busca deve encontrar exatamente o aplicativo sintético esperado")
        measurements["search_warm"].append(sample)

    for _ in range(watch_samples):
        data, sample = run_cli(
            monitor, binary, environment, warm_database, "watch", *scan_arguments,
            "--max-cycles", str(watch_cycles), "--poll-interval-ms", str(poll_ms),
        )
        if (
            data["cycles_completed"] != watch_cycles
            or data["cancelled"]
            or data["events_observed"]
            or data["dropped_events"]
            or data["reconciliations"]
            or data["reconciliation_failures"]
            or data["limit_observations"]
        ):
            raise RuntimeError("o observador não completou a janela estática esperada")
        if scan_sources(data["last_scan"], count) != providers:
            raise RuntimeError("o observador encontrou fontes diferentes do scan inicial")
        measurements["watch_static"].append(sample)

    return {
        "appimages": count,
        "providers": providers,
        "metrics": {name: summarize(values) for name, values in measurements.items()},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="caminho do executável unify")
    parser.add_argument("--commit", type=git_sha, required=True, help="SHA do build medido")
    parser.add_argument("--sizes", nargs="+", type=positive_int, default=[50, 500])
    parser.add_argument("--samples", type=positive_int, default=10)
    parser.add_argument("--watch-samples", type=positive_int, default=3)
    parser.add_argument("--watch-cycles", type=positive_int, default=3)
    parser.add_argument("--poll-ms", type=positive_int, default=2000)
    args = parser.parse_args()
    if platform.system() != "Linux":
        parser.error("a medição de RSS e os providers exigem Linux")

    binary = args.binary.resolve(strict=True)
    with binary.open("rb") as contents:
        digest = hashlib.file_digest(contents, "sha256").hexdigest()
    version = subprocess.run([binary, "--version"], check=True, text=True, capture_output=True).stdout.strip()
    release = platform.freedesktop_os_release()
    output = {
        "schema_version": 1,
        "build": {"commit": args.commit, "version": version, "sha256": digest},
        "environment": {
            "distribution": release.get("ID"),
            "distribution_version": release.get("VERSION_ID"),
            "kernel": platform.release(),
            "architecture": platform.machine(),
            "python": platform.python_version(),
            "logical_cpus_available": len(os.sched_getaffinity(0)),
        },
        "settings": {
            "samples": args.samples,
            "watch_samples": args.watch_samples,
            "watch_cycles": args.watch_cycles,
            "poll_ms": args.poll_ms,
        },
        "datasets": [],
    }
    with tempfile.TemporaryDirectory(prefix="unify-benchmark-") as scratch:
        root = Path(scratch)
        monitor = root / "benchmark_process"
        source = Path(__file__).with_name("benchmark_process.c")
        subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                        source, "-o", monitor], check=True)
        for index, count in enumerate(args.sizes):
            dataset = root / str(index)
            dataset.mkdir()
            output["datasets"].append(
                benchmark(
                    monitor, binary, dataset, count, args.samples,
                    args.watch_samples, args.watch_cycles, args.poll_ms,
                )
            )
    print(json.dumps(output, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
