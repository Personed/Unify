#!/bin/bash
set -Eeuo pipefail

EV=/tmp/unify-apt-e2e-evidence
REPO=/tmp/unify-apt-e2e-repo
UPDATE_PACKAGE=${UPDATE_PACKAGE:-distro-info}
UPDATE_DEPENDENCY=${UPDATE_DEPENDENCY:-python3-distro-info}
UPDATE_EXPECTED_VERSION=${UPDATE_EXPECTED_VERSION:-1.7ubuntu0.1}
UPDATE_INSTALLED_VERSION=${UPDATE_INSTALLED_VERSION:-1.7build1}
rm -rf "$EV" "$REPO"
mkdir -p "$EV" "$REPO"
# Higienização do ambiente descartável para que a evidência seja repetível.
pkill -f 'http.server 18080|unify-reset-server.py' 2>/dev/null || true
sudo apt-get purge -y unify-configtest unify-conflict-a unify-conflict-b unify-nettest unify-diskfull unify-restarttest >/dev/null 2>&1 || true
sudo rm -f /etc/unify-configtest.conf
sudo apt-get remove -y sl >/dev/null 2>&1 || true
if dpkg-query -W -f='${Version}' "$UPDATE_PACKAGE" 2>/dev/null | grep -Fxq "$UPDATE_EXPECTED_VERSION"; then
  sudo apt-get install -y --allow-downgrades "$UPDATE_PACKAGE=$UPDATE_INSTALLED_VERSION" "$UPDATE_DEPENDENCY=$UPDATE_INSTALLED_VERSION" >/dev/null 2>&1 || true
fi
exec > >(tee "$EV/full-run.log") 2>&1

fail() { echo "FALHA: $*" >&2; exit 1; }
json_field() { python3 - "$1" "$2" <<'PY'
import json,sys
obj=json.load(open(sys.argv[1]))
for part in sys.argv[2].split('.'):
    obj=obj[part]
print(obj)
PY
}
assert_success() {
  local file=$1
  local status
  status=$(json_field "$file" data.operation.status 2>/dev/null || true)
  [ "$status" = SuccessConfirmed ] || { cat "$file"; fail "operação não confirmada: $status"; }
}
plan_submit() {
  local action=$1 package=$2 prefix=$3
  /usr/bin/unify --json plan apt "$action" "$package" > "$EV/$prefix-plan.json"
  /usr/bin/unify --json submit "$EV/$prefix-plan.json" --yes --wait --timeout-secs 180 > "$EV/$prefix-submit.json" 2>"$EV/$prefix-submit.stderr" || true
  cat "$EV/$prefix-submit.stderr"
  assert_success "$EV/$prefix-submit.json"
}

echo '== ambiente =='
cat /etc/os-release | tee "$EV/os-release.txt"
uname -m | tee "$EV/architecture.txt"
dpkg --print-architecture | tee "$EV/dpkg-architecture.txt"
sha256sum /usr/bin/unify /usr/bin/unifyd | sudo tee "$EV/binary-sha256.txt"
apt-cache policy apt dpkg > "$EV/apt-versions-full.txt" 2>&1 || true
sed -n '1,20p' "$EV/apt-versions-full.txt" | tee "$EV/apt-versions.txt"
printf 'unify apt user data\n' > /home/ubuntu/unify-apt-user-data.txt
sha256sum /home/ubuntu/unify-apt-user-data.txt | tee "$EV/user-data-before.sha256"

sudo systemctl stop unifyd
sudo rm -f /var/lib/unify/operations.sqlite3 /var/lib/unify/operations.sqlite3-shm /var/lib/unify/operations.sqlite3-wal
sudo mkdir -p /var/lib/unify/transactions
sudo sh -c "rm -f /var/lib/unify/transactions/*.apt.log"
sudo systemctl start unifyd
sleep 1
systemctl is-active unifyd | tee "$EV/service-active.txt"

# Catálogo read-only real antes de mutações.
/usr/bin/unify --json catalog apt sl > "$EV/catalog-apt-sl.json"

