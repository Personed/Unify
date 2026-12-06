#!/usr/bin/env python3
"""Valida o catálogo curado sem instalar aplicações."""
import argparse
import concurrent.futures
import hashlib
import json
import re
import sys
import urllib.request
from pathlib import Path

HEX64 = re.compile(r"^[0-9a-f]{64}$")
ID = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*(\.[A-Za-z0-9][A-Za-z0-9._-]*)+$")
ARCHES = {"x86_64", "aarch64"}


def fail(errors, message):
    errors.append(message)


def read_object(path, label):
    try:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise SystemExit(f"{label}: JSON inválido: {error}") from None
    if not isinstance(data, dict):
        raise SystemExit(f"{label}: a raiz deve ser um objeto JSON")
    return data


def application_list(document, label, errors):
    entries = document.get("applications")
    if not isinstance(entries, list):
        fail(errors, f"{label}.applications não é lista")
        return []
    objects = []
    for index, entry in enumerate(entries):
        if isinstance(entry, dict):
            objects.append(entry)
        else:
            fail(errors, f"{label}.applications[{index}] deve ser um objeto")
    return objects


def parse_ref(data):
    values = {}
    for line in data.decode("utf-8", errors="strict").splitlines():
        if "=" in line and not line.startswith("["):
            key, value = line.split("=", 1)
            values[key] = value
    return values


def fetch_ref(url):
    request = urllib.request.Request(url, headers={"User-Agent": "Unify-catalog-validation/1"})
    with urllib.request.urlopen(request, timeout=20) as response:
        return response.status, response.read()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("registry", nargs="?", default="registry/official-apps.json")
    parser.add_argument("report", nargs="?", default="registry/official-apps-report.json")
    parser.add_argument("--online", action="store_true", help="rebaixa somente os .flatpakref e confere digest/campos")
    args = parser.parse_args()
    errors = []
    registry = read_object(args.registry, "registro")
    report = read_object(args.report, "relatório")

    if registry.get("schema_version") != 1:
        fail(errors, "registry.schema_version != 1")
    meta = registry.get("registry") or {}
    if meta.get("id") != "org.unify.official" or meta.get("channel") != "stable" or not isinstance(meta.get("revision"), int):
        fail(errors, "metadados do registro incompletos")
    apps = application_list(registry, "registro", errors)
    ids = [app.get("id") for app in apps]
    if len(apps) < 50:
        fail(errors, f"somente {len(apps)} aplicações")
    if len(set(ids)) != len(ids):
        fail(errors, "ids de aplicações duplicados")
    registry_digests = {}
    for app in apps:
        app_id = app.get("id", "<sem id>")
        if not ID.fullmatch(str(app_id)):
            fail(errors, f"{app_id}: id inválido")
        if not app.get("name") or not isinstance(app.get("sources"), list) or len(app["sources"]) != 1:
            fail(errors, f"{app_id}: nome/fontes inválidos")
            continue
        source = app["sources"][0]
        artifact = source.get("artifact") or {}
        digest = ((artifact.get("digest") or {}).get("value") or "")
        arches = artifact.get("architectures") or []
        if source.get("provider") != "flatpak" or artifact.get("format") != "flatpak_ref":
            fail(errors, f"{app_id}: provider/formato inesperado")
        if not str(artifact.get("url", "")).startswith("https://"):
            fail(errors, f"{app_id}: artifact sem HTTPS")
        if not arches or not set(arches).issubset(ARCHES) or len(set(arches)) != len(arches):
            fail(errors, f"{app_id}: arquiteturas inválidas")
        if not HEX64.fullmatch(digest):
            fail(errors, f"{app_id}: digest sha256 inválido")
        else:
            registry_digests[app_id] = digest
        if not (source.get("compatibility") or {}).get("distributions"):
            fail(errors, f"{app_id}: compatibilidade ausente")
        verification = source.get("verification") or {}
        if not str(verification.get("upstream_url", "")).startswith("https://"):
            fail(errors, f"{app_id}: upstream HTTPS ausente")

    if report.get("schema_version") != 1:
        fail(errors, "report.schema_version != 1")
    catalog = report.get("catalog") or {}
    for key in ["generated_at", "responsible", "method", "revision"]:
        if not catalog.get(key):
            fail(errors, f"relatório sem {key}")
    entries = application_list(report, "relatório", errors)
    entry_ids = {entry.get("id") for entry in entries}
    if len(entry_ids) != len(entries):
        fail(errors, "relatório contém ids duplicados")
    if entry_ids != set(ids):
        fail(errors, "relatório e registro não cobrem os mesmos ids")
    for entry in entries:
        entry_id = entry.get("id", "<sem id>")
        if not entry.get("license_declared"):
            fail(errors, f"{entry_id}: licença declarada ausente")
        if entry.get("formats") != ["flatpak_ref"]:
            fail(errors, f"{entry_id}: formatos ausentes/inesperados")
        if not entry.get("architectures"):
            fail(errors, f"{entry_id}: arquiteturas ausentes no relatório")
        official = entry.get("official_source") or {}
        if official.get("flathub_verified") is not True or not official.get("verification_method"):
            fail(errors, f"{entry_id}: verificação oficial ausente")
        if not str(official.get("upstream_url", "")).startswith("https://"):
            fail(errors, f"{entry_id}: fonte primária upstream ausente")
        available = entry.get("verification_available") or {}
        digest = str(available.get("artifact_sha256", ""))
        if not HEX64.fullmatch(digest):
            fail(errors, f"{entry_id}: digest de verificação ausente")
        elif entry_id in registry_digests and digest != registry_digests[entry_id]:
            fail(errors, f"{entry_id}: digest do relatório diverge do registro")
    for pending in report.get("pending") or []:
        if not pending.get("reason"):
            fail(errors, f"pendente {pending.get('id')}: sem motivo")

    if args.online and not errors:
        by_id = {app["id"]: app for app in apps}
        def check(app):
            source = app["sources"][0]
            artifact = source["artifact"]
            status, body = fetch_ref(artifact["url"])
            if status != 200:
                return f"{app['id']}: ref HTTP {status}"
            actual = hashlib.sha256(body).hexdigest()
            if actual != artifact["digest"]["value"]:
                return f"{app['id']}: digest online diverge"
            fields = parse_ref(body)
            if fields.get("Name") != app["id"] or fields.get("Branch") != "stable":
                return f"{app['id']}: campos ref online divergem"
            return None
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            for result in pool.map(check, apps):
                if result:
                    fail(errors, result)

    if errors:
        for error in errors:
            print(f"ERRO: {error}", file=sys.stderr)
        raise SystemExit(1)
    print(f"catálogo válido: {len(apps)} aplicações únicas; pendentes={len(report.get('pending') or [])}; online={args.online}")


if __name__ == "__main__":
    main()
