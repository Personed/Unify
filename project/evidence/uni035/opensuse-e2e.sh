#!/bin/bash
set -Eeuo pipefail
EV=/tmp/unify-zypper-e2e-evidence
RB=/tmp/unify-zypper-rpmbuild
REPO=/opt/unify-zypper-e2e-repo
rm -rf "$EV" "$RB"; mkdir -p "$EV" "$RB"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
sudo rm -f /etc/zypp/repos.d/unify-e2e.repo
sudo zypper --non-interactive --no-refresh remove unify-zyppertest unify-zypperdep unify-zypperconflict-a unify-zypperconflict-b unify-zypperrestart >/dev/null 2>&1 || true
exec > >(tee "$EV/full-run.log") 2>&1
fail(){ echo "FALHA: $*" >&2; exit 1; }
field(){ python3 - "$1" "$2" <<'PY'
import json,sys
x=json.load(open(sys.argv[1]))
for p in sys.argv[2].split('.'): x=x[p]
print(x)
PY
}
assert_success(){ s=$(field "$1" data.operation.status 2>/dev/null||true); [ "$s" = SuccessConfirmed ] || { cat "$1"; fail "status $s"; }; }
plan_submit(){ local a=$1 p=$2 n=$3; /usr/bin/unify --json plan zypper "$a" "$p" >"$EV/$n-plan.json"; /usr/bin/unify --json submit "$EV/$n-plan.json" --yes --wait --timeout-secs 240 >"$EV/$n-submit.json" 2>"$EV/$n-stderr" || true; cat "$EV/$n-stderr"; assert_success "$EV/$n-submit.json"; }
policy(){ sudo cp /usr/share/polkit-1/actions/dev.unify.test.policy /tmp/pol; sudo sed -i "/dev.unify.operation.$1/,/<\\/action>/s/allow_any>[^<]*/allow_any>$2/" /tmp/pol; sudo cp /tmp/pol /usr/share/polkit-1/actions/dev.unify.test.policy; }

echo '== ambiente =='
cat /etc/os-release | tee "$EV/os-release.txt"
uname -m | tee "$EV/architecture.txt"
zypper --version >"$EV/zypper-version-full.txt" 2>&1; sed -n '1,3p' "$EV/zypper-version-full.txt" | tee "$EV/zypper-version.txt"
rpm --version | tee "$EV/rpm-version.txt"
sha256sum /usr/bin/unify /usr/bin/unifyd | sudo tee "$EV/binary-sha256.txt"
printf 'unify zypper user data\n' > "$HOME/unify-zypper-user-data.txt"; sha256sum "$HOME/unify-zypper-user-data.txt" | tee "$EV/user-data-before.sha256"
policy install yes; policy update yes; policy remove yes; policy cancel yes
sudo systemctl stop unifyd; sudo sh -c 'rm -f /var/lib/unify/operations.sqlite3*'; sudo rm -rf /var/lib/unify/transactions; sudo systemctl start unifyd; sleep 1; systemctl is-active unifyd | tee "$EV/service-active.txt"
/usr/bin/unify --json catalog zypper bash >"$EV/catalog-zypper-bash.json"

