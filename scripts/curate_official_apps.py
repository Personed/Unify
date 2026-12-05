#!/usr/bin/env python3
"""Gera o catálogo curado de aplicações oficiais verificadas.

Usa somente biblioteca padrão e não instala aplicações. A fonte primária é a API
pública do Flathub mais o arquivo .flatpakref servido pelo repositório oficial.
"""
import argparse
import hashlib
import json
import re
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

POPULAR_URL = "https://flathub.org/api/v2/collection/popular"
APPSTREAM_URL = "https://flathub.org/api/v2/appstream/{}"
REF_URL = "https://dl.flathub.org/repo/appstream/{}.flatpakref"
APP_ID = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*(\.[A-Za-z0-9][A-Za-z0-9._-]*)+$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")
ALLOWED_ARCHES = {"x86_64", "aarch64"}


def fetch(url, timeout=20):
    request = urllib.request.Request(url, headers={"User-Agent": "Unify-catalog-curation/1"})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.status, response.read()


def fetch_json(url):
    status, body = fetch(url)
    if status != 200:
        raise ValueError(f"HTTP {status}")
    return json.loads(body.decode("utf-8"))


def valid_app_id(value):
    return bool(APP_ID.fullmatch(value or "")) and ".." not in value


def parse_flatpak_ref(data):
    values = {}
    for line in data.decode("utf-8", errors="strict").splitlines():
        if "=" in line and not line.startswith("["):
            key, value = line.split("=", 1)
            values[key] = value
    return values


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--limit", type=int, default=50)
    parser.add_argument("--output", default="registry/official-apps.json")
    parser.add_argument("--report", default="registry/official-apps-report.json")
    parser.add_argument("--responsible", default="Devin")
    parser.add_argument("--generated-at", default=None)
    args = parser.parse_args()
    if args.limit < 50:
        raise SystemExit("--limit deve ser pelo menos 50")

    generated_at = args.generated_at or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    now_epoch = int(time.time())
    popular = fetch_json(POPULAR_URL)
    hits = popular.get("hits", [])
    selected = []
    pending = []
    seen = set()

    for hit in hits:
        if len(selected) >= args.limit:
            break
        app_id = hit.get("app_id") or ""
        entry = {
            "id": app_id,
            "name": hit.get("name"),
            "reason": None,
            "popular_url": POPULAR_URL,
            "appstream_url": APPSTREAM_URL.format(app_id),
        }
        def reject(reason):
            item = dict(entry)
            item["reason"] = reason
            pending.append(item)

        if not valid_app_id(app_id):
            reject("identidade inválida")
            continue
        if app_id in seen:
            reject("aplicação duplicada")
            continue
        if hit.get("type") != "desktop-application":
            reject("não é aplicação desktop")
            continue
        if hit.get("verification_verified") is not True:
            reject("fonte upstream não verificada pelo Flathub")
            continue
        license_value = (hit.get("project_license") or "").strip()
        if not license_value:
            reject("licença declarada ausente")
            continue
        arches = sorted(set(hit.get("arches") or []))
        if not arches or not set(arches).issubset(ALLOWED_ARCHES):
            reject("arquiteturas ausentes ou fora do contrato")
            continue
        try:
            appstream = fetch_json(APPSTREAM_URL.format(app_id))
        except Exception as error:
            reject(f"appstream indisponível: {error}")
            continue
        metadata = appstream.get("metadata") or {}
        if metadata.get("flathub::verification::verified") is not True:
            reject("metadados AppStream não confirmam verificação Flathub")
            continue
        upstream = ((appstream.get("urls") or {}).get("homepage") or "").strip()
        if not upstream.startswith("https://"):
            reject("homepage upstream HTTPS ausente")
            continue
        ref_url = REF_URL.format(app_id)
        try:
            status, ref_body = fetch(ref_url)
        except Exception as error:
            reject(f"flatpakref indisponível: {error}")
            continue
        if status != 200:
            reject(f"flatpakref HTTP {status}")
            continue
        try:
            ref_fields = parse_flatpak_ref(ref_body)
        except Exception as error:
            reject(f"flatpakref inválido: {error}")
            continue
        if ref_fields.get("Name") != app_id:
            reject("flatpakref Name diverge da identidade")
            continue
        if ref_fields.get("Branch") != "stable":
            reject("flatpakref não está no branch stable")
            continue
        if not ref_fields.get("RuntimeRepo", "").startswith("https://"):
            reject("RuntimeRepo HTTPS ausente")
            continue
        digest = hashlib.sha256(ref_body).hexdigest()
        if not HEX64.fullmatch(digest):
            reject("digest inválido")
            continue
        seen.add(app_id)
        selected.append({
            "hit": hit,
            "appstream": appstream,
            "upstream": upstream,
            "license": license_value,
            "arches": arches,
            "ref_url": ref_url,
            "digest": digest,
            "ref_bytes": len(ref_body),
        })

    if len(selected) < args.limit:
        for item in pending:
            print(f"pendente: {item['id']}: {item['reason']}", file=sys.stderr)
        raise SystemExit(f"somente {len(selected)} aplicações elegíveis; mínimo {args.limit}")

    applications = []
    report_entries = []
    for index, item in enumerate(selected, 1):
        hit = item["hit"]
        appstream = item["appstream"]
        app_id = hit["app_id"]
        source_id = f"{app_id}.flathub.stable"
        artifact_id = f"{app_id}.flatpakref.{hit['arches'][0]}"
        verification_meta = appstream.get("metadata") or {}
        verification_timestamp = verification_meta.get("flathub::verification::timestamp")
        try:
            verification_at = datetime.fromtimestamp(int(verification_timestamp), timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ") if verification_timestamp else None
        except Exception:
            verification_at = None
        applications.append({
            "id": app_id,
            "name": hit.get("name") or appstream.get("name") or app_id,
            "summary": hit.get("summary") or appstream.get("summary") or "Aplicação desktop verificada no Flathub",
            "sources": [{
                "id": source_id,
                "channel": "stable",
                "provider": "flatpak",
                "artifact": {
                    "id": artifact_id,
                    "format": "flatpak_ref",
                    "url": item["ref_url"],
                    "architectures": item["arches"],
                    "digest": {"algorithm": "sha256", "value": item["digest"]},
                },
                "compatibility": {
                    "distributions": ["archlinux", "ubuntu"],
                    "min_registry_schema": 1,
                    "notes": "Compatibilidade conservadora com plataformas Flatpak já validadas pelo Unify; não é validação funcional do aplicativo em cada distribuição.",
                },
                "limits": {
                    "max_download_bytes": 1048576,
                    "connect_timeout_seconds": 20,
                    "read_timeout_seconds": 60,
                    "max_redirects": 3,
                },
                "verification": {
                    "upstream_url": item["upstream"],
                    "metadata_expires_at": now_epoch + 90 * 24 * 3600,
                    "require_signature": False,
                },
            }],
        })
        report_entries.append({
            "rank": index,
            "id": app_id,
            "name": hit.get("name") or appstream.get("name") or app_id,
            "license_declared": item["license"],
            "formats": ["flatpak_ref"],
            "architectures": item["arches"],
            "compatibility": {
                "distributions": ["archlinux", "ubuntu"],
                "scope": "formato/fonte Flatpak; aplicativo não instalado na curadoria",
            },
            "official_source": {
                "kind": "flathub_verified_flatpakref",
                "artifact_url": item["ref_url"],
                "upstream_url": item["upstream"],
                "flathub_verified": True,
                "verification_method": verification_meta.get("flathub::verification::method") or hit.get("verification_method"),
                "verification_timestamp": verification_at,
                "login_name": verification_meta.get("flathub::verification::login_name"),
                "login_provider": verification_meta.get("flathub::verification::login_provider"),
                "website": verification_meta.get("flathub::verification::website"),
            },
            "verification_available": {
                "artifact_sha256": item["digest"],
                "artifact_bytes": item["ref_bytes"],
                "registry_signature": "pendente: sem chave operacional oficial do mantenedor nesta fatia; digest do artifact e verificação Flathub são a verificação disponível",
                "flatpakref_checks": ["HTTP 200 HTTPS", "Name==id", "Branch=stable", "RuntimeRepo HTTPS"],
            },
            "primary_sources": [POPULAR_URL, APPSTREAM_URL.format(app_id), item["ref_url"]],
        })

    registry = {
        "schema_version": 1,
        "registry": {
            "id": "org.unify.official",
            "channel": "stable",
            "revision": 1,
            "expires_at": now_epoch + 90 * 24 * 3600,
        },
        "applications": applications,
    }
    report = {
        "schema_version": 1,
        "catalog": {
            "id": "org.unify.official.curated",
            "revision": 1,
            "generated_at": generated_at,
            "responsible": args.responsible,
            "method": "Selecionar as primeiras aplicações desktop da coleção popular do Flathub que estejam marcadas como verificadas, tenham licença declarada, arquiteturas suportadas, homepage HTTPS e .flatpakref íntegro; baixar somente metadados/ref, sem instalar aplicações.",
            "minimum_unique_applications": args.limit,
        },
        "applications": report_entries,
        "pending": pending,
    }

    output = Path(args.output)
    report_path = Path(args.report)
    output.parent.mkdir(parents=True, exist_ok=True)
    report_path.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(registry, indent=2, ensure_ascii=False) + "\n")
    report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(f"curadoria gerada: {len(applications)} aplicações; pendentes={len(pending)}")


if __name__ == "__main__":
    main()
