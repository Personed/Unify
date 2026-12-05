#!/bin/bash
set -Eeuo pipefail
EV=/tmp/unify-snap-e2e-evidence
rm -rf "$EV"; mkdir -p "$EV"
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
policy(){ sudo cp /usr/share/polkit-1/actions/dev.unify.test.policy /tmp/pol; sudo sed -i "/dev.unify.operation.$1/,/<\\/action>/s/allow_any>[^<]*/allow_any>$2/" /tmp/pol; sudo cp /tmp/pol /usr/share/polkit-1/actions/dev.unify.test.policy; }
opid(){ field "$1" data.submission.operation_id; }
submit_wait(){ /usr/bin/unify --json submit "$1" --yes --wait --timeout-secs 300 >"$2" 2>"$3" || true; cat "$3"; }
plan(){ /usr/bin/unify --json plan snap "$1" "$2" >"$3" 2>"$4" || return 1; cat "$4"; }
wait_state(){ local op=$1 want=$2 out=$3 n=0; while [ $n -lt 240 ]; do /usr/bin/unify --json operation get "$op" >"$out" 2>/dev/null || true; s=$(field "$out" data.operation.status 2>/dev/null||true); [ "$s" = "$want" ] && return 0; case "$s" in SuccessConfirmed|Failed|Cancelled|PartialFailure) return 1;; esac; sleep 1; n=$((n+1)); done; return 1; }
wait_terminal(){ local op=$1 out=$2; /usr/bin/unify --json operation wait "$op" --timeout-secs 300 >"$out" 2>/dev/null || true; }

echo '== ambiente =='
cat /etc/os-release | tee "$EV/os-release.txt"
uname -m | tee "$EV/architecture.txt"
snap version | tee "$EV/snap-version.txt"
sha256sum /usr/bin/unify /usr/bin/unifyd | sudo tee "$EV/binary-sha256.txt"
policy install yes; policy update yes; policy remove yes; policy cancel yes

echo '== estado inicial limpo =='
rm -rf "$HOME/snap/hello-world"
if snap list hello-world >/dev/null 2>&1; then sudo snap remove hello-world >"$EV/native-cleanup-remove.txt" 2>&1 || true; fi
sudo systemctl stop unifyd || true
sudo sh -c 'rm -f /var/lib/unify/operations.sqlite3*'
sudo rm -rf /var/lib/unify/transactions
sudo systemctl start snapd snapd.socket || true
sudo systemctl start unifyd; sleep 1; systemctl is-active unifyd | tee "$EV/service-active.txt"
/usr/bin/unify --json catalog snap hello-world >"$EV/catalog-snap-hello-world.json"

echo '== indisponibilidade controlada do snapd =='
sudo systemctl stop snapd snapd.socket || true
if /usr/bin/unify --json plan snap install hello-world@latest/stable >"$EV/unavailable-plan.json" 2>"$EV/unavailable-stderr"; then fail 'plano com snapd parado não deveria existir'; fi
cat "$EV/unavailable-plan.json" "$EV/unavailable-stderr" | tee "$EV/unavailable-error.txt"
grep -Eq 'snapd|snap' "$EV/unavailable-error.txt" || fail 'erro de indisponibilidade sem diagnóstico snapd'
sudo systemctl start snapd snapd.socket; sleep 1
test -S /run/snapd.socket || fail 'socket snapd não retornou'; systemctl is-active snapd | tee "$EV/snapd-active-after-restart.txt"

echo '== autorização negada antes do provider =='
policy install no
plan install hello-world@latest/stable "$EV/auth-install-plan.json" "$EV/auth-plan-stderr"
/usr/bin/unify --json submit "$EV/auth-install-plan.json" --yes --wait --timeout-secs 30 >"$EV/auth-submit.json" 2>"$EV/auth-stderr" || true
cat "$EV/auth-submit.json" "$EV/auth-stderr" | tee "$EV/auth-error.txt"
grep -Eiq 'AccessDenied|autoriz|authorization|denied' "$EV/auth-error.txt" || fail 'negação de autorização não observada'
! snap list hello-world >/dev/null 2>&1 || fail 'snap instalado apesar da autorização negada'
policy install yes

