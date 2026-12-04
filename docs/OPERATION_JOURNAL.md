# Journal e fila de operações

UNI-014 define o substrato durável de operações. UNI-020 adiciona o payload `plan_json` na versão 2 do banco e usa esse substrato para executar Pacman; UNI-021 usa o mesmo substrato para Flatpak e UNI-026/027 para AppImages gerenciadas. O journal continua sem contornar locks nativos.

## Estados e recuperação

| Estado | Fase | Significado | Recuperação |
|---|---|---|---|
| `queued` | `queued` | Persistido, ainda não despachado. | Pode ser despachado ou cancelado. |
| `dispatching` | `dispatching` | Selecionado para execução, antes do provider confirmar início. | Interrupção vira `unknown` em `recover_interrupted`. |
| `provider_started` | `provider_transaction` | Provider nativo iniciou; a transação pertence ao provider. | Nunca matar nem remover lock; interrupção vira `unknown`. |
| `unknown` | `verifying` | Resultado perdido ou inconclusivo. | Reconciliar por nova consulta antes de repetir. |
| `success_reported` | `verifying` | Provider reportou sucesso, ainda sem nova consulta. | Confirmar por consulta; não é sucesso final. |
| `partial_failure` | `verifying` | Nova consulta confirmou efeito parcial. | Exige reconciliação/plano específico; bloqueia recurso enquanto ativo. |
| `success_confirmed` | `completed` | Sucesso confirmado por nova consulta. | Terminal. |
| `failed` | `completed` | Falha antes de resultado mutável desconhecido. | Terminal para esta tentativa. |
| `cancelled` | `completed` | Cancelado antes de iniciar transação nativa. | Terminal. |

## Locks e conflitos

`resource_key` representa o domínio de lock nativo informado pelo provider futuro. A fila bloqueia uma segunda operação ativa no mesmo alvo ou recurso. `begin_dispatch` apenas observa caminhos de lock externos: se um lock existir, a operação permanece `queued`; o arquivo nunca é apagado ou alterado pelo journal. A ausência do arquivo não prova que o provider esteja livre; a autoridade final continua sendo o gerenciador nativo.

## Idempotência e cancelamento

`idempotency_key` é única. Reenvio após perda de conexão retorna `AlreadyQueued` com o mesmo `operation_id`, sem criar repetição. Cancelamento antes do início é imediato. Durante `provider_transaction` ou verificação, uma capability cooperativa só registra `cancel_requested`; a transação em andamento é preservada até o provider encerrar e reconciliar.

## Provedores

| Provider/escopo esperado | Domínio de lock inicial | Recuperação exigida |
|---|---|---|
| Pacman sistema | `pacman/system` e lock de banco Pacman | Implementado para Arch tradicional em UNI-020: nova consulta Pacman antes de confirmar; atualização sempre em alcance completo `pacman -Syu`. |
| APT sistema | `apt/system` e locks dpkg/apt | Nova consulta dpkg; reconciliar estado configurado/incompleto antes de repetir. |
| DNF sistema | `dnf/system` e locks rpm/dnf | Nova consulta rpm; histórico/transação DNF quando implementado. |
| Zypper sistema | `zypper/system` e locks rpm/zypper | Nova consulta rpm/zypper. |
| Flatpak usuário/sistema | `flatpak/system` ou `flatpak/user/<uid>` | Implementado em UNI-021 para instalações padrão user/system: consultar remote/ref/instalação e commit; nenhuma atomicidade entre refs. Instalações nomeadas continuam fora da capability. |
| AppImage gerenciada user | `appimage/user/<uid>` | Implementado em UNI-026/027 para importação, atualização digest-fixada e remoção: verificar digest do artifact, `ownership.json`, owner UID, backup schema 2 e launcher da linhagem antes de confirmar ou repetir. Estado parcial de hard crash permanece divergente/parcial, não sucesso. |

A tabela é contrato mínimo de recuperação. Somente Pacman, Flatpak e AppImage gerenciada user têm lifecycle implementado nesta revisão; as demais permanecem indisponíveis.

## Payload de plano

A migração `0002_operation_plan_payload.sql` adiciona `plan_json`. Operações legacy sem payload permanecem legíveis, mas os executores as rejeitam de forma explícita porque não há efeitos completos para autorizar/revalidar. A migração preserva linhas existentes e é coberta por teste de banco v1.
