# Ciclo de vida APT — UNI-033

Este documento delimita o que o lifecycle APT faz e o que ele não promete. Ele não amplia a matriz de suporte por inferência: somente as linhas marcadas como `lifecycle_validated` em `project/support_matrix.json` contam como plataforma validada.

## Escopo e identidade

- Provider/escopo executável: `apt/system` em Ubuntu/Debian tradicionais declarados na matriz.
- A CLI e o journal endereçam o alvo como nome nativo mais arquitetura explícita `nome:arquitetura`. O campo `native_id` continua sendo somente o nome de pacote usado pelo inventário dpkg.
- Um nome sem arquitetura é resolvido no planejamento para a arquitetura do candidato nativo. Para selecionar outra arquitetura, o chamador precisa usar `nome:arquitetura`; se o candidato APT divergir, o planejamento falha em vez de escolher outro pacote.
- AppStream, nome amigável ou similaridade textual nunca selecionam uma mutação APT.

## Planejamento

`unify plan apt install|update|remove PACOTE[:ARQUITETURA]` executa somente leitura:

1. `apt-cache policy/show` identifica versão instalada, versão candidata e arquitetura.
2. `apt-get --simulate` resolve a transação com os mesmos argumentos estruturados usados depois na execução.
3. O plano grava o fingerprint SHA-256 da solução `Inst`/`Remv`, incluindo dependências, upgrades relacionados e remoções por conflito.
4. Cada passo vira um efeito explícito. Remoções de pacotes diferentes do alvo usam `apt_conflict_or_dependency_remove`; instalações/upgrades auxiliares usam `apt_dependency_change`.

O plano expira em 600 segundos. Antes do despacho o serviço repete a simulação e rejeita a operação se qualquer passo mudou, se o pacote já foi instalado/atualizado/removido ou se a versão instalada divergiu. Isso é a proteção contra plano obsoleto; não é uma garantia contra mudanças concorrentes iniciadas depois da revalidação.

## Execução nativa

A execução usa `/usr/bin/apt-get` com argumentos explícitos, stdin fechado, saída em log por operação e `DEBIAN_FRONTEND=noninteractive`. Não há shell interpretando nomes de pacotes. As opções dpkg registradas são `--force-confdef` e `--force-confold`; a intenção é preservar a configuração existente quando houver conflito de conffile.

- `install`: `apt-get install PACOTE[:ARQUITETURA]`
- `update`: `apt-get install --only-upgrade PACOTE[:ARQUITETURA]`
- `remove`: `apt-get remove PACOTE[:ARQUITETURA]`

`remove` nunca vira `purge`. Conffiles podem permanecer no estado dpkg `config-files`; isso é o comportamento documentado de preservação. Arquivos pessoais fora da base de pacotes não são alvo do plano. Não há autoremove implícito adicionado pelo Unify.

## Locks e concorrência

APT/dpkg usam locks `fcntl` em arquivos que existem permanentemente, incluindo `/var/lib/dpkg/lock-frontend`, `/var/lib/dpkg/lock`, `/var/lib/apt/lists/lock` e `/var/cache/apt/archives/lock`. O executor sonda esses locks sem removê-los e deixa a operação enfileirada quando estão retidos. Se uma corrida ainda alcançar o APT, a saída nativa é classificada como `external_lock` e a ausência/presença de efeito é verificada por nova consulta. O Unify nunca remove nem trunca esses arquivos.

A verificação pós-restart também trata lock retido como inconclusivo, evitando declarar falha enquanto uma transação apt/dpkg que sobreviveu ao serviço ainda está em andamento.

## Resultado e falhas

Sucesso do processo não basta: o estado final é consultado novamente com `dpkg-query` e comparado à arquitetura/versão/ação planejadas. Somente o estado desejado vira `SuccessConfirmed`. Saída de erro antes da fase de mutação pode virar `Failed` quando a nova consulta confirma ausência de efeito. Estado parcial, versão inesperada ou estado dpkg intermediário (`unpacked`, `half-installed`, `half-configured` etc.) vira `PartialFailure`; consulta impossível permanece `Unknown` para reconciliação.

O classificador de log distingue, no mínimo, lock externo, falha de rede/fonte, ENOSPC, conflito de dependências e erros de configuração. Esse rótulo explica a falha; não é rollback nem reparo.

## Configuração e dados

A preservação validada significa:

- remoção usa `remove`, não `purge`;
- conffile editado localmente permanece após upgrade quando o comportamento `--force-confold` é exercido;
- conffile permanece em `config-files` após remoção;
- marcadores de dados do usuário fora da base de pacotes permanecem byte a byte.

Isso não significa que todo arquivo de configuração seja semanticamente compatível com a nova versão. Mantenedores de pacotes e scripts maintainer continuam sob autoridade do dpkg/APT.

## Limites explícitos

- Sem rollback público/automático, snapshots de sistema ou atomicidade entre pacotes fora da transação APT concreta.
- Sem atomicidade entre providers e sem operações compostas APT+Flatpak/AppImage/Pacman.
- Sem reparo APT mutável nesta revisão.
- Sem instalação de `.deb` solto por caminho nesta CLI; a seleção é de pacote de repositório APT configurado.
- Multiarquitetura é limitada à seleção exata `nome:arquitetura` aceita pelo APT; arquiteturas não habilitadas ou candidatos divergentes falham no planejamento.
- A autorização usa as ações Polkit system existentes `dev.unify.operation.install/update/remove`; uma política de teste `yes` em VM descartável não é evidência de agente gráfico interativo.
