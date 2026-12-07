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
MAX_REVISION = 2**64 - 1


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


def object_value(value, label, errors):
    if isinstance(value, dict):
        return value
    fail(errors, f"{label} deve ser um objeto")
    return {}


def application_list(document, label, errors):
    entries = document.get("applications")
    if not isinstance(entries, list):
        fail(errors, f"{label}.applications não é lista")
        return []
    objects = []
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict):
            fail(errors, f"{label}.applications[{index}] deve ser um objeto")
            continue
        app_id = entry.get("id")
        if not isinstance(app_id, str) or not ID.fullmatch(app_id):
            fail(errors, f"{label}.applications[{index}].id inválido")
            continue
        objects.append(entry)
    return objects


def architecture_set(value):
    if not isinstance(value, list) or not value:
        return None
    if any(not isinstance(arch, str) or arch not in ARCHES for arch in value):
        return None
    architectures = set(value)
    return architectures if len(architectures) == len(value) else None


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

    schema_version = registry.get("schema_version")
    if type(schema_version) is not int or schema_version != 1:
        fail(errors, "registry.schema_version != 1")
    meta = object_value(registry.get("registry"), "registro.registry", errors)
    if meta.get("id") != "org.unify.official" or meta.get("channel") != "stable":
        fail(errors, "metadados do registro incompletos")
    registry_revision = meta.get("revision")
    if type(registry_revision) is not int or not 1 <= registry_revision <= MAX_REVISION:
        fail(errors, "revisão do registro inválida")
        registry_revision = None
    apps = application_list(registry, "registro", errors)
    ids = [app["id"] for app in apps]
    if len(apps) < 50:
        fail(errors, f"somente {len(apps)} aplicações")
    if len(set(ids)) != len(ids):
        fail(errors, "ids de aplicações duplicados")
    registry_digests = {}
    registry_architectures = {}
    for app in apps:
        app_id = app["id"]
        if not app.get("name") or not isinstance(app.get("sources"), list) or len(app["sources"]) != 1:
            fail(errors, f"{app_id}: nome/fontes inválidos")
            continue
        source = object_value(app["sources"][0], f"{app_id}.sources[0]", errors)
        artifact = object_value(source.get("artifact"), f"{app_id}.artifact", errors)
        digest_info = object_value(artifact.get("digest"), f"{app_id}.artifact.digest", errors)
        digest = digest_info.get("value")
        arches = architecture_set(artifact.get("architectures"))
        if source.get("provider") != "flatpak" or artifact.get("format") != "flatpak_ref":
            fail(errors, f"{app_id}: provider/formato inesperado")
        if not str(artifact.get("url", "")).startswith("https://"):
            fail(errors, f"{app_id}: artifact sem HTTPS")
        if arches is None:
            fail(errors, f"{app_id}: arquiteturas inválidas")
        else:
            registry_architectures[app_id] = arches
        if not isinstance(digest, str) or not HEX64.fullmatch(digest):
            fail(errors, f"{app_id}: digest sha256 inválido")
        else:
            registry_digests[app_id] = digest
        compatibility = object_value(source.get("compatibility"), f"{app_id}.compatibility", errors)
        if not compatibility.get("distributions"):
            fail(errors, f"{app_id}: compatibilidade ausente")
        verification = object_value(source.get("verification"), f"{app_id}.verification", errors)
        if not str(verification.get("upstream_url", "")).startswith("https://"):
            fail(errors, f"{app_id}: upstream HTTPS ausente")

    schema_version = report.get("schema_version")
    if type(schema_version) is not int or schema_version != 1:
        fail(errors, "report.schema_version != 1")
    catalog = object_value(report.get("catalog"), "relatório.catalog", errors)
    for key in ["generated_at", "responsible", "method"]:
        if not catalog.get(key):
            fail(errors, f"relatório sem {key}")
    report_revision = catalog.get("revision")
    if type(report_revision) is not int or not 1 <= report_revision <= MAX_REVISION:
        fail(errors, "revisão do relatório inválida")
    elif registry_revision is not None and report_revision != registry_revision:
        fail(errors, "revisão do relatório diverge do registro")
    entries = application_list(report, "relatório", errors)
    entry_ids = {entry["id"] for entry in entries}
    if len(entry_ids) != len(entries):
        fail(errors, "relatório contém ids duplicados")
    if entry_ids != set(ids):
        fail(errors, "relatório e registro não cobrem os mesmos ids")
    for entry in entries:
        entry_id = entry["id"]
        if not entry.get("license_declared"):
            fail(errors, f"{entry_id}: licença declarada ausente")
        if entry.get("formats") != ["flatpak_ref"]:
            fail(errors, f"{entry_id}: formatos ausentes/inesperados")
        arches = architecture_set(entry.get("architectures"))
        if arches is None:
            fail(errors, f"{entry_id}: arquiteturas inválidas no relatório")
        elif entry_id in registry_architectures and arches != registry_architectures[entry_id]:
            fail(errors, f"{entry_id}: arquiteturas do relatório divergem do registro")
        official = object_value(entry.get("official_source"), f"{entry_id}.official_source", errors)
        if official.get("flathub_verified") is not True or not official.get("verification_method"):
            fail(errors, f"{entry_id}: verificação oficial ausente")
        if not str(official.get("upstream_url", "")).startswith("https://"):
            fail(errors, f"{entry_id}: fonte primária upstream ausente")
        available = object_value(entry.get("verification_available"), f"{entry_id}.verification_available", errors)
        digest = available.get("artifact_sha256")
        if not isinstance(digest, str) or not HEX64.fullmatch(digest):
            fail(errors, f"{entry_id}: digest de verificação ausente")
        elif entry_id in registry_digests and digest != registry_digests[entry_id]:
            fail(errors, f"{entry_id}: digest do relatório diverge do registro")
    pending_items = report.get("pending")
    if pending_items is not None and not isinstance(pending_items, list):
        fail(errors, "relatório.pending não é lista")
        pending_items = []
    for index, pending in enumerate(pending_items or []):
        if not isinstance(pending, dict):
            fail(errors, f"relatório.pending[{index}] deve ser um objeto")
            continue
        if not pending.get("reason"):
            fail(errors, f"pendente {pending.get('id')}: sem motivo")

    if args.online and not errors:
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
    print(f"catálogo válido: {len(apps)} aplicações únicas; pendentes={len(pending_items or [])}; online={args.online}")


if __name__ == "__main__":
    main()
