#!/bin/bash
set -euo pipefail
cd /tmp
exec > >(tee /tmp/uni026-failure-run.log) 2>&1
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
  echo "status:$2:$1"
}
sqlscalar() { sudo -n sqlite3 -cmd ".timeout 5000" -noheader /var/lib/unify/operations.sqlite3 "$1"; }

echo "== disk full em tmpfs pequena =="
cp fixture.AppImage diskfull.AppImage
printf '\1' >> diskfull.AppImage
disk_digest=$(sha256sum diskfull.AppImage | cut -d' ' -f1)
mkdir -p "$HOME/.local/share/unify"
if sudo -n mountpoint -q "$HOME/.local/share/unify"; then sudo -n umount "$HOME/.local/share/unify"; fi
sudo -n mount -t tmpfs -o size=768k,uid=1000,gid=1000,mode=0700 tmpfs "$HOME/.local/share/unify"
./appimage-contract-client plan-json install /tmp/diskfull.AppImage uni026-disk-full-r5 > diskfull-request.json
./appimage-contract-client submit diskfull-request.json > diskfull-submit.json
disk_op=$(opid_from diskfull-submit.json); echo "$disk_op" > diskfull-opid
./appimage-contract-client wait "$disk_op" > diskfull-wait.json
expect_status diskfull-wait.json Failed
detail=$(sqlscalar "select outcome_detail from operation_journal where operation_id='$disk_op';")
echo "diskfull-detail=$detail"
printf '%s' "$detail" | grep -q 'disk_full'
if [ -e "$HOME/.local/share/unify/appimages/$disk_digest/artifact.AppImage" ]; then echo 'ERRO: artifact presente em disk full' >&2; exit 1; fi
sudo -n umount "$HOME/.local/share/unify"
echo "diskfull=failed-without-effect-and-unmounted"

echo "== autorização negada para UID diverso =="
cp fixture.AppImage authdenied.AppImage
printf '\2' >> authdenied.AppImage
./appimage-contract-client plan-json install /tmp/authdenied.AppImage uni026-auth-denied-r5 > authdenied-request.json
python3 - <<'PY'
import json
p='authdenied-request.json'
v=json.load(open(p))
v['plan']['target']['owner_uid']=1001
v['resource_key']='appimage/user/1001'
open(p,'w').write(json.dumps(v))
PY
if ./appimage-contract-client submit authdenied-request.json > authdenied-submit.json 2>authdenied-error.txt; then
  echo 'ERRO: submissão com UID diverso foi aceita' >&2; exit 1
fi
cat authdenied-error.txt
count=$(sqlscalar "select count(*) from operation_journal where idempotency_key='uni026-auth-denied-r5';")
test "$count" = 0
echo "authorization-denied=no-operation-enqueued"

echo "== restart do serviço durante mutação grande =="
cp fixture.AppImage large-restart.AppImage
truncate -s 512M large-restart.AppImage
large_digest=$(sha256sum large-restart.AppImage | cut -d' ' -f1)
echo "$large_digest" > large-digest
./appimage-contract-client plan-json install /tmp/large-restart.AppImage uni026-restart-r5 > restart-request.json
./appimage-contract-client submit restart-request.json > restart-submit.json
restart_op=$(opid_from restart-submit.json); echo "$restart_op" > restart-opid
started=no
for i in $(seq 1 300); do
  st=$(sqlscalar "select status from operation_journal where operation_id='$restart_op';" 2>/dev/null || true)
  if [ "$st" = provider_started ]; then started=yes; break; fi
  sleep 0.1
done
if [ "$started" != yes ]; then echo 'ERRO: helper não chegou a provider_started' >&2; exit 1; fi
mainpid=$(systemctl show -p MainPID --value unifyd)
echo "service-mainpid=$mainpid"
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
./appimage-contract-client wait "$restart_op" > restart-wait.json
expect_status restart-wait.json SuccessConfirmed
large_dir="$HOME/.local/share/unify/appimages/$large_digest"
test -f "$large_dir/artifact.AppImage"
cmp large-restart.AppImage "$large_dir/artifact.AppImage"
test ! -e /tmp/unify-appimage-executed
echo "restart-recovery=success-confirmed-after-helper-completion"

echo "== limpeza da instalação grande =="
./appimage-contract-client plan-json remove "$large_digest" uni026-restart-cleanup-r5 > restart-remove-request.json
./appimage-contract-client submit restart-remove-request.json > restart-remove-submit.json
rmop=$(opid_from restart-remove-submit.json); echo "$rmop" > restart-remove-opid
./appimage-contract-client wait "$rmop" > restart-remove-wait.json
expect_status restart-remove-wait.json SuccessConfirmed
rm -f large-restart.AppImage diskfull.AppImage authdenied.AppImage

echo "== journal de falhas =="
sudo -n sqlite3 -cmd ".timeout 5000" -header -csv /var/lib/unify/operations.sqlite3 "select operation_id,action,status,phase,target_key,outcome_detail from operation_journal order by created_at;" > failure-journal.csv
cat failure-journal.csv
echo "FAILURE_E2E_RESULT=PASS"
