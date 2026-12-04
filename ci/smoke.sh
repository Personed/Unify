#!/usr/bin/env bash
set -euo pipefail

distro=${1:?informe ubuntu, fedora ou arch}
bin=${2:?informe o caminho do binário unify}
mode=${3:-native}
case "$distro" in
    ubuntu) provider=apt ; version=$(dpkg-query -W -f='${Version}' bash) ;;
    debian) provider=apt ; version=$(dpkg-query -W -f='${Version}' bash) ;;
    fedora) provider=dnf ; version=$(rpm -q --qf '%{VERSION}-%{RELEASE}' bash) ;;
    arch) provider=pacman ; version=$(pacman -Q bash | cut -d ' ' -f 2) ;;
    opensuse) provider=zypper ; version=$(rpm -q --qf '%{VERSION}-%{RELEASE}' bash) ;;
    *) exit 2 ;;
esac

scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export XDG_DATA_HOME="$scratch/share" XDG_RUNTIME_DIR="$scratch/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR" "$scratch/images"

cat > "$scratch/catalog.xml" <<'CATALOG'
<components>
    <component type="console-application">
        <id>org.example.UnifySmokeBash</id>
        <name>Bash</name>
        <pkgname>bash</pkgname>
    </component>
</components>
CATALOG

if [[ "$mode" == flatpak ]]; then
    arch=$(flatpak --default-arch)
    mkdir -p "$scratch/stage/files/bin"
    cat > "$scratch/stage/metadata" <<METADATA
[Application]
name=org.example.UnifyFixture
runtime=org.example.Runtime/$arch/stable
sdk=org.example.Runtime/$arch/stable
command=fixture
METADATA
    cp /bin/true "$scratch/stage/files/bin/fixture"
    flatpak build-finish --no-exports "$scratch/stage"
    flatpak build-export "$scratch/repo" "$scratch/stage" stable
    flatpak --user remote-add --no-gpg-verify unify-fixture "$scratch/repo"
    dbus-run-session -- flatpak --user install --noninteractive --no-deps unify-fixture org.example.UnifyFixture
fi

unify() {
    "$bin" --db "$scratch/inventory.sqlite3" --json "$@"
}

unify scan --appimage-dir "$scratch/images" --appstream "$scratch/catalog.xml" > "$scratch/scan.json"
unify list > "$scratch/list.json"
unify info appstream:org.example.UnifySmokeBash > "$scratch/native.json"
if [[ "$mode" == flatpak ]]; then
    unify info appstream:org.example.UnifyFixture > "$scratch/flatpak.json"
fi

python3 - "$scratch" "$distro" "$provider" "$version" "$mode" <<'PYTHON'
import json
import pathlib
import sys

scratch, distro, provider, version, mode = sys.argv[1:]
root = pathlib.Path(scratch)
def read(filename):
    envelope = json.loads((root / filename).read_text())
    assert envelope["contract"] == {"name": "unify.cli", "version": 1}, envelope
    assert envelope["status"] in {"ok", "partial_failure"}, envelope
    return envelope["data"]

scan = read("scan.json")
assert scan["distribution"] == distro, scan
sources = {
    (result["source"]["provider"], result["source"]["scope"]): result
    for result in scan["sources"]
}
assert sources[provider, "system"]["status"] == "updated", sources
assert sources[provider, "system"]["installations"] > 0, sources
row = read("native.json")["installations"][0]
assert row["installation"]["native_id"] == "bash", row
assert row["installation"]["version"] == version, row
assert row["identity_evidence"] == "app_stream_package", row
assert any(app["application"]["id"] == "appstream:org.example.UnifySmokeBash" for app in read("list.json")["applications"])
if mode == "flatpak":
    assert sources["flatpak", "system"]["status"] == "updated", sources
    assert sources["flatpak", "user"]["installations"] == 1, sources
    fixture = read("flatpak.json")["installations"][0]["installation"]
    assert fixture["source"] == {"provider": "flatpak", "scope": "user"}, fixture
    assert fixture["origin"] == "unify-fixture", fixture
print(f"{distro}: {sources[provider, 'system']['installations']} instalações; bash {version}; modo {mode}")
PYTHON