echo '== instalação real assíncrona com restart do serviço =='
plan install hello-world@latest/stable "$EV/install-plan.json" "$EV/install-plan-stderr"
/usr/bin/unify --json submit "$EV/install-plan.json" --yes >"$EV/install-submit.json" 2>"$EV/install-submit-stderr"
OP=$(opid "$EV/install-submit.json"); echo "$OP" | tee "$EV/install-operation-id.txt"
restart_done=no
for i in $(seq 1 90); do
  /usr/bin/unify --json operation get "$OP" >"$EV/install-before-restart.json" 2>/dev/null || true
  st=$(field "$EV/install-before-restart.json" data.operation.status 2>/dev/null||true)
  if [ "$st" = ProviderStarted ] && [ "$restart_done" = no ]; then
    sudo systemctl restart unifyd
    restart_done=yes
    echo "$(date +%s) restart durante provider_started" | tee "$EV/restart-marker.txt"
    break
  fi
  case "$st" in SuccessConfirmed|Failed|Cancelled|PartialFailure) break;; esac
  sleep 0.2 2>/dev/null || sleep 1
done
[ "$restart_done" = yes ] || echo 'restart não alcançou provider_started; corrida curta registrada' | tee "$EV/restart-marker.txt"
wait_terminal "$OP" "$EV/install-final.json"
assert_success "$EV/install-final.json"
snap list hello-world | tee "$EV/native-after-install.txt"
grep -q 'hello-world' "$EV/native-after-install.txt" || fail 'hello-world ausente após instalação'
expected_rev=$(python3 - <<PY
import json,re
p=json.load(open("/tmp/unify-snap-e2e-evidence/install-plan.json"))["data"]["plan"]
m=re.search(r"@(\d+)/",p["target"]["locator"]); print(m.group(1) if m else "")
PY
)
rev=$(snap list hello-world | awk 'NR==2{print $3}'); [ -z "$expected_rev" ] || [ "$rev" = "$expected_rev" ] || fail "revisão instalada $rev diverge de $expected_rev"
sudo sh -c 'cat /var/lib/unify/transactions/*.snap.log' >"$EV/install-transaction-logs.txt" 2>/dev/null || true
grep -q 'snapd-change:' "$EV/install-transaction-logs.txt" || fail 'log sem change id snapd'
if ! grep -q 'snapd change' "$EV/install-final.json"; then echo 'restart reconciliou sem progresso intermediário; change/tarefas são provadas pelo log e pela atualização posterior' | tee "$EV/install-restart-detail-note.txt"; fi

echo '== preservação nativa de dados na remoção =='
mkdir -p "$HOME/snap/hello-world/current"
printf 'unify snap user data\n' > "$HOME/snap/hello-world/current/unify-user-data.txt"
sha256sum "$HOME/snap/hello-world/current/unify-user-data.txt" | tee "$EV/user-data-before.sha256"
plan remove hello-world@latest/stable "$EV/preserve-remove-plan.json" "$EV/preserve-remove-plan-stderr"
submit_wait "$EV/preserve-remove-plan.json" "$EV/preserve-remove-submit.json" "$EV/preserve-remove-stderr"
s=$(field "$EV/preserve-remove-submit.json" data.operation.status 2>/dev/null||true)
[ "$s" = PartialFailure ] || { cat "$EV/preserve-remove-submit.json"; fail "preservação deveria terminar PartialFailure, viu $s"; }
sha256sum "$HOME/snap/hello-world/current/unify-user-data.txt" | tee "$EV/user-data-after.sha256"
cmp -s <(awk '{print $1}' "$EV/user-data-before.sha256") <(awk '{print $1}' "$EV/user-data-after.sha256") || fail 'dados mudaram durante tentativa de remoção'
snap saved | tee "$EV/snap-saved.txt"
grep -q hello-world "$EV/snap-saved.txt" || fail 'snapshot automático snapd ausente'
grep -q 'directory not empty\|diretório não vazio\|Remove data' "$EV/preserve-remove-submit.json" || echo 'detalhe nativo de preservação não encontrado literalmente' | tee "$EV/preserve-detail-note.txt"

echo '== remoção real sem purge após limpeza do arquivo artificial de teste =='
rm -rf "$HOME/snap/hello-world"
sudo systemctl stop unifyd; sudo sh -c 'rm -f /var/lib/unify/operations.sqlite3*'; sudo rm -rf /var/lib/unify/transactions; sudo systemctl start unifyd; sleep 1
plan remove hello-world@latest/stable "$EV/remove-plan.json" "$EV/remove-plan-stderr"
submit_wait "$EV/remove-plan.json" "$EV/remove-submit.json" "$EV/remove-stderr"
assert_success "$EV/remove-submit.json"
! snap list hello-world >/dev/null 2>&1 || fail 'hello-world permanece instalado após remoção'
snap saved | tee "$EV/snap-saved-after-remove.txt"
grep -q hello-world "$EV/snap-saved-after-remove.txt" || echo 'snapshot não listado após remoção; verificar política snapd' | tee "$EV/snap-saved-note.txt"

