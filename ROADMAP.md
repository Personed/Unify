# Roadmap de desenvolvimento do Unify

## Ponto de partida

O inventário 0.1 existente é o baseline de implementação, não uma release completa de gerenciamento de aplicativos. O commit observado, a CI e as limitações estão em [BASELINE.md](docs/BASELINE.md). O destino continua sendo a [v1.0 multidistribuição](docs/MASTER_PLAN.md), com um candidato de integração Link-OS qualificado separadamente.

Os marcos são ordenados por dependências e evidências, sem datas de conclusão presumidas. IDs `UNI-XXX` identificam as tarefas operacionais. Seus estados e vínculos ficam nas issues e no registro de tarefas do projeto. Um marco pode conter trabalho independente de outro perfil; as exigências de promoção estão nos gates.

## Marcos

| Marco | Tarefas | Objetivo e condição de saída |
| --- | --- | --- |
| M0 — Baseline e fluxo | UNI-001–005 | Reconciliar requisitos e evidências, estabelecer issues e fluxo de agentes, registrar decisão de licença, preparar infraestrutura e declarar matriz. Registrar separadamente o que foi verificado e o que segue bloqueado. |
| M1 — Inventário e contratos | UNI-006–012 | Versionar JSON, limitar consultas, preservar ordenação dos snapshots, ampliar descoberta segura, reconciliar eventos, verificar inventário real e recusar ações imutáveis incompatíveis. |
| M2 — Planos, execução e autorização | UNI-013–018 | Implementar planos revalidáveis, journal/fila/locks, D-Bus, Polkit, serviço systemd e testes de falhas. Escrita de sistema exige autorização e recuperação verificadas. |
| M3 — Pacman e Flatpak | UNI-019–021 | Entregar catálogo e ciclo de vida Pacman, mais Flatpak usuário/sistema, com operações reais, preservação de dados e resultados verificáveis. |
| M4 — Fontes e aplicativos externos | UNI-022–028 | Entregar registro confiável, curadoria de 50 aplicações oficiais, importação nativa, AppImages gerenciadas/atualizáveis e reparos suportados. |
| M5 — CLI e interface | UNI-029–032 | Completar CLI e GTK4/libadwaita, acessibilidade/localização e orçamento de desempenho, usando jornadas reais sobre backend validado. |
| M6 — Qualificação multidistribuição | UNI-033–037 | Implementar e testar APT, DNF, Zypper, Snap e variantes declaradas nas combinações de versão, arquitetura, operação e escopo anunciadas. |
| M7 — Empacotamento e entrega | UNI-038–042 | Entregar pacote Arch, DEB, RPM, portátil e pipeline de release, com licença, instalação/atualização/remoção, migrações e artefatos verificáveis. |
| M8 — Aceite e integração | UNI-043–047 | Qualificar Link-OS, revisar segurança, completar qualificação v1.0, decidir promoção e finalizar documentação de usuário/administração. |

## Gates de prontidão

Uma tarefa fechada só contribui para um gate quando seu aceite e a evidência correspondente estiverem satisfeitos. “Não executado”, “bloqueado”, “falhou” e “passou” são estados distintos. Resultados de uma revisão não são transferidos automaticamente para outra.

| Gate | Tarefas essenciais | Evidência exigida |
| --- | --- | --- |
| UG-01 — Inventário e contratos | UNI-006, 007, 008, 012 | Contratos versionados, execução limitada, snapshots ordenados e recusa segura em sistemas incompatíveis. |
| UG-02 — Serviço e autorização | UNI-013–018 | Planos, fila, locks, D-Bus, Polkit e systemd com autorização positiva/negativa e recuperação real. |
| UG-03 — Arch | UNI-019, 020 | Catálogo e ciclo de vida Pacman, atualização completa e preservação de dados em ambiente real. |
| UG-04 — Flatpak | UNI-021 | Operações de usuário/sistema, refs/remotes explícitos e falhas verificadas. |
| UG-05 — Aplicativos externos | UNI-022, 023, 025, 026, 027 | Registro confiável, importação compatível, posse e atualização recuperável de AppImages. |
| UG-06 — Experiência de uso | UNI-028–032, 047 | CLI, GUI, diagnósticos/reparos declarados, acessibilidade, localização, desempenho e documentação. |
| UG-07 — Pacote Arch | UNI-003, 038, 042 | Licença, pacote completo, migrações e release verificável. |
| UG-08 — Integração Link-OS | UNI-043, 044 | Testes no live e sistema instalado, contrato downstream e revisão de segurança. |
| UG-09 — Descoberta e catálogo completos | UNI-009, 010, 024 | Descoberta manual segura, reconciliação por eventos e 50 aplicações oficiais verificadas. |
| UG-10 — Multidistribuição | UNI-005, 011, 033–037 | Matriz declarada, inventário e operações reais nos providers/sistemas anunciados. |
| UG-11 — Outros formatos | UNI-039, 040, 041 | DEB, RPM e portátil instalados, atualizados e removidos com serviços e dados preservados. |
| UG-12 — RC v1.0 | UNI-045, 046; revisão UNI-044 obrigatória | Qualificação do artefato upstream exato, revisão de segurança e decisão de promoção. |

