#!/usr/bin/env bash
set -euo pipefail

distro=${1:?informe ubuntu, fedora ou arch}
case "$distro" in
    ubuntu)
        apt-get update
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
            at-spi2-core build-essential ca-certificates curl dbus-daemon flatpak libadwaita-1-dev \
            libgtk-4-dev pkg-config python3 python3-pyatspi weston xauth xdotool xvfb
        ;;
    debian)
        apt-get update
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
            build-essential ca-certificates curl libadwaita-1-dev libgtk-4-dev passwd pkg-config python3 util-linux
        ;;
    fedora)
        dnf -y install gcc make curl-minimal ca-certificates dbus-daemon flatpak gtk4-devel libadwaita-devel pkg-config python3 shadow-utils util-linux tar
        ;;
    arch)
        pacman -Syu --noconfirm --needed base-devel ca-certificates curl dbus desktop-file-utils flatpak gtk4 libadwaita python
        ;;
    opensuse)
        zypper --non-interactive --gpg-auto-import-keys install -y gcc make curl ca-certificates dbus-1 flatpak gtk4-devel libadwaita-devel pkg-config python3 shadow util-linux
        ;;
    *)
        exit 2
        ;;
esac

if [[ "$distro" == ubuntu ]]; then
    install -d -m 755 /run/dbus
    dbus-daemon --system --fork --nopidfile
fi

useradd -m unifyci
install -d -o unifyci -g unifyci /home/unifyci/src
tar -C /source --exclude=.git --exclude=target -cf - . | tar -C /home/unifyci/src -xf -
chown -R unifyci:unifyci /home/unifyci/src
python3 /source/ci/preflight.py --distro "$distro" --network-probe --json-out /tmp/unify-preflight.json
cat /tmp/unify-preflight.json
runuser -u unifyci -- bash -s -- "$distro" <<'USER_TESTS'
set -euo pipefail
cd "$HOME/src"
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$HOME/rustup-init.sh"
sh "$HOME/rustup-init.sh" -y --no-modify-path --profile minimal --default-toolchain 1.85.1
export PATH="$HOME/.cargo/bin:$PATH"
rustup component add rustfmt clippy
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p unify-cli
unify_bin="$PWD/target/debug/unify"
smoke_mode=native
if [[ "$1" == ubuntu ]]; then
    smoke_mode=flatpak
    cargo build --locked -p unify-gui
    xvfb-run -a dbus-run-session -- python3 ci/smoke-gui-a11y.py "$PWD/target/debug/unify-gui"
elif [[ "$1" == arch ]]; then
    cargo build --locked -p unify-gui -p unify-ipc --bin unify-gui --bin unifyd --bin unify-appimage-helper
    stage_dir=$(mktemp -d)
    trap 'rm -rf -- "$stage_dir"' EXIT
    bash packaging/stage.sh "$PWD/target/debug" "$stage_dir"
    desktop-file-validate "$stage_dir/usr/share/applications/dev.unify.Unify.desktop"
    unify_bin="$stage_dir/usr/bin/unify"
fi
bash ci/smoke.sh "$1" "$unify_bin" "$smoke_mode"
USER_TESTS
