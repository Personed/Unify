#!/bin/bash
set -euo pipefail
cd /tmp
exec > >(tee /tmp/uni026-real-run.log) 2>&1

status_json() { python3 - "$1" <<'PY'
import json,sys
print(json.load(open(sys.argv[1])).get('status'))
PY
}
opid_from() { python3 - "$1" <<'PY'
import json,sys
print(json.load(open(sys.argv[1]))['operation_id'])
PY
}
expect_status() {
  local file=$1 expected=$2 actual
  actual=$(status_json "$file")
  if [ "$actual" != "$expected" ]; then
    echo "ERRO: $file status=$actual esperado=$expected" >&2
    exit 1
  fi
  echo "status:$expected:$file"
}

artifact=/tmp/AppImageUpdate-x86_64.AppImage
expected_sha256=52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e
source_url='https://github.com/AppImageCommunity/AppImageUpdate/releases/download/2.0.0-alpha-1-20251018/AppImageUpdate-x86_64.AppImage'

echo "== ambiente e proveniência =="
grep -E '^(PRETTY_NAME|VERSION)=' /etc/os-release
uname -m
systemctl is-active unifyd
printf 'source_url=%s\n' "$source_url" | tee real-source.txt
sha256sum "$artifact" | tee real-artifact-sha256.txt
actual_sha256=$(cut -d' ' -f1 real-artifact-sha256.txt)
test "$actual_sha256" = "$expected_sha256"
python3 - <<'PY'
p='/tmp/AppImageUpdate-x86_64.AppImage'
d=open(p,'rb').read(64)
assert d[:4] == b'\x7fELF'
assert d[8:10] == b'AI'
assert d[10] in (1,2)
assert d[4] == 2 and d[5] == 1
assert int.from_bytes(d[18:20], 'little') == 0x3e
print('real-appimage-header=type-%d-x86_64' % d[10])
PY
chmod 755 "$artifact"

echo "== descoberta passiva de AppImage real =="
rm -rf /tmp/uni026-real-discover /tmp/uni026-real-scan.sqlite*
mkdir /tmp/uni026-real-discover
cp "$artifact" /tmp/uni026-real-discover/AppImageUpdate-x86_64.AppImage
chmod 755 /tmp/uni026-real-discover/AppImageUpdate-x86_64.AppImage
pgrep -af 'AppImageUpdate' > real-before-ps.txt || true
/tmp/unify-cli scan --appimage-dir /tmp/uni026-real-discover --db /tmp/uni026-real-scan.sqlite --json > real-discovery-scan.json
python3 - <<'PY'
import json
v=json.load(open('real-discovery-scan.json'))
rows=[x for x in v['data']['sources'] if x['source']['provider']=='appimage' and x['source']['scope']=='user']
assert rows and rows[0]['installations']==1, rows
print('real-discovery-appimage-count=1')
PY
pgrep -af 'AppImageUpdate' > real-after-discovery-ps.txt || true
cmp real-before-ps.txt real-after-discovery-ps.txt
echo "real-discovery=no-new-appimage-process"

echo "== importação real =="
./appimage-contract-client plan-json install "$artifact" uni026-real-install-r2 > real-install-request.json
./appimage-contract-client submit real-install-request.json > real-install-submit.json
install_op=$(opid_from real-install-submit.json)
echo "$install_op" > real-install-opid
./appimage-contract-client wait "$install_op" > real-install-wait.json
expect_status real-install-wait.json SuccessConfirmed
managed="$HOME/.local/share/unify/appimages/$actual_sha256"
cmp "$artifact" "$managed/artifact.AppImage"
test -x "$managed/artifact.AppImage"
python3 - "$managed/ownership.json" "$actual_sha256" <<'PY'
import json,sys
own=json.load(open(sys.argv[1])); digest=sys.argv[2]
assert own['schema_version']==1
assert own['digest']==digest
assert own['owner_uid']==1000
assert bytes.fromhex(own['origin_hex']).decode()=='/tmp/AppImageUpdate-x86_64.AppImage'
assert own['architecture']=='x86_64'
print('real-ownership-valid=yes')
PY
launcher="$HOME/.local/share/applications/unify-appimage-${actual_sha256:0:16}.desktop"
grep -q '^X-Unify-Managed=true$' "$launcher"
grep -q "^X-Unify-Managed-Digest=$actual_sha256$" "$launcher"
{
  stat -c 'artifact-mode=%a artifact-bytes=%s' "$managed/artifact.AppImage"
  stat -c 'launcher-mode=%a launcher-bytes=%s' "$launcher"
} | tee real-install-stat.txt
pgrep -af 'AppImageUpdate' > real-after-install-ps.txt || true
cmp real-before-ps.txt real-after-install-ps.txt
echo "real-install=no-new-appimage-process"

echo "== remoção real e preservação =="
sha256sum "$artifact" /tmp/uni026-real-discover/AppImageUpdate-x86_64.AppImage > real-before-remove-sha256.txt
./appimage-contract-client plan-json remove "$actual_sha256" uni026-real-remove-r2 > real-remove-request.json
./appimage-contract-client submit real-remove-request.json > real-remove-submit.json
remove_op=$(opid_from real-remove-submit.json)
echo "$remove_op" > real-remove-opid
./appimage-contract-client wait "$remove_op" > real-remove-wait.json
expect_status real-remove-wait.json SuccessConfirmed
test ! -e "$managed/artifact.AppImage"
test ! -e "$managed/ownership.json"
test ! -e "$launcher"
sha256sum "$artifact" /tmp/uni026-real-discover/AppImageUpdate-x86_64.AppImage > real-after-remove-sha256.txt
cmp real-before-remove-sha256.txt real-after-remove-sha256.txt
echo "real-remove=managed-only-source-and-discovered-preserved"

sudo -n sqlite3 -cmd ".timeout 5000" -header -csv /var/lib/unify/operations.sqlite3 "select operation_id,action,status,phase,target_key,outcome_detail from operation_journal where operation_id in ('$install_op','$remove_op') order by created_at;" > real-journal.csv
cat real-journal.csv
printf 'REAL_E2E_RESULT=PASS\n'