O **candidato Link-OS** exige UG-01–UG-08. A **v1.0 upstream** exige UG-01–UG-07 e UG-09–UG-12. A revisão de segurança UNI-044 continua obrigatória para ambos; a v1.0 não depende de uma ISO downstream estar disponível. O registro de gates do projeto é a fonte computável para a apresentação de prontidão.

## Caminho de dependências

1. Baseline, contrato de dados, ambiente e executor de leitura confiável.
2. Planos e coordenação; em paralelo, IPC e autorização.
3. Operações Pacman e Flatpak usando a infraestrutura validada.
4. Registro e importação gerenciada; AppImages com posse e atualização recuperável.
5. CLI e GUI que consomem os contratos já exercitados.
6. Pacotes e testes do candidato Link-OS.
7. Conclusão das operações multidistribuição, curadoria e formatos restantes para a v1.0.

O registro e a validação de leitura multidistribuição podem avançar em paralelo ao serviço. A curadoria não bloqueia a primeira operação nativa de desenvolvimento, mas continua obrigatória para a v1.0. Não se antecipa escrita de sistema sem autorização validada para conectar uma interface mais cedo.

## Próxima fatia de implementação

Após estabelecer o fluxo, começar por **UNI-007 — executor de leitura com timeout e limites de saída**, acompanhada da avaliação de **UNI-008 — concorrência de scans**.

No baseline, consultas nativas usam `Command::output()` e o scan adquire a reserva de escrita SQLite antes de consultar providers, para impedir commits em ordem inversa à coleta. Sem limites explícitos, uma consulta presa pode prolongar essa reserva. A mudança deve encerrar e coletar processos de forma limitada, conservar o último snapshot válido da fonte e produzir erro útil. Alterar a concorrência deve preservar a ordenação; mover consultas para fora da transação sem protocolo equivalente não atende ao aceite.

Essa prioridade reforça a validação de inventário, concorrência e recuperação já exigida pelo plano mestre. **UNI-009 — descoberta manual limitada** continua no backlog e preserva a próxima funcionalidade registrada anteriormente. Referências: [consultas nativas](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-providers/src/packages.rs), [coordenação do scan](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-cli/src/main.rs) e [inventário](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-inventory/src/lib.rs).

## Aceites finais e limites

O candidato Link-OS cobre x86_64, Pacman, Flatpak usuário/sistema e AppImages gerenciadas, com CLI, GUI, serviço e pacote Arch. Sua integração exige o live e o sistema instalado. A distro mantém as tarefas de empacotamento/configuração e seus próprios gates; o marco não torna o Unify obrigatório para a primeira ISO.

A v1.0 exige a matriz multidistribuição, registro assinado com pelo menos 50 aplicações oficiais verificadas, formatos de distribuição, revisão e documentação. Capabilities indisponíveis continuam indisponíveis e só podem coexistir com a release quando o escopo declarar esse limite. Não se reduz o escopo silenciosamente para promover uma release.

## Fluxo operacional e bloqueios

Uma issue entra em execução quando suas dependências necessárias estão satisfeitas e o aceite pode ser testado. Cada mudança liga requisito, tarefa, revisão, comandos e evidência. Pull requests documentam comportamento, validação e limites. Gates são reavaliados quando contratos ou artefatos mudam.

Bloqueios de rede, licença e serviços reais ficam em [BLOCKERS.md](docs/BLOCKERS.md); trabalho independente continua. Falha de infraestrutura não conta como teste aprovado. A licença depende do mantenedor antes da distribuição pública de artefatos, sem impedir implementação local. Não usar o PC principal nesta fase.

## Correspondência com o roadmap anterior

| Etapa histórica | Correspondência atual |
| --- | --- |
| 0.1 — Inventário local | Baseline preservado e reforço M1. |
| 0.2 — Planejamento | M2, com contratos e autorização explícitos. |
| 0.3 — Ciclo de vida | M3, M6 e testes de falhas M2. |
| 0.4 — AppImages gerenciadas | M4. |
| Interface e origens posteriores | M5 e M6, dentro do destino v1.0 já estabelecido. |

O [plano anterior](docs/superpowers/plans/2026-12-03-unify-v1.md) permanece como histórico. O [PRD](PRD.md) define os requisitos atuais e as issues formam a fila operacional.
