# Journal e fila de operações

UNI-014 define o substrato durável para operações futuras. Ele não executa instalação, atualização ou remoção e não contorna locks nativos.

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
| Pacman sistema | `pacman/system` e lock de banco Pacman | Nova consulta Pacman antes de confirmar; sem atualização parcial suportada. |
| APT sistema | `apt/system` e locks dpkg/apt | Nova consulta dpkg; reconciliar estado configurado/incompleto antes de repetir. |
| DNF sistema | `dnf/system` e locks rpm/dnf | Nova consulta rpm; histórico/transação DNF quando implementado. |
| Zypper sistema | `zypper/system` e locks rpm/zypper | Nova consulta rpm/zypper. |
| Flatpak usuário/sistema | domínio por instalação Flatpak | Consultar remote/ref/instalação; nenhuma atomicidade entre refs. |
| AppImage gerenciada | caminho/posse da instalação | Verificar arquivo e metadados de posse antes de repetir. |

Esta tabela é um contrato de recuperação mínimo, não uma declaração de lifecycle implementado.
