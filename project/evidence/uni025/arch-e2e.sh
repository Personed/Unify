#!/bin/bash
set -euo pipefail
ART=/home/arch/uni025-artifacts
WORK=/home/arch/uni025-work
rm -rf "$ART" "$WORK"
mkdir -p "$ART" "$WORK/repo"
exec > >(tee "$ART/console.log") 2>&1

fail(){ echo "FALHA: $*" >&2; exit 1; }
json_field(){ python3 - "$1" "$2" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]))
cur=x
for part in sys.argv[2].split('.'):
    cur=cur[int(part)] if part.isdigit() else cur[part]
print(cur)
PY
}
assert_success(){
  local file="$1" status
  status=$(json_field "$file" data.operation.status 2>/dev/null || true)
  [ "$status" = SuccessConfirmed ] || { cat "$file"; fail "status operação $status"; }
}
assert_plan_failed(){
  local out="$1" needle="$2"
  grep -q "$needle" "$out" || { cat "$out"; fail "falha esperada sem $needle"; }
}

echo "== ambiente =="
cat /etc/os-release | head -2 | tee "$ART/os.txt"
{ pacman --version | sed -n "2p"; bsdtar --version | head -1; zstd --version | head -1; gpgv --version | head -1; } | tee "$ART/pacman-version.txt"
/usr/bin/unify --version 2>&1 | head -1 | tee "$ART/unify-version.txt" || true
systemctl is-active unifyd | tee "$ART/unifyd-state.txt"

echo "== chave de teste no chaveiro nativo =="
export GNUPGHOME=/home/arch/.gnupg
mkdir -p "$GNUPGHOME"; chmod 700 "$GNUPGHOME"
if ! gpg --batch --list-keys unify-external-test@example.org >/dev/null 2>&1; then
  gpg --batch --pinentry-mode loopback --passphrase "" --quick-generate-key "Unify External Test <unify-external-test@example.org>" ed25519 sign never
fi
FPR=$(gpg --batch --with-colons -k unify-external-test@example.org | awk -F: '/^fpr/ {print $10; exit}')
echo "$FPR" | tee "$ART/test-key-fingerprint.txt"
gpg --batch --export "$FPR" >"$WORK/test-key.pub"
sudo pacman-key --add "$WORK/test-key.pub" >/dev/null 2>&1 || true
sudo pacman-key --lsign-key "$FPR" >/dev/null 2>&1 || true

build_pkg(){
  local name="$1" ver="$2" arch="$3" dep="$4" scripts="$5" outdir="$6"
  local root="$WORK/build-$name-$ver-$arch"
  mkdir -p "$root/usr/share/$name"
  printf '%s\n' "$name-$ver" >"$root/usr/share/$name/content"
  cat >"$root/.PKGINFO" <<EOF2
pkgname = $name
pkgver = $ver
pkgdesc = Unify external import validation fixture
url = https://example.org/$name
builddate = 1760000000
packager = Unify E2E
size = 32
arch = $arch
license = custom:none
EOF2
  [ -z "$dep" ] || printf 'depend = %s\n' "$dep" >>"$root/.PKGINFO"
  if [ "$scripts" = yes ]; then
    cat >"$root/.INSTALL" <<EOF2
post_install() {
  echo $name-post-install >> /var/lib/unify-external-scriptlet.log
}
post_upgrade() {
  echo $name-post-upgrade >> /var/lib/unify-external-scriptlet.log
}
pre_remove() {
  echo $name-pre-remove >> /var/lib/unify-external-scriptlet.log
}
EOF2
    (cd "$root" && tar -cf "$WORK/$name-$ver.tar" .PKGINFO .INSTALL usr)
  else
    (cd "$root" && tar -cf "$WORK/$name-$ver.tar" .PKGINFO usr)
  fi
  zstd -q -f "$WORK/$name-$ver.tar" -o "$outdir/$name-$ver-$arch.pkg.tar.zst"
  rm "$WORK/$name-$ver.tar"
  gpg --batch --yes --pinentry-mode loopback --local-user "$FPR" \
    --output "$outdir/$name-$ver-$arch.pkg.tar.zst.sig" \
    --detach-sign "$outdir/$name-$ver-$arch.pkg.tar.zst"
}

sign_file(){
  gpg --batch --yes --pinentry-mode loopback --local-user "$FPR" --output "$1.sig" --detach-sign "$1"
}

echo "== fixtures e repositório nativo descartável =="
build_pkg uni025-dep 1.0-1 x86_64 "" no "$WORK/repo"
(cd "$WORK/repo" && repo-add uni025.db.tar.gz uni025-dep-1.0-1-x86_64.pkg.tar.zst >/dev/null)
if ! grep -q '^\[uni025\]' /etc/pacman.conf; then
  printf '\n[uni025]\nSigLevel = Never\nServer = file://%s\n' "$WORK/repo" | sudo tee -a /etc/pacman.conf >/dev/null
