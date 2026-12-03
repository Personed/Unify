# Fluxo de desenvolvimento do Unify

## Objetivo e fontes de verdade

Este fluxo transforma requisitos em entregas verificáveis até a candidata de integração Link-OS e a v1.0 multidistribuição. Ele organiza o trabalho; não declara o produto concluído. A baseline está em [BASELINE.md](BASELINE.md), os requisitos no [PRD](../PRD.md) e os contratos no [SDD](../SDD.md).

| Fonte | Responsabilidade |
| --- | --- |
| [GitHub Issues](https://github.com/Personed/Unify/issues) | Trabalho operacional: responsável, discussão, bloqueios, revisão e estado aberto/fechado. |
| [project/tasks.json](../project/tasks.json) | Catálogo versionado de tarefas UNI-001 a UNI-047, dependências, prioridade, requisitos, critérios de aceite e evidências exigidas. `initialStatus` serve à criação inicial; não é uma cópia permanente do estado das issues. |
| [project/issues.json](../project/issues.json) | Correspondência entre ID estável e número/URL da issue neste repositório. Não armazena estado operacional. |
| [project/config.json](../project/config.json) | Marcos M0–M8, gates UG-01–UG-12 e composição dos perfis `linkos` e `v1`. |
| [project/evidence.json](../project/evidence.json) | Candidatas, evidências das tarefas em `taskEvidence` e evidências dos gates em `gateEvidence`, separadas por perfil. |
| [BACKLOG.md](BACKLOG.md) | Visualização gerada do catálogo. Alterar o catálogo e renderizar novamente, em vez de editar essa projeção manualmente. |
| Documentos de produto e engenharia | Requisitos, decisões, arquitetura, procedimentos e limites da evidência. Não manter outra lista concorrente de estados das tarefas. |

O ID UNI-XXX continua estável mesmo quando título, responsável ou número da issue mudam. O número do GitHub não é o ID do requisito. Uma issue sem vínculo inequívoco não deve ser adotada automaticamente por semelhança de título.

## Marcos e perfis de aceitação

| Marco | Foco |
| --- | --- |
| M0 | Fundamentos, baseline, decisões e ambiente de execução. |
| M1 | Inventário e contratos confiáveis. |
| M2 | Planejamento, autorização, journal e recuperação. |
| M3 | Operações reais de Pacman e Flatpak. |
| M4 | Fontes, importações e AppImages gerenciadas. |
| M5 | CLI, interface, acessibilidade e desempenho. |
| M6 | Compatibilidade multidistribuição. |
| M7 | Empacotamento e releases. |
| M8 | Qualificação e integração. |

O perfil `linkos` acompanha UG-01 a UG-08: contratos, execução recuperável, Pacman, Flatpak, fontes/aplicações externas, CLI/GUI, pacote Arch e composição Link-OS. O perfil `v1` tem gates próprios para catálogo completo, compatibilidade, formatos de distribuição e aceite final, além dos gates comuns definidos no config. A aprovação de um perfil não aprova automaticamente o outro.

“100% pronto” significa que todos os critérios obrigatórios do perfil foram satisfeitos e revisados para a candidata identificada. Quantidade de issues fechadas é uma medida de execução do trabalho, não uma medida suficiente de prontidão. Consulte [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) e [LINK_OS_INTEGRATION.md](LINK_OS_INTEGRATION.md).

## Escolher e executar a próxima fatia

1. Leia `AGENTS.md`, o estado do Git, as mudanças locais, os PRs e as issues atuais. Preserve trabalho existente e identifique alterações concorrentes antes de editar.
2. Consulte catálogo, dependências e evidências. Uma issue fechada sem a evidência exigida não comprova que a dependência está pronta para o próximo contrato.
3. Escolha uma fatia primária desbloqueada, com objetivo e aceite concretos. Registre a decisão na issue quando essa ação estiver autorizada. Mudanças auxiliares devem ser necessárias à entrega; evite transformar uma fatia em uma reescrita geral.
4. Trabalhe em branch curta. Implemente o comportamento, os testes proporcionais e a documentação pertinente. Reutilize módulos e contratos existentes.
5. Abra ou atualize o PR conforme a autorização vigente, explique problema, mudança, comportamento resultante e validação. Faça revisão e execute os checks obrigatórios.
6. Depois do merge autorizado, construa/teste o artefato candidato quando a tarefa o exigir. Evidência de um commit de PR não se transfere automaticamente a um artefato diferente.
7. Registre resultado, limites e revisão. Feche a issue somente quando seu aceite estiver cumprido. Uma tarefa documental pode terminar sem produzir um binário; uma tarefa de ciclo de vida exige as operações reais previstas.
8. Reavalie dependências e escolha a próxima fatia pelo estado atual. Atualize evidências afetadas se uma mudança invalidar uma conclusão anterior.

A recomendação inicial depois deste fluxo é **UNI-007**, executor limitado para consultas de leitura, desde que suas dependências estejam verificadas. Ela corrige duração e saída ilimitadas nos providers atuais. Não é uma escolha fixa para todas as sessões: depois de entregue, o próximo trabalho vem do backlog atualizado. Descoberta manual permanece planejada em UNI-009.

Na UNI-007, mantenha a propriedade de ordenação do scan. A otimização de lock SQLite pertence à UNI-008 e exige prova contra publicação de resultados obsoletos. Timeout de leitura não autoriza matar uma transação nativa mutável; cancelamento de escrita é específico da fase e do provider.

## Ferramentas de acompanhamento

Os comandos abaixo são ferramentas de desenvolvimento em Python 3 com biblioteca padrão. O aplicativo continua em Rust; elas não acrescentam runtime Python à experiência do usuário final.

```sh
python3 scripts/project.py check
python3 scripts/project.py render
python3 scripts/project.py sync --dry-run
```

`check` valida o modelo e suas referências, incluindo dependências, gates e vínculos de issues. `render` atualiza a projeção do backlog. `sync` sem `--apply` apenas apresenta o plano, assim como `sync --dry-run`; não cria nem modifica recursos remotos.

Para aplicar a sincronização autorizada, com credencial disponível no ambiente:

```sh
python3 scripts/project.py sync --apply
```

O caminho de aplicação usa `GH_TOKEN` e deve rodar no contexto confiável de `main`. Não imprimir o token, salvá-lo no repositório nem passá-lo em texto de issue. A sincronização deve ser idempotente: reutilizar IDs/vínculos conhecidos e conservar estado, discussão e texto humano de issues existentes. Se houver duplicidade ou vínculo com outro repositório, resolver a inconsistência antes de escrever. A sincronização não fecha issues e não inventa ou corrige evidências para produzir aprovação.

Relatórios podem consultar o GitHub ou consumir um snapshot externo de issues:

```sh
python3 scripts/project.py status --github
python3 scripts/project.py status --issues-file /caminho/issues.json
python3 scripts/project.py next --issues-file /caminho/issues.json
```

Um snapshot fica fora do controle de estado permanente de `project/issues.json`; registre sua origem e momento de coleta ao usá-lo para decidir. Resultados antigos devem ser confirmados antes de assumir uma tarefa. Sem acesso remoto, avance no trabalho local permitido e explicite que a situação das issues não foi atualizada.

## CI, sincronização e revisão

PRs validam código e planejamento sem permissão para escrever issues. A matriz Rust existente continua fornecendo somente a cobertura dos comandos que executa. Testes de serviço ou transações precisam do ambiente apropriado; um check documental verde não amplia essa cobertura.

A sincronização remota pertence ao workflow confiável disparado por push em `main` ou acionamento explícito sobre `main`, com escrita de issues limitada ao job necessário. Dados de PRs não confiáveis não devem executar esse caminho com credenciais de escrita. Antes de aplicar, conferir bindings e se a branch esperada continua na revisão examinada.

Milestones, issues e relatórios em Actions são suficientes para acompanhar este fluxo. Esta entrega não depende de um novo GitHub Pages. Qualquer painel futuro deve consumir as mesmas fontes e informar a atualidade dos dados, sem criar uma segunda autoridade de status.

## Evidências e aprovação dos gates

Cada evidência de tarefa deve apontar para o requisito/aceite, commit, comando ou procedimento, ambiente, resultado e logs; anexar artefatos e hashes quando pertinentes. Distinguir **passou**, **falhou**, **bloqueado** e **não executado**. A revisão identifica quem avaliou a prova e o que ela permite concluir.

No JSON, `status` aceita `pending`, `passed` ou `failed`. Use `pending` para
validação ainda não executada ou bloqueada e explique o motivo em `summary`;
o bloqueio operacional também aparece na issue. Uma evidência `passed` exige
`commit`, `environment`, `commands`, `summary`, `links`, `validatedAt`,
`reviewer` e `reviewedAt`. Datas incluem fuso. Use URLs públicas sanitizadas
para provas e não inclua segredos ou dados pessoais.

`candidates.linkos` e `candidates.v1` permanecem `null` até haver uma candidata
real. Cada candidata identifica `commit`, `artifactSha256` e `artifactUrl`.
O digest pode identificar o manifesto que enumera os hashes dos artefatos do
perfil. A candidata Link-OS também identifica `linkOsCommit` e `isoSha256`.
Registros aprovados em `gateEvidence.<perfil>.<gate>` repetem commit/hash da
candidata; UG-08 também repete os dois identificadores downstream. O verificador
rejeita divergências. Revalidar o gate ao trocar a candidata, sem transportar
automaticamente uma aprovação antiga.

Gates exigem evidência própria da candidata e do perfil em `gateEvidence`. Código entregue ou issue fechada não basta. Identifique commit e digest do artefato; para composição Link-OS, acrescente revisão da distro, versão do pacote e hash da ISO. Capabilities sem execução real continuam indisponíveis. A candidata não muda silenciosamente depois de aprovada: alterações relevantes exigem nova avaliação e atualização das provas afetadas.

UNI-001 e UNI-002 podem receber evidências de documentos, scripts, sincronização e revisão. Essas entregas completam o fluxo de trabalho; não aprovam gates de operações, serviço, GUI, pacote ou integração. Evidência histórica de inventário também não comprova escrita de aplicativos.

## Continuidade, permissões e bloqueios

Use [CODEX_PROMPT.md](CODEX_PROMPT.md) para iniciar novas sessões. A autorização desta entrega cobre a documentação e as issues solicitadas. Sessões futuras respeitam as autorizações vigentes para push, merge, publicação, infraestrutura e testes; não repetem pedidos já resolvidos nem ampliam silenciosamente o escopo concedido.

Licença é decisão do mantenedor em UNI-003. A pendência bloqueia distribuição dos artefatos dependentes dessa decisão, mas não impede implementação e testes independentes. Não escolher uma licença por analogia com referências externas.

Testes usam ambientes descartáveis e serviços reais quando necessários. O PC principal permanece fora do escopo. Um 403 de proxy, ausência de ferramentas ou limite de montagem deve gerar diagnóstico e bloqueio específico; respeite a política de rede e continue trabalho independente permitido.

Ao encerrar uma sessão, relate a tarefa, mudanças, commit/PR quando existentes, verificações realmente executadas, evidências atualizadas, gates afetados e bloqueios restantes. Deixe o próximo passo concreto. Não declare uma release pronta antes de sua candidata e seus critérios de aceitação terem sido revisados.
