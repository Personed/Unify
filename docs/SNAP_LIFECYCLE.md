# Ciclo de vida Snap — UNI-036

Este documento delimita o lifecycle Snap. Somente linhas `lifecycle_validated` em `project/support_matrix.json` contam como plataforma validada.

## Escopo e identidade

- Provider/escopo executável: `snap/system` em Ubuntu tradicional com `/run/snapd.socket` disponível.
- A CLI exige alvo e canal explícitos: `unify plan snap install|update|remove nome@trilha/risco`. `risco` sem trilha é canonicalizado como `latest/risco`; branches não são suportados.
- Somente Snaps do tipo `app` com `confinement=strict` são executáveis. Snaps `base`, `snapd`, `kernel`, `gadget`, apps `classic`, `devmode` ou `jailmode` permanecem desabilitados com motivo.
- O `native_id` é o nome Snap usado pelo inventário. O locator do plano registra `nome@revisão/canal`; `target.revision` carrega o fingerprint SHA-256 do estado snapd/loja, não é a revisão do Snap.

## Planejamento somente leitura

O planejamento não executa mutação nem usa o CLI `snap` como root. A CLI lê o socket snapd:

1. `GET /v2/system-info` identifica a arquitetura.
2. `GET /v2/snaps/{nome}` identifica o estado instalado, incluindo revisão, versão, tipo, confinement e tracking channel.
3. Para instalação/refresh, `GET /v2/find?name=...` consulta a loja por meio do daemon e escolhe exatamente o canal explícito. Revisão, versão, publisher, confinement, tamanho e estado instalado entram no fingerprint.
4. Para remoção, o canal instalado precisa corresponder ao canal explícito; nenhuma loja precisa ser consultada.

O plano expira em 600 segundos. Antes do despacho o serviço repete as consultas e compara o fingerprint completo. Qualquer mudança de canal/revisão/estado rejeita o plano como obsoleto. Isso não elimina corridas iniciadas depois da revalidação.

## Execução assíncrona nativa

A execução usa HTTP no socket snapd, sem shell e sem executar o Snap instalado:

- instalação: `POST /v2/snaps/{nome}` com `{"action":"install","channel":"trilha/risco"}`;
- atualização: mesmo endpoint com `action=refresh` e canal explícito;
- remoção: mesmo endpoint com `action=remove`, sem `purge`.

O snapd responde uma change assíncrona. O executor grava o `change id` em log por operação, acompanha `GET /v2/changes/{id}` até `ready=true` e publica o resumo das tarefas em `outcome_detail` enquanto a operação permanece `ProviderStarted/ProviderTransaction`. Não há timeout nem cancelamento automático de uma mutação já aceita pelo daemon.

Outra change em progresso é uma restrição do daemon: a operação do Unify permanece `queued`; o executor não aborta nem substitui changes externas. Se o Unify for reiniciado, o journal recupera a operação como desconhecida, o executor lê o `change id` no log e espera uma change ainda ativa antes de reconciliar pelo estado final.

## Resultado, dados e falhas

`Done` no snapd não basta: o estado final é consultado novamente. Instalação/refresh exigem a revisão e o canal planejados; remoção exige ausência do Snap. Somente esse estado vira `SuccessConfirmed`. Ausência confirmada de efeito vira `Failed`; estado parcial/divergente vira `PartialFailure`; consulta impossível permanece `Unknown`/inconclusiva.

A remoção não passa `purge`. Snapshots e dados administrados pelo snapd seguem a política nativa; o Unify não remove dados pessoais nem tenta recriar esse mecanismo. O lifecycle não promete restauração automática dos dados em uma instalação posterior.

O classificador de falha distingue autorização, alvo/canal ausente, rede/download, ENOSPC, serviço indisponível e erro genérico do provider. Esse rótulo explica a falha; não é rollback nem reparo.

## Limites explícitos

- Sem rollback público/automático, atomicidade com outros providers ou reparo Snap nesta revisão.
- Sem instalação de arquivo `.snap` local/sideload, assertions locais, modo classic/devmode/jailmode, branches, cohorts, instâncias paralelas nem operações multi-snap.
- Sem escopo user Snap: snapd administra snaps no sistema.
- A loja/canal é a configurada no snapd do host; o Unify não executa login nem altera fontes.
- A validação concreta permanece limitada à linha da matriz; outras distribuições/versões não são anunciadas.
- A autorização usa as ações Polkit system existentes; uma política `yes` em VM descartável não é evidência de agente gráfico interativo.