echo '== fixture RPM com dependência, atualização e conflito =='
buildrpm(){ local n=$1 v=$2 dep=$3 conf=$4 post=${5:-}; {
cat <<EOF
Name: $n
Version: $v
Release: 1%{?dist}
Summary: fixture UNI-035
License: MIT
EOF
[ -z "$dep" ] || echo "Requires: $dep"
[ -z "$conf" ] || echo "Conflicts: $conf"
cat <<EOF
%description
fixture
%install
mkdir -p %{buildroot}/usr/share/$n
echo '$n-$v' > %{buildroot}/usr/share/$n/data
EOF
[ -z "$post" ] || printf '%%post\n%s\n' "$post"
cat <<EOF
%files
/usr/share/$n/data
EOF
} >"$RB/SPECS/$n.spec";
rpmbuild --define "_topdir $RB" -bb "$RB/SPECS/$n.spec" >/dev/null; }
buildrpm unify-zypperdep 1.0 '' ''
buildrpm unify-zyppertest 1.0 'unify-zypperdep >= 1.0' ''
buildrpm unify-zypperconflict-a 1.0 '' 'unify-zypperconflict-b'
buildrpm unify-zypperconflict-b 1.0 '' 'unify-zypperconflict-a'
sudo rm -rf "$REPO"; sudo mkdir -p "$REPO"; sudo cp "$RB"/RPMS/*/*.rpm "$REPO"/; sudo createrepo_c "$REPO" >/dev/null
sudo tee /etc/zypp/repos.d/unify-zypper-e2e.repo >/dev/null <<EOF
[unify-zypper-e2e]
name=Unify ZYPPER E2E
baseurl=file://$REPO
enabled=1
gpgcheck=0
EOF
sudo zypper --non-interactive refresh --force unify-zypper-e2e >/dev/null

echo '== instalação real com dependência =='
rpm -qa | sort >"$EV/rpm-before.txt"
plan_submit install unify-zyppertest install
rpm -q unify-zyppertest unify-zypperdep | tee "$EV/native-after-install.txt"
python3 - <<'PY'
import json
p=json.load(open('/tmp/unify-zypper-e2e-evidence/install-plan.json'))['data']['plan']
assert p['target']['locator'].startswith('unify-zyppertest-1.0-1'),p['target']
assert p['target']['origin']=='unify-zypper-e2e',p['target']
assert any(e['kind']=='zypper_dependency_change' for e in p['effects']),p['effects']
assert len(p['target']['revision'])==64
print('plano preservou NEVRA, origem, dependência e fingerprint')
PY

echo '== atualização real com dependência =='
buildrpm unify-zypperdep 2.0 '' ''
buildrpm unify-zyppertest 2.0 'unify-zypperdep >= 2.0' ''
sudo cp "$RB"/RPMS/*/unify-zypper*2.0-1*.rpm "$REPO"/; sudo createrepo_c "$REPO" >/dev/null; sudo zypper --non-interactive refresh --force unify-zypper-e2e >/dev/null
plan_submit update unify-zyppertest update
rpm -q unify-zyppertest unify-zypperdep | tee "$EV/native-after-update.txt"
grep -q 'unify-zyppertest-2.0-1' "$EV/native-after-update.txt" || fail 'pacote não atualizou'
grep -q 'unify-zypperdep-2.0-1' "$EV/native-after-update.txt" || fail 'dependência não atualizou'

echo '== conflito explícito =='
plan_submit install unify-zypperconflict-a conflict-a
/usr/bin/unify --json plan zypper install unify-zypperconflict-b >"$EV/conflict-b-plan.json" 2>"$EV/conflict-b-plan.err" || true
cat "$EV/conflict-b-plan.err" | tee "$EV/conflict-planner.txt"
python3 - <<'PY'
import json
x=json.load(open('/tmp/unify-zypper-e2e-evidence/conflict-b-plan.json'))
msg=x['errors'][0]['message']
assert x['status']=='failed' and 'conflict' in msg.lower(),x
print('conflito nativo rejeitado antes da transação')
PY
plan_submit remove unify-zypperconflict-a conflict-a-remove

echo '== lock nativo coordenado sem remoção =='
/usr/bin/unify --json plan zypper remove unify-zyppertest >"$EV/lock-plan.json"
sudo rm -f /tmp/zypper-lock-ready
sudo sh -c 'echo $$ >/run/zypp.pid; echo ready >/tmp/zypper-lock-ready; exec sleep 120' & echo $! >/tmp/zypper-lock.pid
for i in $(seq 1 15); do [ -e /tmp/zypper-lock-ready ] && break; sleep 1; done
[ -e /tmp/zypper-lock-ready ] || fail 'pid de lock sintético não foi publicado'
/usr/bin/unify --json submit "$EV/lock-plan.json" --yes --wait --timeout-secs 3 >"$EV/lock-submit-timeout.json" 2>/dev/null || true
sudo python3 - <<'PYSQL'
import sqlite3
c=sqlite3.connect('/var/lib/unify/operations.sqlite3')
rows=c.execute("select status,phase from operation_journal order by rowid desc limit 1").fetchall()
assert rows and rows[0][0]=='queued',rows
print('operação permaneceu queued com lock nativo:',rows[0])
PYSQL
lockpid=$(sudo cat /run/zypp.pid); sudo kill "$lockpid" 2>/dev/null || true
wait $(cat /tmp/zypper-lock.pid) 2>/dev/null || true
sudo sh -c ': >/run/zypp.pid'
lockop=$(sudo python3 -c "import sqlite3;print(sqlite3.connect('/var/lib/unify/operations.sqlite3').execute('select operation_id from operation_journal order by rowid desc limit 1').fetchone()[0])")
/usr/bin/unify --json operation wait "$lockop" --timeout-secs 240 >"$EV/remove-submit.json" 2>"$EV/remove-stderr" || true
assert_success "$EV/remove-submit.json"
! rpm -q unify-zyppertest >/dev/null 2>&1 || fail 'pacote não removido'
rpm -q unify-zypperdep >"$EV/native-after-remove.txt" 2>&1 || true
cat "$EV/native-after-remove.txt"
sha256sum "$HOME/unify-zypper-user-data.txt" | tee "$EV/user-data-after.sha256"
cmp -s "$EV/user-data-before.sha256" "$EV/user-data-after.sha256" || fail 'dados do usuário mudaram'

