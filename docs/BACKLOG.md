# Backlog operacional do Unify

Gerado por `python3 scripts/project.py render`. As issues mantêm o estado atual; esta tabela não duplica status.

Fonte: [catálogo](../project/tasks.json) · [roadmap](../ROADMAP.md) · [fluxo](DEVELOPMENT_FLOW.md).

## M0 — Fundamentos e execução

Baseline, decisões, infraestrutura e fluxo operacional.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-001](https://github.com/Personed/Unify/issues/1) Consolidar requisitos, baseline e escopos de aceitação | P0 | — | linkos, v1 |
| [UNI-002](https://github.com/Personed/Unify/issues/2) Publicar fluxo operacional, issues e prompt de continuidade | P0 | UNI-001 | linkos, v1 |
| [UNI-003](https://github.com/Personed/Unify/issues/3) Registrar a decisão do mantenedor sobre a licença do Unify | P0 | UNI-001 | linkos, v1 |
| [UNI-004](https://github.com/Personed/Unify/issues/4) Preparar ambientes descartáveis e diagnóstico prévio de infraestrutura | P0 | UNI-001 | linkos, v1 |
| [UNI-005](https://github.com/Personed/Unify/issues/5) Fixar a matriz de suporte e os perfis candidatos de release | P1 | UNI-001 | linkos, v1 |

## M1 — Inventário e contratos

Leituras limitadas, consistência e contratos públicos.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-006](https://github.com/Personed/Unify/issues/6) Versionar contratos JSON, capacidades e erros públicos | P0 | UNI-001 | linkos, v1 |
| [UNI-007](https://github.com/Personed/Unify/issues/7) Limitar subprocessos das consultas de inventário | P0 | UNI-001 | linkos, v1 |
| [UNI-008](https://github.com/Personed/Unify/issues/8) Reduzir contenção do scan preservando ordem e consistência | P0 | UNI-006, UNI-007 | linkos, v1 |
| [UNI-009](https://github.com/Personed/Unify/issues/9) Completar descoberta limitada de instalações manuais | P1 | UNI-006, UNI-007 | v1 |
| [UNI-010](https://github.com/Personed/Unify/issues/10) Implementar detecção de mudanças e reconciliação limitada | P1 | UNI-008, UNI-009 | v1 |
| [UNI-011](https://github.com/Personed/Unify/issues/11) Validar inventário e comandos contra gerenciadores reais | P1 | UNI-004, UNI-005, UNI-006, UNI-007 | v1 |
| [UNI-012](https://github.com/Personed/Unify/issues/12) Bloquear operações incompatíveis em sistemas imutáveis | P0 | UNI-005, UNI-006 | linkos, v1 |

## M2 — Planejamento e autorização

Planos, journal, locks, IPC, Polkit e recuperação.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-013](https://github.com/Personed/Unify/issues/13) Implementar intenção, plano e revalidação de operações | P0 | UNI-006, UNI-008 | linkos, v1 |
| [UNI-014](https://github.com/Personed/Unify/issues/14) Implementar journal, fila e coordenação de locks | P0 | UNI-013 | linkos, v1 |
| [UNI-015](https://github.com/Personed/Unify/issues/15) Implementar IPC D-Bus tipado e versionado | P0 | UNI-006, UNI-013 | linkos, v1 |
| [UNI-016](https://github.com/Personed/Unify/issues/16) Implementar autorização Polkit por ação e chamador | P0 | UNI-004, UNI-015 | linkos, v1 |
| [UNI-017](https://github.com/Personed/Unify/issues/17) Implementar serviço systemd e recuperação de execução | P0 | UNI-004, UNI-014, UNI-016 | linkos, v1 |
| [UNI-018](https://github.com/Personed/Unify/issues/18) Automatizar cenários reais de falha e preservação de dados | P0 | UNI-004, UNI-014, UNI-017 | linkos, v1 |

## M3 — Pacman e Flatpak

Ciclo de vida real dos providers centrais do Link-OS.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-019](https://github.com/Personed/Unify/issues/19) Implementar catálogo e planejamento Pacman | P0 | UNI-004, UNI-013 | linkos, v1 |
| [UNI-020](https://github.com/Personed/Unify/issues/20) Implementar ciclo de vida Pacman no Arch | P0 | UNI-014, UNI-017, UNI-018, UNI-019 | linkos, v1 |
| [UNI-021](https://github.com/Personed/Unify/issues/21) Implementar ciclo de vida Flatpak por origem e escopo | P0 | UNI-013, UNI-014, UNI-017, UNI-018 | linkos, v1 |

## M4 — Fontes e AppImages

Registro confiável, importação, posse e atualização.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-022](https://github.com/Personed/Unify/issues/22) Definir registro declarativo e versionado de fontes | P1 | UNI-006 | linkos, v1 |
| [UNI-023](https://github.com/Personed/Unify/issues/23) Implementar confiança, atualização e revogação do registro | P0 | UNI-022 | linkos, v1 |
| [UNI-024](https://github.com/Personed/Unify/issues/24) Curar ao menos 50 aplicações de fontes oficiais verificadas | P1 | UNI-022, UNI-023 | v1 |
| [UNI-025](https://github.com/Personed/Unify/issues/25) Implementar importação de pacotes externos pelo provider nativo | P1 | UNI-013, UNI-017, UNI-020, UNI-023 | linkos, v1 |
| [UNI-026](https://github.com/Personed/Unify/issues/26) Implementar importação e posse de AppImages gerenciadas | P1 | UNI-013, UNI-022, UNI-023 | linkos, v1 |
| [UNI-027](https://github.com/Personed/Unify/issues/27) Implementar atualização recuperável de AppImages | P1 | UNI-014, UNI-018, UNI-026 | linkos, v1 |
| [UNI-028](https://github.com/Personed/Unify/issues/28) Implementar diagnóstico e reparos limitados por provider | P1 | UNI-020, UNI-021, UNI-027 | linkos, v1 |

## M5 — CLI e interface

Experiência nativa funcional, acessível e medida.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-029](https://github.com/Personed/Unify/issues/29) Completar CLI de gerenciamento sobre os contratos validados | P1 | UNI-006, UNI-015, UNI-020, UNI-021, UNI-027 | linkos, v1 |
| [UNI-030](https://github.com/Personed/Unify/issues/30) Implementar interface GTK4/libadwaita com operações reais | P1 | UNI-017, UNI-020, UNI-021, UNI-027, UNI-029 | linkos, v1 |
| [UNI-031](https://github.com/Personed/Unify/issues/31) Validar acessibilidade, localização e integração Wayland | P1 | UNI-030 | linkos, v1 |
| [UNI-032](https://github.com/Personed/Unify/issues/32) Definir e comprovar orçamento de desempenho | P1 | UNI-008, UNI-030 | linkos, v1 |

## M6 — Multidistribuição

Providers e compatibilidade da v1 ampla.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-033](https://github.com/Personed/Unify/issues/33) Implementar ciclo de vida APT nas versões declaradas | P1 | UNI-005, UNI-011, UNI-014, UNI-017, UNI-018 | v1 |
| [UNI-034](https://github.com/Personed/Unify/issues/34) Implementar ciclo de vida DNF/RPM nas versões declaradas | P1 | UNI-005, UNI-011, UNI-012, UNI-014, UNI-017, UNI-018 | v1 |
| [UNI-035](https://github.com/Personed/Unify/issues/35) Implementar ciclo de vida Zypper nas versões declaradas | P1 | UNI-005, UNI-011, UNI-014, UNI-017, UNI-018 | v1 |
| [UNI-036](https://github.com/Personed/Unify/issues/36) Implementar e validar ciclo de vida Snap com daemon real | P1 | UNI-005, UNI-011, UNI-014, UNI-017, UNI-018 | v1 |
| [UNI-037](https://github.com/Personed/Unify/issues/37) Qualificar variantes e restrições da matriz anunciada | P2 | UNI-005, UNI-011, UNI-012, UNI-033, UNI-034, UNI-035 | v1 |

## M7 — Empacotamento e releases

Artefatos rastreáveis e ciclo de vida dos pacotes.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-038](https://github.com/Personed/Unify/issues/38) Produzir e validar o pacote Arch completo | P1 | UNI-017, UNI-029, UNI-030 | linkos, v1 |
| [UNI-039](https://github.com/Personed/Unify/issues/39) Produzir e validar pacotes DEB | P1 | UNI-017, UNI-029, UNI-030, UNI-033 | v1 |
| [UNI-040](https://github.com/Personed/Unify/issues/40) Produzir e validar pacotes RPM | P1 | UNI-017, UNI-029, UNI-030, UNI-034, UNI-035 | v1 |
| [UNI-041](https://github.com/Personed/Unify/issues/41) Definir e validar o artefato portátil | P1 | UNI-017, UNI-029, UNI-030 | v1 |
| [UNI-042](https://github.com/Personed/Unify/issues/42) Implementar pipeline de candidatos e release verificável | P0 | UNI-003, UNI-038 | linkos, v1 |

## M8 — Qualificação e integração

Evidência, documentação e aceite dos perfis.

| Tarefa | Prioridade | Dependências | Perfis |
| --- | --- | --- | --- |
| [UNI-043](https://github.com/Personed/Unify/issues/43) Qualificar a integração do Unify em uma composição Link-OS | P0 | UNI-018, UNI-020, UNI-021, UNI-027, UNI-031, UNI-032, UNI-038, UNI-042, UNI-044, UNI-047 | linkos |
| [UNI-044](https://github.com/Personed/Unify/issues/44) Revisar segurança, recuperação e fronteiras de privilégio | P0 | UNI-018, UNI-023, UNI-030, UNI-038 | linkos, v1 |
| [UNI-045](https://github.com/Personed/Unify/issues/45) Qualificar a candidata v1 na matriz multidistribuição | P0 | UNI-005, UNI-011, UNI-024, UNI-028, UNI-033, UNI-034, UNI-035, UNI-036, UNI-037, UNI-039, UNI-040, UNI-041, UNI-042, UNI-044, UNI-047 | v1 |
| [UNI-046](https://github.com/Personed/Unify/issues/46) Concluir aceite e promoção da release estável | P0 | UNI-045 | v1 |
| [UNI-047](https://github.com/Personed/Unify/issues/47) Documentar uso, administração e recuperação | P1 | UNI-028, UNI-029, UNI-030 | linkos, v1 |