echo '== fixture APT local: pacotes de configuração/conflito/rede =='
build_pkg() {
  local name=$1 version=$2 conflicts=$3 config_value=$4
  local root="/tmp/pkgbuild-$name-$version"
  rm -rf "$root"
  mkdir -p "$root/DEBIAN" "$root/usr/share/$name"
  cat > "$root/DEBIAN/control" <<CTL
Package: $name
Version: $version
Architecture: all
Maintainer: Unify E2E <root@localhost>
Description: Fixture descartavel UNI-033 $name
CTL
  if [ -n "$conflicts" ]; then echo "Conflicts: $conflicts" >> "$root/DEBIAN/control"; fi
  printf 'fixture %s %s\n' "$name" "$version" > "$root/usr/share/$name/data"
  if [ -n "$config_value" ]; then
    mkdir -p "$root/etc"
    printf '%s\n' "$config_value" > "$root/etc/unify-configtest.conf"
    printf '/etc/unify-configtest.conf\n' > "$root/DEBIAN/conffiles"
  fi
  dpkg-deb --build "$root" "$REPO/${name}_${version}_all.deb" >/dev/null
}
build_pkg unify-configtest 1.0-1 '' 'managed-default-v1'
build_pkg unify-conflict-a 1.0-1 unify-conflict-b ''
build_pkg unify-conflict-b 1.0-1 unify-conflict-a ''
build_pkg unify-nettest 1.0-1 '' ''

# Pacote cujo payload de 2 MiB é direcionado a um tmpfs de 1 MiB no cenário ENOSPC.
root=/tmp/pkgbuild-unify-diskfull
rm -rf "$root"
mkdir -p "$root/DEBIAN" "$root/usr/share/unify-diskfull"
cat > "$root/DEBIAN/control" <<'CTL'
Package: unify-diskfull
Version: 1.0-1
Architecture: all
Maintainer: Unify E2E <root@localhost>
Description: Fixture descartavel UNI-033 ENOSPC
CTL
dd if=/dev/zero of="$root/usr/share/unify-diskfull/payload.bin" bs=1M count=2 status=none
dpkg-deb --build "$root" "$REPO/unify-diskfull_1.0-1_all.deb" >/dev/null

# Pacote com postinst lento para criar uma janela real de restart do serviço
# depois que dpkg já iniciou a configuração da transação.
root=/tmp/pkgbuild-unify-restarttest
rm -rf "$root"
mkdir -p "$root/DEBIAN" "$root/usr/share/unify-restarttest"
cat > "$root/DEBIAN/control" <<'CTL'
Package: unify-restarttest
Version: 1.0-1
Architecture: all
Maintainer: Unify E2E <root@localhost>
Description: Fixture descartavel UNI-033 restart
CTL
printf 'fixture restarttest\n' > "$root/usr/share/unify-restarttest/data"
cat > "$root/DEBIAN/postinst" <<'SH'
#!/bin/sh
sleep 12
SH
chmod 755 "$root/DEBIAN/postinst"
dpkg-deb --build "$root" "$REPO/unify-restarttest_1.0-1_all.deb" >/dev/null
(cd "$REPO" && apt-ftparchive packages . > Packages && gzip -c Packages > Packages.gz)
echo 'deb [trusted=yes] http://127.0.0.1:18080 ./' | sudo tee /etc/apt/sources.list.d/unify-apt-e2e.list >/dev/null
python3 -m http.server 18080 --directory "$REPO" >"$EV/http-repo.log" 2>&1 & echo $! > /tmp/unify-repo.pid
sleep 1
sudo apt-get update > "$EV/apt-update.log" 2>&1

echo '== instalação real sl =='
before=$(dpkg-query -W -f='${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n' 2>/dev/null | sort)
printf '%s\n' "$before" > "$EV/dpkg-before-install.txt"
plan_submit install sl install-sl
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}\n' sl | tee "$EV/native-after-install-sl.txt"
sl_version=$(json_field "$EV/install-sl-plan.json" data.plan.to_version)
grep -q "sl|amd64|$sl_version|installed" "$EV/native-after-install-sl.txt" || fail 'sl não ficou instalado'

