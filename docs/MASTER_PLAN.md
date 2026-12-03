# Plano mestre — Unify v1.0

## Destino do produto

Entregar um gerenciador de ciclo de vida de aplicativos Linux instalável e sustentável: backend Rust, inventário SQLite, providers modulares, CLI, interface GTK4/libadwaita, serviço D-Bus/Polkit com privilégios mínimos e pacotes verificados. Gerenciadores nativos continuam responsáveis por resolver dependências e controlar as transações que oferecem.

A v1.0 permanece multidistribuição e mantém o requisito de um registro assinado com **pelo menos 50 aplicações de fontes oficiais verificadas**, além de DEB, RPM, PKGBUILD e artefato portátil. O fluxo atual organiza esse destino em tarefas; não reduz os requisitos anteriores.

## Baseline e evidência

O baseline auditável é [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3). A CI remota [47041897502](https://github.com/Personed/Unify/actions/runs/47041897502) terminou com sucesso na matriz existente de Ubuntu, Debian, Fedora, Arch e openSUSE. A implementação oferece inventário somente leitura em relação aos aplicativos, snapshots SQLite, evidências de identidade e CLI de consulta. Instalação, atualização, importação gerenciada, remoção, reparo, rollback, serviço e GUI continuam pendentes.

Os resultados históricos são preservados em [PROGRESS.md](PROGRESS.md) e [VALIDATION.md](VALIDATION.md). [BASELINE.md](BASELINE.md) separa fatos observados, resultados remotos e capacidades futuras. A revisão documental do fluxo não executa por si só novos testes do produto.

## Fontes de verdade e ordem de execução

- [PRD.md](../PRD.md) define os requisitos `UR-001` a `UR-024` e os perfis de entrega.
- [SDD.md](../SDD.md) e [ARCHITECTURE.md](../ARCHITECTURE.md) definem contratos, limites e design.
- [ROADMAP.md](../ROADMAP.md) define M0–M8, os gates UG-01–UG-12 e a dependência entre entregas.
- As issues com IDs `UNI-001` a `UNI-047` são a lista operacional; seu registro no projeto relaciona dependências e aceite.
- Evidências identificam commit, ambiente, comando, resultado e artefato quando aplicável. Status de tarefa não substitui o gate de release.

O [plano de implementação anterior](superpowers/plans/2026-12-03-unify-v1.md) permanece como histórico. Seu escopo é reconciliado com PRD e issues, evitando duas filas independentes.

A sequência principal é validar inventário e contratos; implementar planos, journal, fila e autorização; executar operações nativas em ambientes reais; adicionar fontes e importações gerenciadas; completar CLI e GUI; empacotar e qualificar cada perfil. Escritas de sistema dependem de serviço e autorização testados. Registro e demais providers podem avançar em paralelo conforme suas dependências.

## Candidato Link-OS e v1.0

O candidato Link-OS qualifica x86_64, Pacman, Flatpak usuário/sistema, AppImages gerenciadas, CLI/GUI, serviço, registro necessário aos fluxos oferecidos e pacote Arch. Ele exige UG-01–UG-08, incluindo testes no live e no sistema instalado. A distro mantém empacotamento, configuração, escolha da revisão e atualização do pacote; funcionalidades gerais permanecem no Unify.

Esse candidato é um marco distinto. A qualificação multidistribuição, as 50 aplicações oficiais e os demais formatos continuam necessários para declarar a v1.0 concluída, que exige UG-01–UG-07 e UG-09–UG-12. A v1.0 upstream não depende da disponibilidade de uma ISO downstream; a revisão de segurança continua obrigatória. A adoção do Unify como central padrão não altera implicitamente os critérios da primeira ISO Link-OS.

## Definição de concluído

A v1.0 somente pode ser promovida com evidência reproduzível de que:

1. Inventário, migrações, providers, importações e atualizações declaradas funcionam em sistemas descartáveis reais e preservam dados.
2. Planos, autorização, locks, concorrência, falhas parciais e recuperação após reinício têm testes relevantes; limites de rollback são explícitos.
3. O registro confiável contém pelo menos 50 aplicações oficiais distintas verificadas e política implementada de atualização e revogação.
4. CLI e GTK4/libadwaita usam operações reais e contratos validados, com acessibilidade e desempenho medidos.
5. DEB, RPM, PKGBUILD e portátil são instalados, atualizados e removidos em ambientes compatíveis; serviços e privilégios são integrados corretamente.
6. Licença, compatibilidade, revisão de segurança, SBOM, checksums, assinaturas, notas e documentação correspondem ao artefato avaliado.
7. O [checklist de release](RELEASE_CHECKLIST.md) está satisfeito e a decisão de promoção está registrada.

Fixtures de parser não comprovam suporte de sistema. CI verde de inventário não aprova operações de escrita. Nenhum marco recebe percentual presumido de prontidão.

## Próxima ação

Após organizar o fluxo, executar **UNI-007**, o executor de leitura com tempo e saída limitados, e avaliar **UNI-008**, a concorrência do scan preservando a ordenação dos snapshots. Isso reforça a validação de inventário já prevista antes de ampliar providers. A descoberta manual limitada, antes indicada como próxima funcionalidade, permanece em **UNI-009**.

## Continuidade e bloqueios

Consulte [DECISIONS.md](DECISIONS.md), [BLOCKERS.md](BLOCKERS.md), [COMPATIBILITY.md](COMPATIBILITY.md) e [SECURITY.md](../SECURITY.md). A licença continua dependente do mantenedor. HTTP 403 de um ambiente de execução e ausência de systemd/D-Bus/Polkit reais são bloqueios daquele ambiente; a evidência remota deve ser avaliada separadamente. Trabalho independente continua com seus limites registrados.

Não usar o PC principal para testes nesta fase. Não escolher licença, habilitar operações não validadas ou declarar integração pronta para encerrar uma tarefa de planejamento.
