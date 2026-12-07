# Checklist de release e integração

## Uso e estado inicial

Este checklist separa **prontidão para integração Link-OS** de **conclusão do Unify v1 completo**. A revisão de referência `661f3eb252d4fff7c2e3d732d9470da0ca3768c3` fornece inventário somente leitura. O sucesso da [CI dessa revisão](https://github.com/Personed/Unify/actions/runs/47041897502) cobre o backend e os smokes descritos em [COMPATIBILITY.md](COMPATIBILITY.md); não aprova operações de escrita, GUI ou uma release completa.

Nenhum item foi marcado como concluído apenas por estar descrito no plano. Para preencher este checklist, vincule a candidata, a tarefa e a evidência revisada em [project/evidence.json](../project/evidence.json). [project/config.json](../project/config.json) define os perfis/gates acompanhados e [project/tasks.json](../project/tasks.json) contém os critérios das tarefas. Consulte [DEVELOPMENT_FLOW.md](DEVELOPMENT_FLOW.md) para o fluxo de execução.

Uma release exige os critérios comuns e todos os critérios do perfil que anuncia. Pendência de infraestrutura deve permanecer como pendência. O checklist não altera as autorizações vigentes para push, publicação, promoção ou uso de hardware.

O layout de instalação usado como base para as receitas de pacote está documentado no [guia de empacotamento](PACKAGING.md).

## Critérios comuns

### Escopo, licença e rastreabilidade

- [ ] Identificar perfil, versão candidata, commit, versão dos contratos e matriz de suporte anunciada.
- [ ] Mantenedor registrar a decisão de licença; adicionar os textos e metadados coerentes com essa decisão ([UNI-003](https://github.com/Personed/Unify/issues?q=UNI-003)).
- [ ] Revisar a matriz por distribuição, versão, arquitetura, provider, operação e escopo; não extrapolar resultados de fixtures para suporte nativo ([UNI-005](https://github.com/Personed/Unify/issues?q=UNI-005)).
- [ ] Vincular requisitos obrigatórios às issues, implementações e evidências, com bloqueadores explícitos e dependências resolvidas.
- [ ] Registrar hashes, dependências e parâmetros dos artefatos candidatos, sem afirmar reprodutibilidade byte a byte antes de demonstrá-la.

### Backend e segurança

- [ ] Validar integridade, snapshots, concorrência e migrações do inventário, inclusive versão anterior e processo interrompido ([UNI-006](https://github.com/Personed/Unify/issues?q=UNI-006), [UNI-008](https://github.com/Personed/Unify/issues?q=UNI-008)).
- [ ] Confirmar que cada ação anunciada usa o gerenciador real e revalida a instalação correta antes de alterá-la.
- [ ] Distinguir sistemas mutáveis e imutáveis; recusar operações incompatíveis sem anunciar suporte ainda não validado ([UNI-012](https://github.com/Personed/Unify/issues?q=UNI-012)).
- [ ] Exercitar D-Bus, Polkit e systemd reais: autorização concedida, negada e cancelada, agente ausente, entrada inválida e sessão/usuário incorretos.
- [ ] Validar locks, pedidos concorrentes, falhas parciais, cancelamento suportado, reinício do serviço e reinicialização do sistema ([UNI-018](https://github.com/Personed/Unify/issues?q=UNI-018)).
- [ ] Demonstrar preservação de dados pessoais e aplicativos nas operações e no ciclo de vida do próprio Unify.
- [ ] Revisar o registro de fontes, assinaturas, integridade, política de seleção e entradas hostis; não tratar identidade AppStream como autorização.
- [ ] Concluir revisão de segurança da candidata, com bloqueadores resolvidos e limitações documentadas ([UNI-044](https://github.com/Personed/Unify/issues?q=UNI-044)).

### CLI, GUI e qualidade

- [ ] CLI e GUI consomem os mesmos contratos validados e apresentam erros, origem, escopo, progresso real e resultados parciais.
- [ ] Nenhuma ação anunciada depende de mocks ou executores fictícios no produto entregue ([UNI-030](https://github.com/Personed/Unify/issues?q=UNI-030)).
- [ ] Fluxos essenciais passam com teclado e foco corretos, escala e acessibilidade conforme metas aprovadas ([UNI-031](https://github.com/Personed/Unify/issues?q=UNI-031)).
- [ ] Desempenho medido em ambiente declarado, com repetição e metas aprovadas; linguagem Rust por si só não é evidência ([UNI-032](https://github.com/Personed/Unify/issues?q=UNI-032)).
- [ ] Formatação, Clippy, testes e jobs obrigatórios passam no commit candidato; falhas conhecidas ou jobs não executados permanecem visíveis.
- [ ] Documentação e ajuda descrevem o comportamento entregue, instalação, atualização, origem dos dados, falhas e recuperação ([UNI-047](https://github.com/Personed/Unify/issues?q=UNI-047)).

## Perfil: integração Link-OS

Todos os critérios comuns e os itens abaixo precisam de evidência. O escopo detalhado está em [LINK_OS_INTEGRATION.md](LINK_OS_INTEGRATION.md).

- [ ] Validar Arch Linux x86_64 com provider Pacman e atualização completa da base, evitando atualizações parciais ([UNI-020](https://github.com/Personed/Unify/issues?q=UNI-020)).
- [ ] Validar instalação, atualização e remoção Flatpak nos escopos de usuário e sistema, com distinção de origem e autorização ([UNI-021](https://github.com/Personed/Unify/issues?q=UNI-021)).
- [ ] Validar importação/instalação explícita e ciclo de vida de AppImages gerenciadas, preservando arquivos apenas descobertos ([UNI-026](https://github.com/Personed/Unify/issues?q=UNI-026), [UNI-027](https://github.com/Personed/Unify/issues?q=UNI-027)).
- [ ] Definir e testar as fontes e preferências habilitadas por padrão no Link-OS; manter escolhas do usuário e capacidades visíveis.
- [ ] Construir e instalar o pacote Arch da candidata por fonte fixada; testar versão nova, atualização de versão anterior, remoção e preservação de dados ([UNI-038](https://github.com/Personed/Unify/issues?q=UNI-038)).
- [ ] Validar GUI Wayland no Hyprland, lançador Caelestia, agente Polkit e serviço real no live e no sistema instalado.
- [ ] Testar operações, falhas, locks, migrações e reinicialização em VM descartável da composição ([UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043)).
- [ ] Associar os relatórios ao SHA do Unify, SHA do Link-OS, versão do pacote e hash da ISO; nenhuma aprovação baseada somente em um perfil archiso gerado.
- [ ] Definir o pacman como responsável pela atualização da cópia distribuída do Unify e verificar ausência de executores concorrentes.
- [ ] Revisar as evidências de [LOS-036](https://github.com/Personed/Link-OS/issues/36), [LOS-037](https://github.com/Personed/Link-OS/issues/37) e [LOS-038](https://github.com/Personed/Link-OS/issues/38), sem fechá-las automaticamente pela conclusão de tarefas upstream.
- [ ] Mantenedor registrar a aceitação da candidata para o perfil Link-OS em [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043); a adoção como central padrão é decidida downstream em [LOS-038](https://github.com/Personed/Link-OS/issues/38).

Essa aceitação não declara a v1 multidistribuição concluída e não depende de UNI-045/UNI-046. As tarefas de integração permanecem opcionais para a primeira ISO do Link-OS conforme a política existente. Testes nesta etapa usam VMs; o PC principal do mantenedor continua fora do escopo.

## Perfil: Unify v1 completo

Este perfil exige os critérios comuns e a conclusão do escopo v1 aprovado em [MASTER_PLAN.md](MASTER_PLAN.md), não apenas a composição Arch.

- [ ] Qualificar todos os providers e operações anunciados em cada distribuição, versão e arquitetura da matriz, usando os gerenciadores e serviços reais ([UNI-045](https://github.com/Personed/Unify/issues?q=UNI-045)).
- [ ] Verificar o registro de fontes com pelo menos **50 aplicativos oficiais distintos**, incluindo origem, identidade, integridade e procedimentos de atualização; contar variantes da mesma aplicação uma única vez ([UNI-024](https://github.com/Personed/Unify/issues?q=UNI-024)).
- [ ] Validar importações, manutenção, reparo e rollback apenas nos caminhos incluídos no escopo v1; ações sem suporte permanecem explicitamente indisponíveis.
- [ ] Testar os artefatos Arch/PKGBUILD, DEB, RPM e portátil em ambientes descartáveis adequados: primeira instalação, execução, versão anterior suportada, migração e remoção ([UNI-038](https://github.com/Personed/Unify/issues?q=UNI-038), [UNI-039](https://github.com/Personed/Unify/issues?q=UNI-039), [UNI-040](https://github.com/Personed/Unify/issues?q=UNI-040), [UNI-041](https://github.com/Personed/Unify/issues?q=UNI-041)).
- [ ] Declarar como o artefato portátil oferece ou limita operações que dependem do serviço privilegiado, e testar esse comportamento; o formato portátil não dispensa autorização.
- [ ] Executar os fluxos completos da CLI e GUI e a manutenção em segundo plano com serviços reais na matriz aprovada.
- [ ] Confirmar que suporte de escrita em APT, DNF/RPM, Zypper, Snap ou outros providers só é anunciado quando houver evidência específica; parser, detecção ou inventário não completam esse critério.
- [ ] Produzir SBOM, revisão de dependências, checksums, assinaturas previstas, notas de release e instruções de recuperação coerentes com os artefatos ([UNI-042](https://github.com/Personed/Unify/issues?q=UNI-042)).
- [ ] Não manter bloqueadores abertos para os requisitos obrigatórios; publicar limitações aceitas e critérios de suporte.
- [ ] Registrar a revisão final da candidata e a autorização de publicação pelo fluxo vigente ([UNI-046](https://github.com/Personed/Unify/issues?q=UNI-046)).

## Registro da decisão

Para cada perfil aprovado, registrar: versão, commit, data, revisor, links dos artefatos e evidências, cenários não aplicáveis com justificativa, limitações e decisão do mantenedor. Um requisito obrigatório sem execução ou sem evidência permanece pendente. Mudanças materiais após a aprovação reabrem os cenários afetados e exigem nova revisão.