echo '== atualização real do pacote selecionado com dependência =='
plan_submit update "$UPDATE_PACKAGE" update-distro-info
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}\n' "$UPDATE_PACKAGE" "$UPDATE_DEPENDENCY" | tee "$EV/native-after-update-distro-info.txt"
grep -q "$UPDATE_PACKAGE|amd64|$UPDATE_EXPECTED_VERSION|installed" "$EV/native-after-update-distro-info.txt" || fail "$UPDATE_PACKAGE não atualizou"
grep -Eq "$UPDATE_DEPENDENCY\|[^|]*\|$UPDATE_EXPECTED_VERSION\|installed" "$EV/native-after-update-distro-info.txt" || fail 'dependência não atualizou'
python3 - <<'PY'
import json
p=json.load(open('/tmp/unify-apt-e2e-evidence/update-distro-info-plan.json'))['data']['plan']
kinds=[e['kind'] for e in p['effects']]
assert 'apt_dependency_change' in kinds, kinds
print('dependências explícitas no plano:', kinds)
PY

echo '== remoção real sl sem purge =='
plan_submit remove sl remove-sl
if dpkg-query -W sl > "$EV/native-after-remove-sl.txt" 2>&1; then
  cat "$EV/native-after-remove-sl.txt"
  fail 'sl continua presente após remoção'
fi
cat "$EV/native-after-remove-sl.txt"

echo '== instalação/atualização com conffile preservado e remoção sem purge =='
plan_submit install unify-configtest config-install
printf 'user-edited-marker\n' | sudo tee -a /etc/unify-configtest.conf >/dev/null
sha256sum /etc/unify-configtest.conf | tee "$EV/config-before-update.sha256"
# publica a versão 2 somente depois da instalação inicial.
build_pkg unify-configtest 2.0-1 '' 'managed-default-v2'
(cd "$REPO" && apt-ftparchive packages . > Packages && gzip -c Packages > Packages.gz)
sudo apt-get update > "$EV/apt-update-v2.log" 2>&1
plan_submit update unify-configtest config-update
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}\n' unify-configtest | tee "$EV/native-after-config-update.txt"
sha256sum /etc/unify-configtest.conf | tee "$EV/config-after-update.sha256"
grep -q 'user-edited-marker' /etc/unify-configtest.conf || fail 'edição de conffile não preservada'
! grep -q 'managed-default-v2' /etc/unify-configtest.conf || fail 'conffile foi substituído indevidamente'
plan_submit remove unify-configtest config-remove
[ -f /etc/unify-configtest.conf ] || fail 'conffile sumiu em remove sem purge'
grep -q 'user-edited-marker' /etc/unify-configtest.conf || fail 'conffile não preservado após remoção'
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}\n' unify-configtest > "$EV/native-after-config-remove.txt" 2>&1 || true
cat "$EV/native-after-config-remove.txt"

echo '== conflito explícito no plano e resultado =='
plan_submit install unify-conflict-a conflict-a-install
/usr/bin/unify --json plan apt install unify-conflict-b > "$EV/conflict-b-plan.json"
python3 - <<'PY'
import json
p=json.load(open('/tmp/unify-apt-e2e-evidence/conflict-b-plan.json'))['data']['plan']
rows=[(e['kind'],e['description']) for e in p['effects']]
print(rows)
assert any(e[0]=='apt_conflict_or_dependency_remove' and 'unify-conflict-a' in e[1] for e in rows), rows
PY
/usr/bin/unify --json submit "$EV/conflict-b-plan.json" --yes --wait --timeout-secs 120 > "$EV/conflict-b-submit.json" 2>"$EV/conflict-b-submit.stderr" || true
assert_success "$EV/conflict-b-submit.json"
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}\n' unify-conflict-a unify-conflict-b > "$EV/native-after-conflict.txt" 2>&1 || true
cat "$EV/native-after-conflict.txt"
grep -q 'unify-conflict-b|all|1.0-1|installed' "$EV/native-after-conflict.txt" || fail 'pacote conflitante B não instalado'
! grep -q 'unify-conflict-a|all|1.0-1|installed' "$EV/native-after-conflict.txt" || fail 'conflito A não removido'