echo '== plano obsoleto rejeitado =='
/usr/bin/unify --json plan zypper install unify-zyppertest >"$EV/stale-plan.json"
sudo zypper --non-interactive --no-refresh install unify-zyppertest >/dev/null 2>&1
/usr/bin/unify --json submit "$EV/stale-plan.json" --yes --wait --timeout-secs 60 >"$EV/stale-submit.json" 2>/dev/null || true
python3 - <<'PY'
import json
x=json.load(open('/tmp/unify-zypper-e2e-evidence/stale-submit.json'))
assert x['data']['operation']['status']=='Failed',x
print('plano obsoleto:',x['data']['operation']['status'])
PY

echo '== autorização negada antes do provider =='
policy remove no
/usr/bin/unify --json plan zypper remove unify-zyppertest >"$EV/denied-plan.json"
/usr/bin/unify --json submit "$EV/denied-plan.json" --yes --wait --timeout-secs 30 >"$EV/denied-submit.json" 2>"$EV/denied-stderr" || true
cat "$EV/denied-stderr" "$EV/denied-submit.json" 2>/dev/null | tee "$EV/denied-output.txt"
grep -Eiq 'authorization|autoriza|denied|negad' "$EV/denied-output.txt" || fail 'negação de autorização não evidenciada'
rpm -q unify-zyppertest >/dev/null || fail 'remoção ocorreu apesar de autorização negada'
policy remove yes

echo '== restart do serviço durante transação RPM =='
sudo sh -c 'mkdir -p /tmp/unify-zypper-e2e-evidence/transaction-logs-before-restart; cp /var/lib/unify/transactions/*.zypper.log /tmp/unify-zypper-e2e-evidence/transaction-logs-before-restart/ 2>/dev/null || true; rm -f /var/lib/unify/transactions/*.zypper.log'
buildrpm unify-zypperrestart 1.0 '' '' 'sleep 12'
sudo cp "$RB"/RPMS/*/unify-zypperrestart*.rpm "$REPO"/; sudo createrepo_c "$REPO" >/dev/null; sudo zypper --non-interactive refresh --force unify-zypper-e2e >/dev/null
/usr/bin/unify --json plan zypper install unify-zypperrestart >"$EV/restart-plan.json"
/usr/bin/unify --json submit "$EV/restart-plan.json" --yes --wait --timeout-secs 60 >"$EV/restart-submit.json" 2>/dev/null & spid=$!
for i in $(seq 1 20); do
  if sudo sh -c 'grep -q "install-resolvable" /var/lib/unify/transactions/*.zypper.log 2>/dev/null'; then break; fi
  sleep 1
done
sudo systemctl kill --kill-whom=main -s KILL unifyd
for i in $(seq 1 10); do
  if systemctl is-active unifyd >/dev/null 2>&1; then break; fi
  sleep 1
done
systemctl is-active unifyd | tee "$EV/service-after-restart.txt"
wait $spid || true
sleep 12
op=$(sudo python3 - <<'PY'
import sqlite3
c=sqlite3.connect('/var/lib/unify/operations.sqlite3')
print(c.execute("select operation_id from operation_journal order by rowid desc limit 1").fetchone()[0])
PY
)
/usr/bin/unify --json operation wait "$op" --timeout-secs 30 >"$EV/restart-operation.json" 2>/dev/null || true
assert_success "$EV/restart-operation.json"
rpm -q unify-zypperrestart | tee "$EV/native-after-restart.txt"

echo '== classificação e logs =='
sudo python3 - <<'PY'
import sqlite3,json
c=sqlite3.connect('/var/lib/unify/operations.sqlite3')
rows=c.execute('select operation_id,action,status,phase,coalesce(outcome_detail,"") from operation_journal order by created_at').fetchall()
open('/tmp/unify-zypper-e2e-evidence/journal-summary.json','w').write(json.dumps(rows,indent=2,ensure_ascii=False))
print('operações registradas:',len(rows))
assert any(r[2]=='success_confirmed' for r in rows)
assert any('plano' in r[4] and r[2]=='failed' for r in rows)
PY
sudo sh -c 'mkdir -p /tmp/unify-zypper-e2e-evidence/transaction-logs; cp /var/lib/unify/transactions/*.zypper.log /tmp/unify-zypper-e2e-evidence/transaction-logs/ 2>/dev/null || true; chown -R opensuse:opensuse /tmp/unify-zypper-e2e-evidence'
sha256sum "$EV"/* 2>/dev/null | sort >"$EV/artifact-sha256.txt" || true
echo 'E2E ZYPPER PASSOU'