fi
sudo pacman -Sy --noconfirm >/dev/null
# A reconstrução usa o mesmo NEVRA; limpe somente o fixture descartável do cache para impedir mismatch com artefato de execução anterior.
sudo rm -f /var/cache/pacman/pkg/uni025-dep-1.0-1-x86_64.pkg.tar.zst*
build_pkg unify-external-test 1.0-1 x86_64 uni025-dep yes "$WORK"
build_pkg unify-external-test 1.1-1 x86_64 uni025-dep yes "$WORK"
build_pkg unify-wrong-arch 1.0-1 aarch64 "" no "$WORK"
printf 'not-a-package-archive\n' >"$WORK/invalid-1.0-1-x86_64.pkg.tar.zst"
sign_file "$WORK/invalid-1.0-1-x86_64.pkg.tar.zst"
mkdir -p "$ART/fixtures"; cp -a "$WORK"/*.pkg.tar.zst* "$ART/fixtures/"
sha256sum "$WORK"/*.pkg.tar.zst "$WORK"/*.sig | tee "$ART/fixture-sha256.txt"

for installed in unify-external-test uni025-dep unify-e2e-test; do sudo pacman -R --noconfirm "$installed" >/dev/null 2>&1 || true; done
sudo rm -f /var/lib/unify-external-scriptlet.log
PKG="$WORK/unify-external-test-1.0-1-x86_64.pkg.tar.zst"
SHA=$(sha256sum "$PKG" | awk '{print $1}')
ORIGIN="https://example.org/unify-external-test/unify-external-test-1.0-1-x86_64.pkg.tar.zst"

echo "== formato inválido recusado antes da mutação =="
INVSHA=$(sha256sum "$WORK/invalid-1.0-1-x86_64.pkg.tar.zst" | awk '{print $1}')
set +e
/usr/bin/unify --json plan pacman import-external "$WORK/invalid-1.0-1-x86_64.pkg.tar.zst" --origin-url https://example.org/invalid.pkg.tar.zst --sha256 "$INVSHA" >"$ART/invalid-format.json" 2>&1
irc=$?
set -e
[ "$irc" -ne 0 ] || fail "formato inválido foi planejado"
assert_plan_failed "$ART/invalid-format.json" 'PKGINFO\|bsdtar\|assinatura'
! pacman -Q invalid >/dev/null 2>&1 || fail "formato inválido alterou sistema"

echo "== arquitetura incompatível recusada antes da mutação =="
WRONG="$WORK/unify-wrong-arch-1.0-1-aarch64.pkg.tar.zst"
WSHA=$(sha256sum "$WRONG" | awk '{print $1}')
set +e
/usr/bin/unify --json plan pacman import-external "$WRONG" --origin-url https://example.org/wrong.pkg.tar.zst --sha256 "$WSHA" >"$ART/wrong-arch.json" 2>&1
wrc=$?
set -e
[ "$wrc" -ne 0 ] || fail "arquitetura incompatível foi planejada"
assert_plan_failed "$ART/wrong-arch.json" 'arquitetura'
! pacman -Q unify-wrong-arch >/dev/null 2>&1 || fail "pacote incompatível alterou sistema"

echo "== assinatura inválida/ausente recusada =="
cp "$PKG.sig" "$WORK/good.sig"
printf x >>"$PKG.sig"
set +e
/usr/bin/unify --json plan pacman import-external "$PKG" --origin-url "$ORIGIN" --sha256 "$SHA" >"$ART/bad-signature.json" 2>&1
src=$?
set -e
[ "$src" -ne 0 ] || fail "assinatura inválida foi planejada"
assert_plan_failed "$ART/bad-signature.json" 'assinatura'
mv "$WORK/good.sig" "$PKG.sig"
mv "$PKG.sig" "$WORK/pkg.sig.saved"
set +e
/usr/bin/unify --json plan pacman import-external "$PKG" --origin-url "$ORIGIN" --sha256 "$SHA" >"$ART/missing-signature.json" 2>&1
mrc=$?
set -e
[ "$mrc" -ne 0 ] || fail "pacote sem assinatura foi planejado"
assert_plan_failed "$ART/missing-signature.json" 'assinatura'
mv "$WORK/pkg.sig.saved" "$PKG.sig"

echo "== assinatura não confiável é recusada =="
if ! gpg --batch --list-keys untrusted-test@example.org >/dev/null 2>&1; then
  gpg --batch --pinentry-mode loopback --passphrase "" --quick-generate-key "Untrusted Test <untrusted-test@example.org>" ed25519 sign never
fi
UFPR=$(gpg --batch --with-colons -k untrusted-test@example.org | awk -F: '/^fpr/ {print $10; exit}')
gpg --batch --export "$UFPR" >"$WORK/untrusted.pub"
sudo pacman-key --add "$WORK/untrusted.pub" >/dev/null 2>&1 || true
cp "$PKG" "$WORK/untrusted-signed.pkg.tar.zst"
gpg --batch --yes --pinentry-mode loopback --local-user "$UFPR" --output "$WORK/untrusted-signed.pkg.tar.zst.sig" --detach-sign "$WORK/untrusted-signed.pkg.tar.zst"
set +e
/usr/bin/unify --json plan pacman import-external "$WORK/untrusted-signed.pkg.tar.zst" --origin-url "$ORIGIN" --sha256 "$SHA" >"$ART/untrusted-signature.json" 2>&1
urc=$?
set -e
[ "$urc" -ne 0 ] || fail "assinatura não confiável foi planejada"
assert_plan_failed "$ART/untrusted-signature.json" 'validade full/ultimate'
cp "$WORK/untrusted-signed.pkg.tar.zst" "$WORK/untrusted-signed.pkg.tar.zst.sig" "$ART/fixtures/"

echo "== plano válido sem executar scriptlets =="
/usr/bin/unify --json plan pacman import-external "$PKG" --origin-url "$ORIGIN" --sha256 "$SHA" >"$ART/install-plan.json"
cp "$ART/install-plan.json" "$ART/install-plan.pretty.json"
python3 -m json.tool "$ART/install-plan.pretty.json" >/dev/null
for needle in pacman_external_package pacman_external_signature pacman_external_trust pacman_external_resolution pacman_external_direct_dependency post_install post_upgrade pre_remove "$ORIGIN" uni025-dep; do
  grep -q "$needle" "$ART/install-plan.json" || fail "plano não explicita $needle"
done
[ ! -e /var/lib/unify-external-scriptlet.log ] || fail "scriptlet executou durante inspeção/planejamento"

echo "== substituição entre verificação e execução é detectada =="
cp "$PKG" "$WORK/package.good"
printf x >>"$PKG"
set +e
/usr/bin/unify --json submit "$ART/install-plan.json" --yes --wait --timeout-secs 120 >"$ART/substitution-submit.json" 2>&1
brc=$?
set -e
[ "$brc" -ne 0 ] || fail "arquivo substituído foi executado"
assert_plan_failed "$ART/substitution-submit.json" 'digest\|substitu'
! pacman -Q unify-external-test >/dev/null 2>&1 || fail "substituição alterou sistema"
mv "$WORK/package.good" "$PKG"

echo "== importação válida confirmada pelo usuário e reconsultada =="
/usr/bin/unify --json submit "$ART/install-plan.json" --yes --wait --timeout-secs 240 >"$ART/install-submit.json"
assert_success "$ART/install-submit.json"
OP=$(json_field "$ART/install-submit.json" data.operation.operation_id)
echo "$OP" | tee "$ART/install-operation.txt"
pacman -Q unify-external-test uni025-dep | tee "$ART/post-install-pacman-q.txt"
grep -q 'unify-external-test 1.0-1' "$ART/post-install-pacman-q.txt" || fail "versão instalada diverge"
grep -q 'uni025-dep 1.0-1' "$ART/post-install-pacman-q.txt" || fail "dependência não instalada"
sudo test -f /var/lib/unify-external-scriptlet.log || fail "scriptlet do pacote não executou na transação nativa"
sudo cat /var/lib/unify-external-scriptlet.log | tee "$ART/scriptlets-after-install.txt"
sudo test -f "/var/lib/unify/transactions/$OP/staged-package.pkg.tar.zst" || fail "pacote staged ausente"
sudo test -f "/var/lib/unify/transactions/$OP/staged-package.pkg.tar.zst.sig" || fail "assinatura staged ausente"
sudo sha256sum "/var/lib/unify/transactions/$OP/staged-package.pkg.tar.zst" "/var/lib/unify/transactions/$OP/staged-package.pkg.tar.zst.sig" | tee "$ART/staged-sha256.txt"
grep -q "$SHA" "$ART/staged-sha256.txt" || fail "staging diverge do digest planejado"

echo "== upgrade por importação externa =="
UPKG="$WORK/unify-external-test-1.1-1-x86_64.pkg.tar.zst"
USHA=$(sha256sum "$UPKG" | awk '{print $1}')
UORIGIN="https://example.org/unify-external-test/unify-external-test-1.1-1-x86_64.pkg.tar.zst"
/usr/bin/unify --json plan pacman import-external "$UPKG" --origin-url "$UORIGIN" --sha256 "$USHA" >"$ART/upgrade-plan.json"
grep -q pacman_external_upgrade "$ART/upgrade-plan.json" || fail "plano não explicita upgrade externo"
/usr/bin/unify --json submit "$ART/upgrade-plan.json" --yes --wait --timeout-secs 240 >"$ART/upgrade-submit.json"
assert_success "$ART/upgrade-submit.json"
pacman -Q unify-external-test uni025-dep | tee "$ART/post-upgrade-pacman-q.txt"
grep -q 'unify-external-test 1.1-1' "$ART/post-upgrade-pacman-q.txt" || fail "upgrade não confirmado"
sudo cat /var/lib/unify/transactions/*.pacman.log 2>/dev/null | tail -200 >"$ART/pacman-logs-tail.txt" || true

echo "== sumário =="
printf 'install_operation=%s\n' "$OP" | tee "$ART/summary.txt"
printf 'upgrade_operation=%s\n' "$(json_field "$ART/upgrade-submit.json" data.operation.operation_id)" | tee -a "$ART/summary.txt"
echo 'EVIDENCIA_CONCLUIDA' | tee -a "$ART/summary.txt"