echo '== plano obsoleto rejeitado antes da transação =='
/usr/bin/unify --json plan apt install sl > "$EV/stale-plan.json"
sudo apt-get install -y sl > "$EV/stale-native-install.log" 2>&1
/usr/bin/unify --json submit "$EV/stale-plan.json" --yes --wait --timeout-secs 60 > "$EV/stale-submit.json" 2>"$EV/stale-submit.stderr" || true
python3 - <<'PY'
import json
x=json.load(open('/tmp/unify-apt-e2e-evidence/stale-submit.json'))
op=x['data'].get('operation') or {}
print(op.get('status'))
assert op.get('status')=='Failed', op
PY
stale_op=$(python3 - <<'PY'
import json
print(json.load(open('/tmp/unify-apt-e2e-evidence/stale-submit.json'))['data']['operation']['operation_id'])
PY
)
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select outcome_detail from operation_journal where operation_id='$stale_op'" | tee "$EV/stale-journal-detail.txt"
grep -Eqi 'plano rejeitado|obsoleto' "$EV/stale-journal-detail.txt" || fail 'plano obsoleto não foi classificado no journal'

echo '== autorização negada não enfileira nem escreve =='
sudo sed -i 's#<action id="dev.unify.operation.install">#<action id="dev.unify.operation.install">#' /usr/share/polkit-1/actions/dev.unify.policy
sudo python3 - <<'PY'
p='/usr/share/polkit-1/actions/dev.unify.policy'
s=open(p).read()
start=s.index('<action id="dev.unify.operation.install">')
end=s.index('</action>',start)
block=s[start:end]
block=block.replace('<allow_any>yes</allow_any><allow_inactive>yes</allow_inactive><allow_active>yes</allow_active>','<allow_any>no</allow_any><allow_inactive>no</allow_inactive><allow_active>no</allow_active>')
s=s[:start]+block+s[end:]
open(p,'w').write(s)
PY
sudo apt-get remove -y sl > /dev/null 2>&1
/usr/bin/unify --json plan apt install sl > "$EV/denied-plan.json"
/usr/bin/unify --json submit "$EV/denied-plan.json" --yes > "$EV/denied-submit.json" 2>"$EV/denied-submit.stderr" && rc=0 || rc=$?
echo "$rc" > "$EV/denied-submit.rc"
cat "$EV/denied-submit.stderr" "$EV/denied-submit.json"
if dpkg-query -W sl >/dev/null 2>&1; then fail 'pacote instalado apesar de autorização negada'; fi
! grep -q 'operation_id' "$EV/denied-submit.json" || fail 'operação foi enfileirada apesar da negativa'
sudo python3 - <<'PY'
p='/usr/share/polkit-1/actions/dev.unify.policy'
s=open(p).read()
start=s.index('<action id="dev.unify.operation.install">')
end=s.index('</action>',start)
block=s[start:end].replace('<allow_any>no</allow_any><allow_inactive>no</allow_inactive><allow_active>no</allow_active>','<allow_any>yes</allow_any><allow_inactive>yes</allow_inactive><allow_active>yes</allow_active>')
open(p,'w').write(s[:start]+block+s[end:])
PY

echo '== lock nativo: operação espera/depois conclui, sem remover lock =='
stat -c '%n %s %Y %a' /var/lib/dpkg/lock-frontend | tee "$EV/lock-before.stat"
cat > /tmp/unify-hold-apt-lock.py <<'PY'
import fcntl,time
f=open('/var/lib/dpkg/lock-frontend','r+')
fcntl.lockf(f,fcntl.LOCK_EX)
print('locked',flush=True)
time.sleep(8)
PY
sudo python3 /tmp/unify-hold-apt-lock.py > "$EV/lock-holder.log" 2>&1 & echo $! > /tmp/unify-lock-holder.pid
sleep 1
/usr/bin/unify --json plan apt install sl > "$EV/lock-plan.json"
/usr/bin/unify --json submit "$EV/lock-plan.json" --yes > "$EV/lock-submit-queued.json"
op=$(json_field "$EV/lock-submit-queued.json" data.submission.operation_id)
echo "$op" > "$EV/lock-operation-id.txt"
sleep 3
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select status,phase from operation_journal where operation_id='$op'" | tee "$EV/lock-status-during.txt"
grep -Eq '^queued\|' "$EV/lock-status-during.txt" || fail 'operação não permaneceu enfileirada com lock externo'
wait "$(cat /tmp/unify-lock-holder.pid)" || true
/usr/bin/unify --json operation wait "$op" --timeout-secs 90 > "$EV/lock-wait.json"
assert_success "$EV/lock-wait.json"
stat -c '%n %s %Y %a' /var/lib/dpkg/lock-frontend | tee "$EV/lock-after.stat"
[ -f /var/lib/dpkg/lock-frontend ] || fail 'arquivo de lock nativo removido'

