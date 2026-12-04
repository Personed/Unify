#!/bin/bash
set -euo pipefail
cd /tmp
run_id=${RUN_ID:-r1}
exec > >(tee /tmp/uni027-real-run.log) 2>&1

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
  actual=$(status_json "$1")
  if [ "$actual" != "$2" ]; then echo "ERRO: $1 status=$actual esperado=$2" >&2; exit 1; fi
  echo "status:$2:$1" >&2
}

old=f1747cf60058e99f1bb9099ee9787d16c10241313b7acec81810ea1b1e568c11
new=52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e
old_file=/tmp/AppImageUpdate-old.AppImage
url='https://github.com/AppImageCommunity/AppImageUpdate/releases/download/2.0.0-alpha-1-20251018/AppImageUpdate-x86_64.AppImage'

echo "== ambiente e artefatos reais =="
grep -E '^(PRETTY_NAME|VERSION)=' /etc/os-release
uname -m
systemctl is-active unifyd
curl --version | head -1
sha256sum "$old_file" | tee real-old-sha256.txt
test "$(cut -d' ' -f1 real-old-sha256.txt)" = "$old"
chmod 755 "$old_file"
printf 'update_url=%s\n' "$url" | tee real-update-source.txt

echo "== importação da versão anterior real =="
./appimage-contract-client plan-json install "$old_file" "uni027-real-install-$run_id" > real-install-request.json
./appimage-contract-client submit real-install-request.json > real-install-submit.json
install_op=$(opid_from real-install-submit.json); echo "$install_op" > real-install-opid
./appimage-contract-client wait "$install_op" > real-install-wait.json
expect_status real-install-wait.json SuccessConfirmed
old_dir="$HOME/.local/share/unify/appimages/$old"
cmp "$old_file" "$old_dir/artifact.AppImage"

echo "== dados do usuário fora da posse gerenciada =="
mkdir -p "$HOME/.config/AppImageUpdate"
printf 'configuracao-local-uni027\n' > "$HOME/.config/AppImageUpdate/user.conf"
before_hash=$(sha256sum "$HOME/.config/AppImageUpdate/user.conf" | cut -d' ' -f1)
before_stat=$(stat -c '%a:%s' "$HOME/.config/AppImageUpdate/user.conf")
printf 'hash=%s stat=%s\n' "$before_hash" "$before_stat" > userdata-before.txt

echo "== atualização real por HTTPS com digest fixo =="
launcher="$HOME/.local/share/applications/unify-appimage-${old:0:16}.desktop"
test -f "$launcher"
./appimage-contract-client plan-json update "$old" url "$url" "$new" "uni027-real-update-$run_id" > real-update-request.json
python3 - <<'PY'
import json
v=json.load(open('real-update-request.json'))['plan']
assert v['action']=='update'
assert v['target']['native_id']=='f1747cf60058e99f1bb9099ee9787d16c10241313b7acec81810ea1b1e568c11'
assert v['to_version']=='52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e'
assert v['target']['desktop_entry_id']=='unify-appimage-f1747cf60058e99f.desktop'
print('update-plan-digest-and-stable-launcher=yes')
PY
./appimage-contract-client submit real-update-request.json > real-update-submit.json
update_op=$(opid_from real-update-submit.json); echo "$update_op" > real-update-opid
./appimage-contract-client wait "$update_op" > real-update-wait.json
expect_status real-update-wait.json SuccessConfirmed

new_dir="$HOME/.local/share/unify/appimages/$new"
backup="$new_dir/backups/$old.AppImage"
sha256sum "$new_dir/artifact.AppImage" "$backup" | tee real-update-hashes.txt
test "$(sed -n '1p' real-update-hashes.txt | cut -d' ' -f1)" = "$new"
test "$(sed -n '2p' real-update-hashes.txt | cut -d' ' -f1)" = "$old"
test ! -e "$old_dir"
test -f "$launcher"
grep -q '^X-Unify-Managed=true$' "$launcher"
grep -q "^X-Unify-Managed-App-Key=$old$" "$launcher"
grep -q "^X-Unify-Managed-Digest=$new$" "$launcher"
grep -q "^Exec=$new_dir/artifact.AppImage\$" "$launcher"
{
  stat -c 'artifact-mode=%a artifact-bytes=%s' "$new_dir/artifact.AppImage"
  stat -c 'backup-mode=%a backup-bytes=%s' "$backup"
  stat -c 'launcher-mode=%a launcher-bytes=%s launcher-path=%n' "$launcher"
} | tee real-update-stat.txt
python3 - "$new_dir/ownership.json" "$old" "$new" "$url" <<'PY'
import json,sys
own=json.load(open(sys.argv[1])); old,new,url=sys.argv[2:5]
assert own['schema_version']==2
assert own['digest']==new
assert own['app_key']==old
assert own['origin_kind']=='url'
assert bytes.fromhex(own['origin_hex']).decode()==url
assert own['owner_uid']==1000
assert own['previous_digest']==old
assert own['previous_artifact'].endswith('/backups/'+old+'.AppImage')
assert own['updated_at'] is not None
print('schema2-ownership-valid=yes')
PY
after_hash=$(sha256sum "$HOME/.config/AppImageUpdate/user.conf" | cut -d' ' -f1)
after_stat=$(stat -c '%a:%s' "$HOME/.config/AppImageUpdate/user.conf")
printf 'hash=%s stat=%s\n' "$after_hash" "$after_stat" > userdata-after.txt
test "$after_hash" = "$before_hash"
test "$after_stat" = "$before_stat"
sha256sum "$old_file" | tee real-old-after-update.txt
echo "update-checks=new-active backup-retained stable-launcher permissions user-data-and-source-preserved"

echo "== remoção da versão atualizada e preservação =="
./appimage-contract-client plan-json remove "$new" "uni027-real-remove-$run_id" > real-remove-request.json
./appimage-contract-client submit real-remove-request.json > real-remove-submit.json
remove_op=$(opid_from real-remove-submit.json); echo "$remove_op" > real-remove-opid
./appimage-contract-client wait "$remove_op" > real-remove-wait.json
expect_status real-remove-wait.json SuccessConfirmed
test ! -e "$new_dir"
test ! -e "$launcher"
sha256sum "$old_file" > real-old-after-remove.txt
cmp real-old-after-update.txt real-old-after-remove.txt
test "$(sha256sum "$HOME/.config/AppImageUpdate/user.conf" | cut -d' ' -f1)" = "$before_hash"
echo "remove-updated=managed-artifact-backup-and-launcher-removed user-data-and-source-preserved"

sudo -n sqlite3 -cmd ".timeout 5000" -header -csv /var/lib/unify/operations.sqlite3 "select operation_id,action,status,phase,target_key,outcome_detail from operation_journal where operation_id in ('$install_op','$update_op','$remove_op') order by created_at;" > real-journal.csv
cat real-journal.csv
echo "REAL_UPDATE_E2E_RESULT=PASS"
