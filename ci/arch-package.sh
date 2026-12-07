#!/usr/bin/env bash
set -euo pipefail

if [[ ! -f /.dockerenv || ! -f /bundle/PKGBUILD ]]; then
    echo "Execute no contêiner descartável da CI com o bundle em /bundle." >&2
    exit 2
fi

build_dependencies=(
    base-devel ca-certificates dbus desktop-file-utils glib2 gtk4 libadwaita
    libgcc polkit python rust systemd util-linux
)
pacman-key --init
pacman-key --populate archlinux
pacman -Syu --noconfirm --needed "${build_dependencies[@]}"
useradd -m unifyci
build_dir=/home/unifyci/build
install -d -o unifyci -g unifyci "$build_dir"
install -m 0644 -o unifyci -g unifyci /bundle/PKGBUILD /bundle/*.tar.gz "$build_dir/"

make_package() {
    (cd "$build_dir" && runuser -u unifyci -- makepkg "$@")
}

make_package --noconfirm --nosign
package=$(make_package --packagelist)
sha256sum -- "$package"
pacman -U --noconfirm -- "$package"
pacman -Qkk unify
initial_version=$(pacman -Q unify)

for path in \
    /usr/bin/{unify,unify-gui,unifyd,unify-appimage-helper} \
    /usr/lib/systemd/system/unifyd.service \
    /usr/share/dbus-1/system.d/dev.unify.Manager1.conf \
    /usr/share/polkit-1/actions/dev.unify.policy \
    /usr/share/applications/dev.unify.Unify.desktop; do
    [[ $(pacman -Qoq -- "$path") == unify ]]
done
desktop-file-validate /usr/share/applications/dev.unify.Unify.desktop
runuser -u unifyci -- bash /source/ci/smoke.sh arch /usr/bin/unify

state_dir=/home/unifyci/state
install -d -o unifyci -g unifyci -m 0700 "$state_dir"
runuser -u unifyci -- /usr/bin/unify --db "$state_dir/inventory.sqlite3" doctor
sha256sum "$state_dir/inventory.sqlite3" > /tmp/unify-state.sha256

# Reempacota os mesmos binários com uma revisão superior para testar o upgrade.
runuser -u unifyci -- sed -i 's/^pkgrel=1$/pkgrel=2/' "$build_dir/PKGBUILD"
make_package --repackage --noconfirm --nosign
update=$(make_package --packagelist)
pacman -U --noconfirm -- "$update"
updated_version=$(pacman -Q unify)
[[ $(vercmp "${updated_version#unify }" "${initial_version#unify }") == 1 ]]
sha256sum --check /tmp/unify-state.sha256

pacman -R --noconfirm unify
[[ ! -e /usr/bin/unify && ! -e /usr/bin/unifyd ]]
pacman -Q bash
sha256sum --check /tmp/unify-state.sha256