echo '== cancelamento antes do provider durante lock =='
sudo apt-get remove -y sl >/dev/null 2>&1
sudo python3 /tmp/unify-hold-apt-lock.py > "$EV/cancel-lock-holder.log" 2>&1 & echo $! > /tmp/unify-lock-holder.pid
sleep 1
/usr/bin/unify --json plan apt install sl > "$EV/cancel-plan.json"
/usr/bin/unify --json submit "$EV/cancel-plan.json" --yes > "$EV/cancel-submit.json"
cop=$(json_field "$EV/cancel-submit.json" data.submission.operation_id)
echo "$cop" > "$EV/cancel-operation-id.txt"
/usr/bin/unify --json operation cancel "$cop" > "$EV/cancel-result.json"
wait "$(cat /tmp/unify-lock-holder.pid)" || true
sleep 2
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select status,phase,cancel_requested from operation_journal where operation_id='$cop'" | tee "$EV/cancel-journal-status.txt"
grep -Eq '^cancelled\|completed\|' "$EV/cancel-journal-status.txt" || fail 'cancelamento antes do provider não foi registrado'
if dpkg-query -W sl >/dev/null 2>&1; then fail 'pacote instalado apesar do cancelamento'; fi

echo '== disco cheio real em tmpfs do payload; journal permanece íntegro =='
sudo mkdir -p /usr/share/unify-diskfull
sudo umount /usr/share/unify-diskfull 2>/dev/null || true
sudo mount -t tmpfs -o size=1M tmpfs /usr/share/unify-diskfull
/usr/bin/unify --json plan apt install unify-diskfull > "$EV/diskfull-plan.json"
/usr/bin/unify --json submit "$EV/diskfull-plan.json" --yes --wait --timeout-secs 90 > "$EV/diskfull-submit.json" 2>"$EV/diskfull-submit.stderr" || true
python3 - <<'PY'
import json
x=json.load(open('/tmp/unify-apt-e2e-evidence/diskfull-submit.json'))
op=x['data'].get('operation') or {}
print(op.get('status'))
assert op.get('status') in ('Failed','PartialFailure'), op
PY
df_op=$(python3 - <<'PY'
import json
print(json.load(open('/tmp/unify-apt-e2e-evidence/diskfull-submit.json'))['data']['operation']['operation_id'])
PY
)
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select status,outcome_detail from operation_journal where operation_id='$df_op'" | tee "$EV/diskfull-journal-detail.txt"
grep -q 'disk_full' "$EV/diskfull-journal-detail.txt" || fail 'ENOSPC não classificado como disk_full'
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}
' unify-diskfull > "$EV/diskfull-dpkg-state.txt" 2>&1 || true
cat "$EV/diskfull-dpkg-state.txt"
! grep -q '|installed' "$EV/diskfull-dpkg-state.txt" || fail 'pacote diskfull não deveria estar instalado'
sudo umount /usr/share/unify-diskfull
sudo apt-get purge -y unify-diskfull > "$EV/diskfull-native-cleanup.log" 2>&1 || true
sha256sum /home/ubuntu/unify-apt-user-data.txt | cmp - "$EV/user-data-before.sha256" || fail 'dados do usuário alterados no cenário de disco cheio'

echo '== restart do serviço durante transação nativa; reconciliação espera lock =='
/usr/bin/unify --json plan apt install unify-restarttest > "$EV/restart-plan.json"
/usr/bin/unify --json submit "$EV/restart-plan.json" --yes > "$EV/restart-submit-queued.json"
restart_op=$(json_field "$EV/restart-submit-queued.json" data.submission.operation_id)
echo "$restart_op" > "$EV/restart-operation-id.txt"
for _ in $(seq 1 80); do
  if sudo test -f "/var/lib/unify/transactions/$restart_op.apt.log" && sudo grep -q 'Setting up unify-restarttest' "/var/lib/unify/transactions/$restart_op.apt.log" 2>/dev/null; then
    break
  fi
  sleep 0.2
