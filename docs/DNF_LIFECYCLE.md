# Ciclo de vida DNF/RPM — UNI-034

Este documento delimita o lifecycle DNF/RPM. Somente linhas `lifecycle_validated` em `project/support_matrix.json` contam como plataforma validada.

## Escopo e identidade

- Provider/escopo executável: `dnf/system` em Fedora tradicional declarado na matriz.
- A CLI aceita `nome` ou `nome:arquitetura`; a execução nativa usa o seletor RPM `nome.arquitetura` quando uma arquitetura foi explicitada.
- O alvo persistido usa NEVRA canônico `nome-época:versão-release.arquitetura`. O `native_id` continua sendo o nome RPM usado no inventário.
- Fedora Atomic, bootc, rpm-ostree e modelo desconhecido não habilitam escrita DNF na base.

## Planejamento

`unify plan dnf install|update|remove PACOTE[:ARQUITETURA]` executa somente leitura:

1. `rpm --query` identifica o estado instalado.
2. `dnf repoquery` identifica o candidato disponível e seu repositório.
3. `dnf --assumeno` resolve a transação nativa sem executá-la.
4. A tabela nativa de `Installing`, `Installing weak dependencies`, `Upgrading`, `Removing` e `Removing unused dependencies` vira passos explícitos; o SHA-256 da solução é gravado em `target.revision`.
5. Passos auxiliares viram `dnf_dependency_change` ou `dnf_conflict_or_dependency_remove`; o alvo usa `dnf_target_install/update/remove` com NEVRA e repositório.

Em remoção, dnf5 apresenta pacotes já instalados com um identificador interno opaco na coluna Repository. O Unify canonicaliza essa origem como `@System`, que representa o banco RPM local, em vez de persistir o token interno.

O plano expira em 600 segundos. Antes do despacho o serviço repete estado, candidato e simulação; qualquer divergência rejeita a operação como plano obsoleto. Isso não elimina corridas iniciadas depois da revalidação. A simulação é consulta de leitura limitada a 90 segundos, com saída limitada e árvore encerrada em timeout; transações mutáveis não usam esse cancelamento automático.

## Execução nativa

A execução usa `/usr/bin/dnf` com argumentos estruturados, stdin fechado e log por operação. Não há shell interpretando nomes.

- `install`: `dnf install --assumeyes PACOTE[.ARQUITETURA]`
- `update`: `dnf upgrade --assumeyes PACOTE[.ARQUITETURA]`
- `remove`: `dnf remove --assumeyes PACOTE[.ARQUITETURA]`

Scripts `%pre/%post/trigger` e arquivos `%config` seguem a política do pacote RPM e do DNF/RPM. O Unify não executa purge e não remove dados pessoais fora da posse dos pacotes.

## Locks e concorrência

Os locks externos relevantes são os locks fcntl `/var/lib/dnf/system-repo.lock` e `/usr/lib/sysimage/libdnf5/system-repo.lock`, conforme o layout da instalação Fedora/dnf5. O executor tenta adquirir um lock compartilhado sem bloquear para detectar contenção e deixa a operação enfileirada enquanto o lock estiver retido. Ele nunca remove nem trunca locks. `/run/dnf/rpmtransaction.lock` é criado e desfeito pelo próprio DNF durante transações e não é tratado como lock persistente.

Se uma corrida alcançar o DNF, a saída nativa é classificada como `external_lock`; a reconciliação pós-restart permanece inconclusiva enquanto o lock estiver retido.

## Resultado e falhas

Sucesso do processo não basta: o estado final é consultado novamente com `rpm --query` e comparado ao alvo/versão/ação planejados. Somente o estado desejado vira `SuccessConfirmed`. Saída antes da fase de mutação pode virar `Failed` quando a nova consulta confirma ausência de efeito. Estado parcial ou divergente vira `PartialFailure`; consulta impossível permanece `Unknown`/inconclusiva.

O classificador distingue lock externo, falha de rede/download, ENOSPC, conflito/dependência e erro de script/configuração. Esse rótulo explica a falha; não é rollback nem reparo. Em particular, RPM pode aplicar arquivos e ainda retornar erro por scriptlet não crítico; por isso o estado nativo é sempre consultado antes do resultado final.

## Limites explícitos

- Sem rollback público/automático, snapshots de sistema ou atomicidade com outros providers.
- Sem reparo DNF mutável nesta revisão.
- Sem instalação de arquivo `.rpm` solto por caminho nesta CLI; a seleção é de pacote em repositório DNF configurado.
- Sem suporte a Fedora Atomic/bootc/rpm-ostree neste caminho.
- Conflitos duros recusados pelo resolvedor DNF falham no planejamento; o Unify não adiciona `--allowerasing` nem força remoção de pacotes fora da solução nativa confirmável.
- Fedora Cloud Edition é tratado como Fedora tradicional mutável; a validação concreta permanece limitada à linha da matriz.
- A autorização usa as ações Polkit system existentes; uma política `yes` em VM descartável não é evidência de agente gráfico interativo.
