#!/usr/bin/env python3
"""Revisa uma amostra diversa do catálogo contra fontes primárias, sem instalar apps."""
import json
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

SAMPLE = [
    "org.mozilla.firefox",
    "com.brave.Browser",
    "io.github.kolunmi.Bazaar",
    "org.telegram.desktop",
    "com.obsproject.Studio",
    "org.gimp.GIMP",
    "org.mozilla.thunderbird",
    "org.freecad.FreeCAD",
]

def status(url):
    req = urllib.request.Request(url, headers={"User-Agent": "Unify-catalog-review/1"})
    try:
        with urllib.request.urlopen(req, timeout=20) as response:
            return response.status, response.geturl()
    except Exception as error:
        return None, str(error)

def main():
    registry = json.loads(Path("registry/official-apps.json").read_text())
    report = json.loads(Path("registry/official-apps-report.json").read_text())
    apps = {app["id"]: app for app in registry["applications"]}
    entries = {entry["id"]: entry for entry in report["applications"]}
    rows = []
    for app_id in SAMPLE:
        app = apps[app_id]
        entry = entries[app_id]
        artifact = app["sources"][0]["artifact"]
        upstream_status, upstream_final = status(entry["official_source"]["upstream_url"])
        ref_status, ref_final = status(artifact["url"])
        appstream_status, _ = status(entry["primary_sources"][1])
        checks = {
            "registry_digest_matches_report": artifact["digest"]["value"] == entry["verification_available"]["artifact_sha256"],
            "license_present": bool(entry["license_declared"]),
            "flathub_verified": entry["official_source"]["flathub_verified"] is True,
            "upstream_https": entry["official_source"]["upstream_url"].startswith("https://"),
        }
        rows.append({
            "id": app_id,
            "license": entry["license_declared"],
            "verification_method": entry["official_source"]["verification_method"],
            "upstream_status": upstream_status,
            "upstream_final_url": upstream_final,
            "appstream_status": appstream_status,
            "flatpakref_status": ref_status,
            "flatpakref_final_url": ref_final,
            "checks": checks,
        })
        if not all(checks.values()) or appstream_status != 200 or ref_status != 200:
            raise SystemExit(f"amostra falhou em {app_id}: {rows[-1]}")
    output = {
        "schema_version": 1,
        "reviewed_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "reviewer": "Devin",
        "method": "Amostra diversa cobrindo métodos manual/website/login_provider; conferência de correspondência registro/relatório, licença, verificação Flathub e acesso HTTPS às fontes primárias. Nenhuma aplicação instalada.",
        "sample_size": len(rows),
        "rows": rows,
    }
    Path("registry/official-apps-review.json").write_text(json.dumps(output, indent=2, ensure_ascii=False) + "\n")
    print(f"amostra revisada: {len(rows)} entradas")

if __name__ == "__main__":
    main()
