# Roadmap do Unify

| Marco | Escopo | Evidência exigida |
| --- | --- | --- |
| 0.1 Inventário local | Workspace Rust, detecção, providers de leitura, AppStream e manifestos, SQLite, CLI e CI | Testes de parser e integração, consultas reais por distribuição e persistência entre processos. |
| 0.2 Planejamento de operações | Intenção tipada, seleção de instalação, pré-condições e planos a partir dos providers | Planos concretos em ambientes descartáveis, com ambiguidades, conflitos e indisponibilidade cobertos. |
| 0.3 Execução de ciclo de vida | Instalação, atualização, manutenção e remoção delegadas aos gerenciadores. Autorização separada para o escopo de sistema | Testes de autorização, perda de privilégios, locks, cancelamento, falhas parciais, transações nativas e preservação de dados. |
| 0.4 AppImages gerenciadas | Manifestos de posse, integridade, atualização com staging e troca atômica quando suportada | Arquivos reais, verificação de digests e testes de recuperação após interrupção. |
| Posterior | Interface gráfica e novas origens | Validação do backend e estabilização do contrato consumido pela interface. |

Esta entrega implementa o escopo de inventário. Cobertura de Flatpak em instalações nomeadas, leitura de metadados embutidos em AppImages e atualização de aplicativos ficam para fases posteriores.
