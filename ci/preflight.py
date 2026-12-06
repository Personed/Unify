#!/usr/bin/env python3
"""Disposable-environment preflight for Unify infrastructure. Standard library only."""
import argparse, json, os, shutil, subprocess, sys, urllib.error, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROBES = {
    "ubuntu": "https://archive.ubuntu.com/ubuntu/dists/noble/Release",
    "debian": "https://deb.debian.org/debian/dists/trixie/Release",
    "fedora": "https://fedora.mirror.constant.com/fedora/linux/releases/44/Everything/x86_64/os/repodata/repomd.xml",
    "arch": "https://geo.mirror.pkgbuild.com/core/os/x86_64/core.db",
    "opensuse": "https://download.opensuse.org/distribution/leap/16.0/repo/oss/repodata/repomd.xml",
}
REQUIRED = {
    "ubuntu": ["apt-get", "dpkg-query", "python3", "curl"],
    "debian": ["apt-get", "dpkg-query", "python3", "curl"],
    "fedora": ["dnf", "rpm", "python3", "curl"],
    "arch": ["pacman", "python3", "curl"],
    "opensuse": ["zypper", "rpm", "python3", "curl"],
}

def command_version(command):
    path = shutil.which(command)
    if not path:
        return {"present": False}
    try:
        out = subprocess.run([path, "--version"], text=True, capture_output=True, timeout=5)
        if out.returncode != 0:
            line = f"version query failed (exit {out.returncode})"
        else:
            lines = (out.stdout or out.stderr).splitlines()
            line = lines[0] if lines else ""
    except Exception as exc:
        line = f"version query failed: {exc.__class__.__name__}"
    return {"present": True, "path": path, "version": line[:160]}

def probe(url):
    request = urllib.request.Request(url, method="HEAD", headers={"User-Agent": "unify-preflight/1"})
    try:
        with urllib.request.urlopen(request, timeout=8) as response:
            return {"ok": 200 <= response.status < 400, "status": response.status, "url": url}
    except urllib.error.HTTPError as exc:
        kind = "proxy_or_mirror_forbidden" if exc.code == 403 else "http_error"
        return {"ok": False, "status": exc.code, "kind": kind, "url": url,
                "message": f"HTTP {exc.code}; respeitar a política de rede e usar ambiente autorizado"}
    except Exception as exc:
        return {"ok": False, "kind": "network_unavailable", "url": url, "message": str(exc)}

def capabilities(proc_root=Path("/proc")):
    pid1 = ""
    try:
        pid1 = (proc_root / "1/comm").read_text().strip()
    except OSError:
        pass
    try:
        namespace_limit = int((proc_root / "sys/user/max_user_namespaces").read_text())
    except (OSError, ValueError):
        namespace_limit = 0
    return {
        "systemd_pid1": pid1 == "systemd",
        "dbus_daemon": shutil.which("dbus-daemon") is not None,
        "polkit_agent": shutil.which("pkttyagent") is not None or shutil.which("polkitd") is not None,
        "user_namespaces": namespace_limit > 0,
    }

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--distro", choices=sorted(PROBES), required=True)
    parser.add_argument("--phase", choices=["development", "production"], default="development")
    parser.add_argument("--network-probe", action="store_true")
    parser.add_argument("--json-out", type=Path)
    args = parser.parse_args()
    environments = json.loads((ROOT / "ci/environments.json").read_text())
    env = next(item for item in environments["inventoryContainers"] if item["distro"] == args.distro)
    blockers = []
    if args.phase == "production":
        blockers.append({"kind":"production_forbidden","message":"estes ambientes são somente de desenvolvimento/validação"})
    commands = {name: command_version(name) for name in REQUIRED[args.distro] + ["docker", "cargo"]}
    missing = [name for name in REQUIRED[args.distro] if not commands[name]["present"]]
    if missing:
        blockers.append({"kind":"missing_tools","tools":missing,"message":"ferramentas necessárias ausentes neste ambiente"})
    free = shutil.disk_usage(ROOT).free // (1024**3)
    if free < 2:
        blockers.append({"kind":"insufficient_disk","free_gib":free,"message":"menos de 2 GiB livres"})
    caps = capabilities()
    network = probe(PROBES[args.distro]) if args.network_probe else {"skipped": True}
    if network.get("ok") is False:
        blockers.append({"kind":network.get("kind"), "status":network.get("status"), "message":network.get("message")})
    report = {
        "schemaVersion": 1,
        "phase": args.phase,
        "distro": args.distro,
        "image": env["image"],
        "mode": env["mode"],
        "imageReferenceRegistered": True,
        "commands": commands,
        "diskFreeGiB": free,
        "capabilities": caps,
        "network": network,
        "policy": environments["policy"],
        "serviceEnvironmentCapable": caps["systemd_pid1"] and caps["dbus_daemon"] and caps["polkit_agent"],
        "blockers": blockers,
        "ok": not blockers,
    }
    text = json.dumps(report, indent=2, ensure_ascii=False)
    if args.json_out:
        args.json_out.write_text(text + "\n")
    print(text)
    return 0 if not blockers else 1

if __name__ == "__main__":
    sys.exit(main())
