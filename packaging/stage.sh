#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 || ! -d ${1:-} || ! -d ${2:-} ]]; then
    echo "Uso: bash packaging/stage.sh DIRETÓRIO_DOS_BINÁRIOS DIRETÓRIO_VAZIO" >&2
    exit 2
fi

bins_dir=$(realpath -e -- "$1")
stage_dir=$(realpath -e -- "$2")
project_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)

shopt -s dotglob nullglob
stage_entries=("$stage_dir"/*)
if [[ ${#stage_entries[@]} -ne 0 ]]; then
    echo "O diretório de staging precisa estar vazio: $stage_dir" >&2
    exit 2
fi

binaries=(unify unify-gui unifyd unify-appimage-helper)
for binary in "${binaries[@]}"; do
    if [[ ! -f "$bins_dir/$binary" || ! -x "$bins_dir/$binary" ]]; then
        echo "Binário ausente ou sem permissão de execução: $bins_dir/$binary" >&2
        exit 2
    fi
done

work_dir=$(mktemp -d -- "$stage_dir/.unify-stage.XXXXXX")
trap 'rm -rf -- "$work_dir"' EXIT

for binary in "${binaries[@]}"; do
    install -D -m 0755 -- "$bins_dir/$binary" "$work_dir/usr/bin/$binary"
done

install -D -m 0644 -- "$project_dir/systemd/unifyd.service" \
    "$work_dir/usr/lib/systemd/system/unifyd.service"
install -D -m 0644 -- "$project_dir/dbus/dev.unify.Manager1.conf" \
    "$work_dir/usr/share/dbus-1/system.d/dev.unify.Manager1.conf"
install -D -m 0644 -- "$project_dir/polkit/dev.unify.policy" \
    "$work_dir/usr/share/polkit-1/actions/dev.unify.policy"
install -D -m 0644 -- "$project_dir/packaging/dev.unify.Unify.desktop" \
    "$work_dir/usr/share/applications/dev.unify.Unify.desktop"

mv -T -- "$work_dir/usr" "$stage_dir/usr"
