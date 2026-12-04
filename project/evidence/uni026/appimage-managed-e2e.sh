#!/bin/bash
set -euo pipefail
cd /tmp
exec > >(tee /tmp/uni026-run.log) 2>&1

status_json() { python3 - "$1" <<'PY'
import json,sys
v=json.load(open(sys.argv[1]))
print(v.get('status'))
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

echo "== ambiente =="
cat /etc/os-release | grep -E '^(PRETTY_NAME|VERSION)='
uname -m
systemctl is-active unifyd
systemctl show -p PrivateTmp unifyd || true
sha256sum fixture.AppImage | tee fixture-sha256.txt
digest=$(cut -d' ' -f1 fixture-sha256.txt)
echo "digest=$digest"
rm -f /tmp/unify-appimage-executed

echo "== descoberta passiva sem execução =="
rm -rf /tmp/uni026-discover /tmp/uni026-scan.sqlite*
mkdir /tmp/uni026-discover
cp fixture.AppImage /tmp/uni026-discover/Discovered.AppImage
chmod 755 /tmp/uni026-discover/Discovered.AppImage
/tmp/unify-cli scan --appimage-dir /tmp/uni026-discover --db /tmp/uni026-scan.sqlite --json > discovery-scan.json
python3 - <<'PY'
import json
v=json.load(open('discovery-scan.json'))
text=json.dumps(v)
rows=[x for x in v['data']['sources'] if x['source']['provider']=='appimage' and x['source']['scope']=='user']
assert rows and rows[0]['installations']==1, rows
print('discovery-appimage-count=1')
PY
test ! -e /tmp/unify-appimage-executed
echo "discovery-marker=absent"

echo "== importação normal =="
./appimage-contract-client plan-json install /tmp/fixture.AppImage uni026-e2e-install-r5 > install-request.json
./appimage-contract-client submit install-request.json > install-submit.json
install_op=$(opid_from install-submit.json)
echo "$install_op" > install-opid
./appimage-contract-client wait "$install_op" > install-wait.json
expect_status install-wait.json SuccessConfirmed
managed="$HOME/.local/share/unify/appimages/$digest"
cmp fixture.AppImage "$managed/artifact.AppImage"
test -x "$managed/artifact.AppImage"
python3 - "$managed/ownership.json" "$digest" <<'PY'
import json,sys
own=json.load(open(sys.argv[1])); digest=sys.argv[2]
assert own['schema_version']==1
assert own['digest']==digest
assert own['owner_uid']==1000
assert bytes.fromhex(own['origin_hex']).decode()=='/tmp/fixture.AppImage'
assert own['architecture']=='x86_64'
print('ownership-valid=yes')
PY
launcher="$HOME/.local/share/applications/unify-appimage-${digest:0:16}.desktop"
grep -q '^X-Unify-Managed=true$' "$launcher"
grep -q "^X-Unify-Managed-Digest=$digest$" "$launcher"
test -f fixture.AppImage
test ! -e /tmp/unify-appimage-executed
echo "install-checks=artifact-digest executable-mode ownership launcher source-preserved no-execution"

echo "== symlink recusado no planejamento =="
ln -sf /tmp/fixture.AppImage /tmp/link-fixture.AppImage
if ./appimage-contract-client plan-json install /tmp/link-fixture.AppImage uni026-symlink-r5 > symlink-request.json 2>symlink-error.txt; then
  echo 'ERRO: symlink aceito' >&2; exit 1
fi
echo "symlink-planning=rejected"
cat symlink-error.txt | head -3

echo "== substituição após planejamento =="
cp fixture.AppImage replacement-base.AppImage
printf '\0' >> replacement-base.AppImage
replacement_digest=$(sha256sum replacement-base.AppImage | cut -d' ' -f1)
./appimage-contract-client plan-json install /tmp/replacement-base.AppImage uni026-replaced-r5 > replaced-request.json
python3 - <<'PY'
p='replacement-base.AppImage'
b=bytearray(open(p,'rb').read()); b[100] ^= 1; open(p,'wb').write(b)
PY
./appimage-contract-client submit replaced-request.json > replaced-submit.json
replaced_op=$(opid_from replaced-submit.json)
echo "$replaced_op" > replaced-opid
./appimage-contract-client wait "$replaced_op" > replaced-wait.json
expect_status replaced-wait.json Failed
if [ -e "$HOME/.local/share/unify/appimages/$replacement_digest" ]; then
  echo 'ERRO: substituição criou instalação' >&2; exit 1
fi
echo "replacement=no-managed-install"

echo "== caminho com bytes não UTF-8 =="
python3 - <<'PY'
import os, subprocess
src=b'/tmp/uni026-origem-\xff.AppImage'
try: os.unlink(src)
except FileNotFoundError: pass
with open('replacement-base.AppImage','rb') as f: data=bytearray(f.read())
data[100] ^= 1  # restaura o conteúdo planejado original de replacement-base
with open(src,'wb') as f: f.write(data)
os.chmod(src,0o755)
with open('nonutf8-request.json','wb') as out:
    subprocess.run([b'/tmp/appimage-contract-client',b'plan-json',b'install',src,b'uni026-nonutf8-r5'],stdout=out,check=True)
print('nonutf8-plan-created=yes')
PY
./appimage-contract-client submit nonutf8-request.json > nonutf8-submit.json
nonutf_op=$(opid_from nonutf8-submit.json)
echo "$nonutf_op" > nonutf8-opid
./appimage-contract-client wait "$nonutf_op" > nonutf8-wait.json
expect_status nonutf8-wait.json SuccessConfirmed
nonutf_digest=$(python3 - <<'PY'
import json
print(json.load(open('nonutf8-request.json'))['plan']['target']['native_id'])
PY
)
echo "$nonutf_digest" > nonutf8-digest
python3 - "$nonutf_digest" <<'PY'
import json,sys,os
home=os.environ['HOME']
own=json.load(open(f"{home}/.local/share/unify/appimages/{sys.argv[1]}/ownership.json"))
assert bytes.fromhex(own['origin_hex']) == b'/tmp/uni026-origem-\xff.AppImage'
print('nonutf8-origin-preserved=yes')
PY

echo "== remoção bloqueada preserva conteúdo extra =="
nonutf_dir="$HOME/.local/share/unify/appimages/$nonutf_digest"
echo preserve-me > "$nonutf_dir/personal-note.txt"
./appimage-contract-client plan-json remove "$nonutf_digest" uni026-remove-blocked-r5 > remove-blocked-request.json
./appimage-contract-client submit remove-blocked-request.json > remove-blocked-submit.json
blocked_op=$(opid_from remove-blocked-submit.json)
echo "$blocked_op" > remove-blocked-opid
./appimage-contract-client wait "$blocked_op" > remove-blocked-wait.json
expect_status remove-blocked-wait.json Failed
test "$(cat "$nonutf_dir/personal-note.txt")" = preserve-me
test -f "$nonutf_dir/artifact.AppImage"
echo "blocked-remove=preserved-extra-and-managed-files"

echo "== remoção final só remove posse comprovada =="
rm "$nonutf_dir/personal-note.txt"
./appimage-contract-client plan-json remove "$nonutf_digest" uni026-remove-final-r5 > remove-request.json
./appimage-contract-client submit remove-request.json > remove-submit.json
remove_op=$(opid_from remove-submit.json)
echo "$remove_op" > remove-opid
./appimage-contract-client wait "$remove_op" > remove-wait.json
expect_status remove-wait.json SuccessConfirmed
test ! -e "$nonutf_dir"
test ! -e "$HOME/.local/share/applications/unify-appimage-${nonutf_digest:0:16}.desktop"
python3 - <<'PY'
import os
assert os.path.exists(b'/tmp/uni026-origem-\xff.AppImage')
print('nonutf8-source-preserved=yes')
PY
test -f /tmp/uni026-discover/Discovered.AppImage
test ! -e /tmp/unify-appimage-executed
echo "remove-checks=managed-and-owned-launcher-removed source-and-discovered-preserved no-execution"

echo "== journal resumido =="
sudo -n sqlite3 -cmd ".timeout 5000" -header -csv /var/lib/unify/operations.sqlite3 "select operation_id,action,status,phase,target_key,outcome_detail from operation_journal order by created_at;" > journal.csv
cat journal.csv
echo "E2E_RESULT=PASS"