done
sudo cat "/var/lib/unify/transactions/$restart_op.apt.log" > "$EV/restart-before-kill.apt.log" 2>/dev/null || true
grep -q 'Setting up unify-restarttest' "$EV/restart-before-kill.apt.log" || fail 'transação de restart não alcançou configuração do pacote'
date +%s > "$EV/restart-kill-time.txt"
sudo systemctl kill --kill-whom=main -s KILL unifyd
sleep 2
systemctl is-active unifyd | tee "$EV/restart-service-after-kill.txt" || true
/usr/bin/unify --json operation wait "$restart_op" --timeout-secs 90 > "$EV/restart-wait.json"
assert_success "$EV/restart-wait.json"
dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}
' unify-restarttest | tee "$EV/restart-dpkg-state.txt"
grep -q 'unify-restarttest|all|1.0-1|installed' "$EV/restart-dpkg-state.txt" || fail 'restarttest não reconciliou instalado'
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select operation_id,status,phase,outcome_detail from operation_journal where operation_id='$restart_op'" | tee "$EV/restart-journal-final.txt"

echo '== falha de rede/fonte durante download =='
sudo rm -f /var/cache/apt/archives/unify-nettest_*.deb /var/cache/apt/archives/partial/unify-nettest_*.deb
kill "$(cat /tmp/unify-repo.pid)" 2>/dev/null || true
cat > /tmp/unify-reset-server.py <<'PY'
import socket
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(('127.0.0.1',18080)); s.listen(20)
print('reset-server-ready',flush=True)
while True:
 c,_=s.accept(); c.close()
PY
python3 /tmp/unify-reset-server.py > "$EV/reset-server.log" 2>&1 & echo $! > /tmp/unify-reset.pid
sleep 1
/usr/bin/unify --json plan apt install unify-nettest > "$EV/network-plan.json"
/usr/bin/unify --json submit "$EV/network-plan.json" --yes --wait --timeout-secs 90 > "$EV/network-submit.json" 2>"$EV/network-submit.stderr" || true
python3 - "$EV/network-submit.json" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]))
op=x['data'].get('operation') or {}
print(op.get('status'),op.get('outcome_detail'))
assert op.get('status')=='Failed', op
print(op['operation_id'])
open('/tmp/unify-apt-e2e-evidence/network-operation-id.txt','w').write(op['operation_id'])
PY
if dpkg-query -W unify-nettest >/dev/null 2>&1; then fail 'unify-nettest instalado apesar da falha de rede'; fi
net_op=$(cat "$EV/network-operation-id.txt")
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select outcome_detail from operation_journal where operation_id='$net_op'" | tee "$EV/network-journal-detail.txt"
grep -q 'network_interruption' "$EV/network-journal-detail.txt" || fail 'rede não classificada no journal'
kill "$(cat /tmp/unify-reset.pid)" 2>/dev/null || true

echo '== comparação final com dpkg/APT e preservação =='
dpkg-query -W -f='${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n' 2>/dev/null | sort > "$EV/dpkg-final.txt"
apt-cache policy sl distro-info unify-conflict-b unify-configtest 2>&1 | tee "$EV/apt-policy-final.txt"
sha256sum /home/ubuntu/unify-apt-user-data.txt | tee "$EV/user-data-after.sha256"
cmp "$EV/user-data-before.sha256" "$EV/user-data-after.sha256" || fail 'dados do usuário alterados'
sudo sqlite3 /var/lib/unify/operations.sqlite3 "select operation_id,action,target_key,status,phase,coalesce(outcome_detail,'') from operation_journal order by created_at" > "$EV/journal-final.tsv"
sudo journalctl -u unifyd --since '-30 min' --no-pager > "$EV/unifyd-journal.log" 2>&1 || true
ls -l /var/lib/dpkg/lock-frontend /var/lib/dpkg/lock /var/lib/apt/lists/lock /var/cache/apt/archives/lock | tee "$EV/native-locks-final.txt"
sudo sh -c "cp /var/lib/unify/transactions/*.apt.log '$EV' 2>/dev/null || true"
sudo chown "$(id -u):$(id -g)" "$EV"/*.apt.log 2>/dev/null || true
echo 'RESULTADO: PASSOU' | tee "$EV/result.txt"
