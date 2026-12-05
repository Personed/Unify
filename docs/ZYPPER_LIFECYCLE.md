# Ciclo de vida Zypper/RPM — UNI-035

Este documento delimita o lifecycle Zypper/RPM. Somente linhas `lifecycle_validated` em `project/support_matrix.json` contam como plataforma validada.

## Escopo e identidade

- Provider/escopo executável: `zypper/system` em openSUSE/SLES tradicional declarado na matriz.
- A CLI aceita `nome` ou `nome:arquitetura`; a execução nativa usa o seletor RPM `nome.arquitetura` quando uma arquitetura foi explicitada.
- O alvo persistido usa edição/arquitetura nativas `nome-edição.arquitetura`, incluindo época quando o RPM a reporta. O `native_id` continua sendo o nome RPM usado no inventário.
- openSUSE MicroOS, sistemas transactional-update/imutáveis e modelo desconhecido não habilitam escrita Zypper tradicional na base.

## Planejamento

`unify plan zypper install|update|remove PACOTE[:ARQUITETURA]` executa somente leitura:

1. `rpm --query` identifica o estado instalado.
2. `zypper install|update|remove --dry-run --xmlout --no-refresh` resolve a transação nativa sem executá-la.
3. Como o zypper exige privilégio para simular diretamente em `/`, a CLI sem elevação usa `--root /./`: é o mesmo sistema vivo, mas não a string canônica `/`, permitindo a resolução somente leitura do alvo. Essa forma não executa transação, não usa refresh e falha se a cache/confiança nativa estiver indisponível.
4. As seções XML `to-install`, `to-upgrade`, `to-remove`, `to-downgrade` e `to-reinstall` viram passos explícitos; o SHA-256 da solução é gravado em `target.revision`.
5. Passos auxiliares viram `zypper_dependency_change` ou `zypper_conflict_or_dependency_remove`; o alvo usa `zypper_target_install/update/remove` com edição, arquitetura e repositório.

O plano expira em 600 segundos. Antes do despacho o serviço root repete estado e simulação no sistema real; qualquer divergência rejeita a operação como plano obsoleto. Isso não elimina corridas iniciadas depois da revalidação. A simulação é consulta de leitura limitada a 90 segundos, com saída limitada e árvore encerrada em timeout; transações mutáveis não usam esse cancelamento automático.

## Execução nativa

A execução usa `/usr/bin/zypper` com argumentos estruturados, stdin fechado e log por operação. Não há shell interpretando nomes.

- `install`: `zypper --no-color --non-interactive --no-cd --xmlout --no-refresh install PACOTE[.ARQUITETURA]`
- `update`: mesmo formato com `update`
- `remove`: mesmo formato com `remove`

Scripts `%pre/%post/trigger` e arquivos `%config` seguem a política do pacote RPM e do Zypper/RPM. O Unify não executa purge e não remove dados pessoais fora da posse dos pacotes.

## Locks e concorrência

O lock relevante é `/run/zypp.pid`. A semântica nativa libzypp não é um lock fcntl persistente: o arquivo contém o PID do processo que detém a gestão do sistema; PID inexistente/zumbi é tratado como obsoleto pelo próprio libzypp. O executor reproduz somente essa leitura de PID vivo, deixa a operação enfileirada enquanto o lock estiver válido e nunca remove nem trunca locks nativos. O lock é verificado antes da revalidação da simulação para não transformar contenção em plano inválido.

## Resultado e falhas

Sucesso do processo não basta: o estado final é consultado novamente com `rpm --query` e comparado ao alvo/versão/ação planejados. Somente o estado desejado vira `SuccessConfirmed`.

Os códigos documentados do zypper não são tratados como um bloco uniforme. `0` é sucesso; `102`/`103` são códigos informativos de sucesso que ainda passam pela verificação de estado. `104` (capability não encontrada), `106` (repositório ignorado) e `107` (script RPM falhou) nunca são sucesso direto: passam pela classificação de falha e pela verificação de ausência/parcialidade. Em particular, `107` pode deixar pacotes registrados mesmo com script quebrado; por isso não é interpretado como sucesso completo.

Saída antes da fase de mutação pode virar `Failed` quando a nova consulta confirma ausência de efeito. Estado parcial ou divergente vira `PartialFailure`; consulta impossível permanece `Unknown`/inconclusiva. O classificador distingue lock externo, falha de rede/download, ENOSPC, conflito/dependência e erro de script/configuração. Esse rótulo explica a falha; não é rollback nem reparo.

## Limites explícitos

- Sem rollback público/automático, snapshots de sistema ou atomicidade com outros providers.
- Sem reparo Zypper mutável nesta revisão.
- Sem instalação de arquivo `.rpm` solto por caminho nesta CLI; a seleção é de pacote em repositório Zypper configurado.
- Sem suporte a openSUSE MicroOS/transactional-update neste caminho.
- Conflitos duros recusados pelo resolvedor Zypper falham no planejamento; o Unify não escolhe solução interativa nem força remoção fora da solução nativa confirmável.
- A validação concreta permanece limitada à linha da matriz; outras versões, SLES e derivados não são anunciados.
- A autorização usa as ações Polkit system existentes; uma política `yes` em VM descartável não é evidência de agente gráfico interativo.
