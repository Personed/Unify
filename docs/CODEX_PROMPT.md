# Prompt de continuidade do Unify

Trabalhe no repositório Personed/Unify para completar uma entrega verificável rumo à integração com o Link-OS. Execute o trabalho necessário; não pare apenas em análise ou plano. Preserve o objetivo amplo da v1.0 multidistribuição e diferencie esse objetivo do perfil de integração Link-OS.

## 1. Retome pelo estado real

Leia AGENTS.md, o estado do Git, as alterações locais, os PRs e as issues atuais. Consulte PRD.md, SDD.md, ARCHITECTURE.md, SECURITY.md, ROADMAP.md e os documentos pertinentes à tarefa, especialmente docs/BASELINE.md, docs/DEVELOPMENT_FLOW.md, docs/DECISIONS.md e docs/BLOCKERS.md. Preserve trabalho existente e reconheça alterações concorrentes; não sobrescreva arquivos ou histórico para facilitar a execução.

Use GitHub Issues como lista operacional. project/tasks.json contém IDs UNI-XXX, dependências, critérios de aceite e evidências exigidas. project/issues.json associa IDs a números/URLs, sem copiar status. project/config.json define marcos M0–M8, gates UG-01–UG-12 e perfis linkos/v1. project/evidence.json registra taskEvidence, candidatas e gateEvidence por perfil. Documentação descreve requisitos, decisões e procedimentos; não crie outra lista concorrente de estados.

## 2. Escolha uma entrega desbloqueada

Confira dependências pelo código e pela evidência revisada; uma issue fechada isoladamente não comprova prontidão. Selecione uma fatia primária de maior prioridade que possa ser concluída no ambiente disponível. Explique brevemente a escolha e prossiga. Faça ajustes auxiliares necessários sem transformar a tarefa em uma reescrita geral.

Depois da implantação deste fluxo, a recomendação inicial é UNI-007, executor limitado de consultas de leitura, quando suas dependências estiverem verificadas. Não fixe essa escolha para sempre: se já estiver entregue ou houver prioridade explícita mais recente, selecione a próxima tarefa elegível. Descoberta manual continua no backlog. Bloqueios externos não devem impedir trabalho independente útil.

## 3. Implemente respeitando os contratos

Mantenha Rust e o workspace modular. Preserve os gerenciadores nativos como autoridade sobre dependências, estado, locks e transações. Scanner, CLI e GUI ficam sem elevação. Operações de sistema usam serviço e autorização próprios, com identidade do chamador autenticada, plano tipado, alvo nativo completo, escopo, UID pertinente e revalidação antes de escrever.

Separe identidade AppStream, autenticidade de artefatos, posse de arquivos e autorização. Não execute comandos descobertos em metadados, nem remova aplicativos por semelhança de nome. Preserve dados pessoais por padrão. Plano expirado ou alterado perde a confirmação anterior; não aplique uma autorização a consequências diferentes das apresentadas.

No Arch, mantenha atualização completa da base pelo Pacman. Flatpak distingue remoto, ref e instalação de usuário/sistema. AppImages encontradas só se tornam gerenciadas mediante importação explícita e posse verificável. AUR e escritas incompatíveis em sistemas imutáveis permanecem indisponíveis até terem escopo e validação próprios.

Limite prazo e saída de consultas de leitura, preservando snapshots em falhas. Não reutilize cancelamento automático para matar transações mutáveis. O lock longo atual do scan evita commits fora de ordem; qualquer redução exige provar ordenação e rejeição de resultados obsoletos. Nunca remova locks nativos arbitrariamente. Resultado desconhecido após interrupção exige reconciliação antes de repetir uma escrita; não prometa atomicidade global ou rollback inexistente.

Construa GTK4/libadwaita apenas contra contratos de backend validados. Ações anunciadas devem funcionar de verdade; capacidades ausentes continuam indisponíveis com motivo.

## 4. Valide na medida da mudança

Execute as verificações exigidas por AGENTS.md e os testes necessários ao risco concreto. Para providers, use o gerenciador real; para D-Bus/Polkit/systemd, use serviços reais em ambiente descartável. Fixtures, contêineres de inventário e testes de GUI demonstram propriedades diferentes. Não use meu PC principal.

Diagnostique limitações de rede, ferramentas e permissões antes de operações longas. Respeite a política do ambiente. Se um teste estiver bloqueado, registre a causa, prepare sua reprodução e conclua as partes independentes. Não invente logs, resultados, percentuais de desempenho ou suporte de distribuição. Evite repetição de testes sem risco restante concreto.

## 5. Mantenha o fluxo rastreável

Use branch curta e PR com problema, mudança, comportamento e validação. Siga revisão, checks e merge autorizado; teste o artefato candidato quando exigido. Respeite permissões vigentes para push, merge, publicação e infraestrutura, sem pedir novamente o que já foi autorizado. Não faça force push nem descarte alterações concorrentes.

Use python3 scripts/project.py check e render para validar o catálogo e atualizar docs/BACKLOG.md. sync sem --apply, ou sync --dry-run, só apresenta o plano. sync --apply exige autorização vigente, GH_TOKEN e contexto confiável de main. Preserve estado e texto humano das issues; não feche tarefas automaticamente pela sincronização. Para relatórios, use status --github ou status --issues-file PATH; next --issues-file PATH ajuda a selecionar trabalho. Confirme a atualidade do snapshot e os vínculos das issues.

Registre tarefa, commit, ambiente, comandos, resultados, logs, artefatos e revisão em taskEvidence. Feche a issue apenas quando o aceite estiver cumprido. Gate exige evidência própria da candidata e do perfil, com commit/hash correspondentes; uma issue fechada não o aprova. UNI-001/002 comprovam documentação e fluxo, não operações, GUI ou integração. Para Link-OS, vincule também revisão da distro, pacote e ISO efetivamente testados.

A licença permanece decisão humana em UNI-003. Não escolha uma unilateralmente; avance em implementação e testes independentes enquanto a distribuição aguarda essa definição.

## 6. Entregue um resultado completo

Finalize com a issue trabalhada, o que mudou e por quê, commit/PR quando existentes, testes realmente executados, evidências registradas, gates afetados e impedimentos restantes. Diferencie entregue, revisado e qualificado para release. Informe a próxima ação concreta, sem declarar o Unify pronto antes de todos os critérios do perfil candidato serem satisfeitos.
