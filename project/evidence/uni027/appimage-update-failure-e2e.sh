#!/bin/bash
set -euo pipefail
cd /tmp
run_id=${RUN_ID:-r1}
exec > >(tee /tmp/uni027-failure-run.log) 2>&1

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
sqlscalar() { sudo -n sqlite3 -cmd ".timeout 5000" -noheader /var/lib/unify/operations.sqlite3 "$1"; }
make_fixture() {
  local seed=${run_id//[^0-9]/}
  python3 - "$1" "$(( $2 + ${seed:-0} * 20 ))" <<'PY'
import os,sys
path, marker = sys.argv[1], int(sys.argv[2])
b=bytearray(128)
b[:4]=b'\x7fELF'; b[4]=2; b[5]=1; b[6]=1; b[8:10]=b'AI'; b[10]=2; b[18]=0x3e; b[127]=marker
open(path,'wb').write(b)
os.chmod(path,0o755)
PY
}
digest_of() { sha256sum "$1" | cut -d' ' -f1; }
submit_wait() {
  local request=$1 submit=$2 wait=$3 expected=$4 op
  ./appimage-contract-client submit "$request" > "$submit"
  op=$(opid_from "$submit")
  ./appimage-contract-client wait "$op" > "$wait"
  expect_status "$wait" "$expected"
  echo "$op"
}
install_fixture() {
  local file=$1 key=$2 req=$3 sub=$4 wait=$5 op
  ./appimage-contract-client plan-json install "/tmp/$file" "$key" > "$req"
  op=$(submit_wait "$req" "$sub" "$wait" SuccessConfirmed)
  echo "$op"
}
remove_digest() {
  local digest=$1 key=$2 prefix=$3 op
  ./appimage-contract-client plan-json remove "$digest" "$key" > "$prefix-request.json"
  op=$(submit_wait "$prefix-request.json" "$prefix-submit.json" "$prefix-wait.json" SuccessConfirmed)
  echo "$op" > "$prefix-opid"
}
assert_fixture_active() {
  local digest=$1 file=$2 dir launcher
  dir="$HOME/.local/share/unify/appimages/$digest"
  launcher="$HOME/.local/share/applications/unify-appimage-${digest:0:16}.desktop"
  cmp "$file" "$dir/artifact.AppImage"
  test -f "$dir/ownership.json"
  test -f "$launcher"
  grep -q "^X-Unify-Managed-Digest=$digest$" "$launcher"
}

echo "== cenário 1: artifact baixado divergente nunca substitui ativo =="
make_fixture invalid-old.AppImage 1
invold=$(digest_of invalid-old.AppImage)
install_fixture invalid-old.AppImage uni027-invalid-install-$run_id invalid-install-request.json invalid-install-submit.json invalid-install-wait.json > invalid-install-opid
wrong=0000000000000000000000000000000000000000000000000000000000000000
realurl='https://github.com/AppImageCommunity/AppImageUpdate/releases/download/2.0.0-alpha-1-20251018/AppImageUpdate-x86_64.AppImage'
./appimage-contract-client plan-json update "$invold" url "$realurl" "$wrong" uni027-invalid-update-$run_id > invalid-update-request.json
invop=$(submit_wait invalid-update-request.json invalid-update-submit.json invalid-update-wait.json Failed)
echo "$invop" > invalid-update-opid
assert_fixture_active "$invold" invalid-old.AppImage
test ! -e "$HOME/.local/share/unify/appimages/$wrong"
invdetail=$(sqlscalar "select outcome_detail from operation_journal where operation_id='$invop';")
echo "invalid-detail=$invdetail"
printf '%s' "$invdetail" | grep -q artifact_changed
echo "invalid-update=failed-without-effect active-version-preserved"
remove_digest "$invold" uni027-invalid-remove-$run_id invalid-remove >/dev/null

echo "== cenário 2: falha de rede antes/durante download =="
make_fixture net-old.AppImage 2
netold=$(digest_of net-old.AppImage)
install_fixture net-old.AppImage uni027-net-install-$run_id net-install-request.json net-install-submit.json net-install-wait.json > net-install-opid
./appimage-contract-client plan-json update "$netold" url https://127.0.0.1:1/indisponivel.AppImage "$wrong" uni027-network-update-$run_id > network-update-request.json
netop=$(submit_wait network-update-request.json network-update-submit.json network-update-wait.json Failed)
echo "$netop" > network-update-opid
assert_fixture_active "$netold" net-old.AppImage
test ! -e "$HOME/.local/share/unify/appimages/$wrong"
echo "network-interruption=failed-without-effect active-version-preserved"
remove_digest "$netold" uni027-net-remove-$run_id net-remove >/dev/null

echo "== cenário 3: arquivo de atualização substituído após planejamento =="
make_fixture stale-old.AppImage 3
make_fixture stale-new.AppImage 4
staleold=$(digest_of stale-old.AppImage)
stalenew=$(digest_of stale-new.AppImage)
install_fixture stale-old.AppImage uni027-stale-install-$run_id stale-install-request.json stale-install-submit.json stale-install-wait.json > stale-install-opid
./appimage-contract-client plan-json update "$staleold" file /tmp/stale-new.AppImage "$stalenew" uni027-stale-update-$run_id > stale-update-request.json
python3 - <<'PY'
p='/tmp/stale-new.AppImage'
b=bytearray(open(p,'rb').read()); b[100] ^= 1; open(p,'wb').write(b)
PY
staleop=$(submit_wait stale-update-request.json stale-update-submit.json stale-update-wait.json Failed)
echo "$staleop" > stale-update-opid
assert_fixture_active "$staleold" stale-old.AppImage
test ! -e "$HOME/.local/share/unify/appimages/$stalenew"
staledetail=$(sqlscalar "select outcome_detail from operation_journal where operation_id='$staleop';")
echo "stale-detail=$staledetail"
printf '%s' "$staledetail" | grep -q 'substituído\|diverge'
echo "stale-plan=failed-before-mutation active-version-preserved"
remove_digest "$staleold" uni027-stale-remove-$run_id stale-remove >/dev/null

echo "== cenário 4: disco cheio durante staging/backup =="
make_fixture df-old.AppImage 5
make_fixture df-new.AppImage 6
dfold=$(digest_of df-old.AppImage); dfnew=$(digest_of df-new.AppImage)
mkdir -p "$HOME/.local/share/unify"
if sudo -n mountpoint -q "$HOME/.local/share/unify"; then sudo -n umount "$HOME/.local/share/unify"; fi
sudo -n mount -t tmpfs -o size=768k,uid=1000,gid=1000,mode=0700 tmpfs "$HOME/.local/share/unify"
install_fixture df-old.AppImage uni027-df-install-$run_id df-install-request.json df-install-submit.json df-install-wait.json > df-install-opid
avail=$(df --output=avail -k "$HOME/.local/share/unify" | tail -1 | tr -d " ")
blocks=$((avail - 4))
if [ "$blocks" -le 0 ]; then echo "ERRO: tmpfs sem espaço controlável" >&2; exit 1; fi
dd if=/dev/zero of="$HOME/.local/share/unify/filler.bin" bs=1K count="$blocks" conv=fsync status=none
./appimage-contract-client plan-json update "$dfold" file /tmp/df-new.AppImage "$dfnew" uni027-df-update-$run_id > df-update-request.json
dfop=$(submit_wait df-update-request.json df-update-submit.json df-update-wait.json Failed)
echo "$dfop" > df-update-opid
assert_fixture_active "$dfold" df-old.AppImage
test ! -e "$HOME/.local/share/unify/appimages/$dfnew"
dfdetail=$(sqlscalar "select outcome_detail from operation_journal where operation_id='$dfop';")
echo "diskfull-detail=$dfdetail"
printf '%s' "$dfdetail" | grep -q disk_full
sudo -n umount "$HOME/.local/share/unify"
rm -f "$HOME/.local/share/applications/unify-appimage-${dfold:0:16}.desktop"
echo "disk-full=failed-without-effect tmpfs-unmounted launcher-residue-cleaned"

echo "== cenário 5: restart do serviço durante mutação grande =="
make_fixture rst-old.AppImage 7
make_fixture rst-new.AppImage 8
truncate -s 512M rst-old.AppImage
truncate -s 512M rst-new.AppImage
rstold=$(digest_of rst-old.AppImage); rstnew=$(digest_of rst-new.AppImage)
install_fixture rst-old.AppImage uni027-restart-install-$run_id restart-install-request.json restart-install-submit.json restart-install-wait.json > restart-install-opid
./appimage-contract-client plan-json update "$rstold" file /tmp/rst-new.AppImage "$rstnew" uni027-restart-update-$run_id > restart-update-request.json
./appimage-contract-client submit restart-update-request.json > restart-update-submit.json
restart_op=$(opid_from restart-update-submit.json); echo "$restart_op" > restart-update-opid
started=no
for i in $(seq 1 1200); do
  st=$(sqlscalar "select status from operation_journal where operation_id='$restart_op';" 2>/dev/null || true)
  if [ "$st" = provider_started ]; then started=yes; break; fi
  sleep 0.05
done
if [ "$started" != yes ]; then echo 'ERRO: update não chegou a provider_started' >&2; exit 1; fi
mainpid=$(systemctl show -p MainPID --value unifyd)
echo "service-mainpid-before-kill=$mainpid"
sudo -n kill -9 "$mainpid"
sleep 0.2
ps -eo pid,user,args | grep '[u]nify-appimage-helper' > restart-helper-ps.txt || true
cat restart-helper-ps.txt
test -s restart-helper-ps.txt
for i in $(seq 1 100); do
  if [ "$(systemctl is-active unifyd 2>/dev/null || true)" = active ]; then break; fi
  sleep 0.2
done
test "$(systemctl is-active unifyd)" = active
echo "service-restarted=active"
if ! ./appimage-contract-client wait "$restart_op" > restart-update-wait.json 2>restart-update-wait-first.err; then
  ./appimage-contract-client wait "$restart_op" > restart-update-wait.json
fi
expect_status restart-update-wait.json SuccessConfirmed
rstdir="$HOME/.local/share/unify/appimages/$rstnew"
cmp rst-new.AppImage "$rstdir/artifact.AppImage"
cmp rst-old.AppImage "$rstdir/backups/$rstold.AppImage"
test ! -e "$HOME/.local/share/unify/appimages/$rstold"
echo "restart=service-recovered helper-completed backup-and-new-version-verified"
remove_digest "$rstnew" uni027-restart-remove-$run_id restart-remove >/dev/null
rm -f rst-old.AppImage rst-new.AppImage

echo "== cenário 6: cancelamento antes do provider =="
make_fixture cancel-old.AppImage 9
make_fixture cancel-new.AppImage 10
canold=$(digest_of cancel-old.AppImage); cannew=$(digest_of cancel-new.AppImage)
install_fixture cancel-old.AppImage uni027-cancel-install-$run_id cancel-install-request.json cancel-install-submit.json cancel-install-wait.json > cancel-install-opid
./appimage-contract-client plan-json update "$canold" file /tmp/cancel-new.AppImage "$cannew" uni027-cancel-queued-$run_id > cancel-queued-request.json
./appimage-contract-client submit cancel-queued-request.json > cancel-queued-submit.json
cancelop=$(opid_from cancel-queued-submit.json); echo "$cancelop" > cancel-queued-opid
./appimage-contract-client cancel "$cancelop" > cancel-queued-cancel.json
cat cancel-queued-cancel.json
python3 - <<'PY2'
import json
v=json.load(open('cancel-queued-cancel.json'))
assert v['outcome']=='cancelled', v
print('cancel-outcome=cancelled-before-provider')
PY2
./appimage-contract-client wait "$cancelop" > cancel-queued-wait.json
expect_status cancel-queued-wait.json Cancelled
assert_fixture_active "$canold" cancel-old.AppImage
test ! -e "$HOME/.local/share/unify/appimages/$cannew"
echo "cancellation=queued-operation-cancelled-before-mutation active-version-preserved"
remove_digest "$canold" uni027-cancel-remove-$run_id cancel-remove >/dev/null
rm -f cancel-old.AppImage cancel-new.AppImage invalid-old.AppImage net-old.AppImage stale-old.AppImage stale-new.AppImage df-old.AppImage df-new.AppImage

echo "== journal e logs =="
sudo -n sqlite3 -cmd ".timeout 5000" -header -csv /var/lib/unify/operations.sqlite3 "select operation_id,action,status,phase,target_key,outcome_detail from operation_journal order by created_at;" > failure-journal.csv
cat failure-journal.csv
echo "FAILURE_UPDATE_E2E_RESULT=PASS"
