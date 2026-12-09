#!/usr/bin/env bash
set -euo pipefail

if [[ ! -f /.dockerenv || ! -f /bundle/PKGBUILD ]]; then
    echo "Execute no contêiner descartável da CI com o bundle em /bundle." >&2
    exit 2
fi

build_dependencies=(
    base-devel ca-certificates dbus desktop-file-utils glib2 gnupg gtk4 libadwaita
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
test_dir=$(mktemp -d)
trap 'rm -rf -- "$test_dir"' EXIT
repo_dir=$test_dir/repository
repo_db=$repo_dir/unify-ci.db.tar.gz
signing_dir=$test_dir/signing
pacman_keyring=$test_dir/pacman-keys
pacman_config=$test_dir/pacman.conf
install -d -- "$repo_dir" "$test_dir/cache"
install -d -m 0700 -- "$signing_dir" "$pacman_keyring"

gpg --homedir "$signing_dir" --batch --pinentry-mode loopback --passphrase '' \
    --quick-generate-key 'Unify CI <unify-ci@example.invalid>' ed25519 sign 0
fingerprint=$(gpg --homedir "$signing_dir" --batch --with-colons --list-keys unify-ci@example.invalid |
    awk -F: '$1 == "fpr" { print $10 }')
[[ -n $fingerprint ]]
gpg --homedir "$signing_dir" --batch --export "$fingerprint" > "$test_dir/test-key.gpg"
pacman-key --gpgdir "$pacman_keyring" --init
pacman-key --gpgdir "$pacman_keyring" --add "$test_dir/test-key.gpg"
pacman-key --gpgdir "$pacman_keyring" --lsign-key "$fingerprint"

cat > "$pacman_config" <<EOF
[options]
Architecture = auto
CacheDir = $test_dir/cache
GPGDir = $pacman_keyring
SigLevel = Required TrustedOnly

[unify-ci]
Server = file://$repo_dir
EOF

repo_pacman() {
    pacman --config "$pacman_config" "$@"
}

index_package() {
    GNUPGHOME="$signing_dir" repo-add --sign --key "$fingerprint" --include-sigs "$repo_db" "$1"
}

sign_and_index_package() {
    local package_path=$1
    gpg --homedir "$signing_dir" --batch --local-user "$fingerprint" --detach-sign -- "$package_path"
    index_package "$package_path"
    sha256sum -- "$package_path" "$package_path.sig" "$repo_db" "$repo_db.sig"
}

package=$(make_package --packagelist)
initial_package=$repo_dir/${package##*/}
install -m 0644 -- "$package" "$initial_package"

# O índice assinado permite testar a exigência de assinatura do pacote separadamente.
index_package "$initial_package"
repo_pacman -Sy --noconfirm
if LC_ALL=C repo_pacman -S --noconfirm unify-ci/unify > "$test_dir/unsigned.log" 2>&1; then
    echo "O Pacman aceitou um pacote sem assinatura." >&2
    exit 1
fi
cat -- "$test_dir/unsigned.log"
grep -Fq -e 'missing required signature' \
    -e "failed retrieving file '${initial_package##*/}.sig'" -- "$test_dir/unsigned.log"

sign_and_index_package "$initial_package"
repo_pacman -Syy --noconfirm
repo_pacman -S --noconfirm unify-ci/unify
repo_pacman -Qkk unify
initial_version=$(repo_pacman -Q unify)
[[ $initial_version == "$(repo_pacman -Qp -- "$initial_package")" ]]

package_paths=(
    /usr/bin/{unify,unify-gui,unifyd,unify-appimage-helper}
    /usr/lib/systemd/system/unifyd.service
    /usr/share/dbus-1/system.d/dev.unify.Manager1.conf
    /usr/share/polkit-1/actions/dev.unify.policy
    /usr/share/applications/dev.unify.Unify.desktop
)
for path in "${package_paths[@]}"; do
    [[ $(repo_pacman -Qoq -- "$path") == unify ]]
done
desktop-file-validate /usr/share/applications/dev.unify.Unify.desktop
runuser -u unifyci -- bash /source/ci/smoke.sh arch /usr/bin/unify

state_dir=/home/unifyci/state
install -d -o unifyci -g unifyci -m 0700 "$state_dir"
runuser -u unifyci -- /usr/bin/unify --db "$state_dir/inventory.sqlite3" doctor
sha256sum "$state_dir/inventory.sqlite3" > "$test_dir/state.sha256"

# Reempacota os mesmos binários com uma revisão superior para testar o upgrade.
runuser -u unifyci -- sed -i 's/^pkgrel=1$/pkgrel=2/' "$build_dir/PKGBUILD"
make_package --repackage --noconfirm --nosign
package=$(make_package --packagelist)
updated_package=$repo_dir/${package##*/}
install -m 0644 -- "$package" "$updated_package"
sign_and_index_package "$updated_package"
repo_pacman -Syyu --noconfirm
updated_version=$(repo_pacman -Q unify)
[[ $updated_version == "$(repo_pacman -Qp -- "$updated_package")" ]]
[[ $(vercmp "${updated_version#unify }" "${initial_version#unify }") == 1 ]]
sha256sum --check "$test_dir/state.sha256"

repo_pacman -R --noconfirm unify
for path in "${package_paths[@]}"; do
    [[ ! -e $path ]]
done
repo_pacman -Q bash
sha256sum --check "$test_dir/state.sha256"