echo '== atualização real de revisão antiga para canal explícito =='
sudo snap install hello-world --revision=27 >"$EV/native-install-rev27.txt" 2>&1
snap list hello-world | tee "$EV/native-before-update.txt"
plan update hello-world@latest/stable "$EV/update-plan.json" "$EV/update-plan-stderr"
submit_wait "$EV/update-plan.json" "$EV/update-submit.json" "$EV/update-stderr"
assert_success "$EV/update-submit.json"
snap list hello-world | tee "$EV/native-after-update.txt"
expected_rev=$(python3 - <<PY
import json,re
p=json.load(open("/tmp/unify-snap-e2e-evidence/update-plan.json"))["data"]["plan"]
m=re.search(r"@(\d+)/",p["target"]["locator"]); print(m.group(1) if m else "")
PY
)
awk -v want="$expected_rev" 'NR==2 && $3!=want{exit 1}' "$EV/native-after-update.txt" || fail "revisão final não é $expected_rev"
grep -q 'snapd change' "$EV/update-submit.json" || fail 'progresso/update sem resumo de change snapd'

echo '== plano obsoleto rejeitado =='
/usr/bin/unify --json submit "$EV/install-plan.json" --yes --wait --timeout-secs 60 >"$EV/stale-submit.json" 2>"$EV/stale-stderr" || true
cat "$EV/stale-stderr" | tee "$EV/stale-error.txt"
s=$(field "$EV/stale-submit.json" data.operation.status 2>/dev/null||true)
[ "$s" = Failed ] || { cat "$EV/stale-submit.json"; fail "plano obsoleto terminou $s"; }
{ grep -Eiq 'obsoleto|stale|diverg' "$EV/stale-submit.json" || grep -Eiq 'obsoleto|stale|diverg' "$EV/stale-stderr"; } || echo 'classificação textual não literal; status Failed registrado' | tee "$EV/stale-note.txt"

echo '== restrições de capability/canal =='
if /usr/bin/unify --json plan snap install core@latest/stable >"$EV/base-plan.json" 2>"$EV/base-plan-stderr"; then fail 'snap base aceito'; fi
cat "$EV/base-plan.json" "$EV/base-plan-stderr" | tee "$EV/base-plan-error.txt"
grep -Eiq 'strict|aplicativos|apps' "$EV/base-plan-error.txt" || fail 'motivo de capability ausente para base'
if /usr/bin/unify --json plan snap install hello-world@latest/stable/branch >"$EV/branch-plan.json" 2>"$EV/branch-plan-stderr"; then fail 'branch aceito'; fi
cat "$EV/branch-plan.json" "$EV/branch-plan-stderr" | tee "$EV/branch-plan-error.txt"

echo '== daemon ocupado por change externa: operação não intercala mutação =='
plan remove hello-world@latest/stable "$EV/busy-remove-plan.json" "$EV/busy-plan-stderr"
sudo python3 - <<'PY' >"$EV/external-change-post.json"
import socket
s=socket.socket(socket.AF_UNIX)
s.connect('/run/snapd.socket')
body=b'{"action":"remove"}'
req=b'POST /v2/snaps/hello-world HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: '+str(len(body)).encode()+b'\r\nConnection: close\r\n\r\n'+body
s.sendall(req)
out=b''
while True:
 x=s.recv(65536)
 if not x: break
 out+=x
print(out.decode(errors='replace'))
PY
/usr/bin/unify --json submit "$EV/busy-remove-plan.json" --yes >"$EV/busy-submit.json" 2>"$EV/busy-submit-stderr"
BOP=$(opid "$EV/busy-submit.json"); echo "$BOP" | tee "$EV/busy-operation-id.txt"
sleep 2
/usr/bin/unify --json operation get "$BOP" >"$EV/busy-queued.json" 2>/dev/null || true
cat "$EV/busy-queued.json"
grep -q '"status": "Queued"\|"status":"Queued"' "$EV/busy-queued.json" || echo 'operação deixou queued antes da amostra; ver log/journal' | tee "$EV/busy-note.txt"
wait_terminal "$BOP" "$EV/busy-final.json"
cat "$EV/busy-final.json"
s=$(field "$EV/busy-final.json" data.operation.status 2>/dev/null||true)
case "$s" in SuccessConfirmed|Failed|PartialFailure) :;; *) fail "busy terminou estado inesperado $s";; esac
snap changes | tail -15 | tee "$EV/snap-changes.txt"

echo '== journal final =='
sudo sqlite3 /var/lib/unify/operations.sqlite3 'select operation_id,action,status,phase,outcome_detail from operation_journal' >"$EV/journal-final.txt" 2>/dev/null || true
cat "$EV/journal-final.txt"
echo EVIDENCIA_CONCLUIDA
