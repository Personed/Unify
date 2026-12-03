# Requisitos do produto — Unify

## Objetivo

O Unify deve reunir descoberta, consulta, instalação, atualização, manutenção e remoção de aplicativos Linux em uma experiência única. Cada instalação conserva seu gerenciador responsável; o Unify coordena a experiência e delega resolução de dependências, locks e transações às ferramentas nativas.

O produto continua independente e multidistribuição. O Link-OS será um consumidor e ambiente de integração, com responsabilidades próprias de empacotamento, configuração e validação. A evolução do Unify não torna automaticamente obrigatória sua interface completa para a primeira ISO do Link-OS.

## Estado observado e significado de conclusão

O baseline é o commit [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3), com uma CLI Rust de inventário, SQLite, providers de leitura e evidências de identidade. A execução remota [47041897502](https://github.com/Personed/Unify/actions/runs/47041897502) terminou com sucesso. Isso comprova os jobs executados por aquela CI; não comprova operações de ciclo de vida, serviço ou interface gráfica. A evidência e suas limitações estão em [BASELINE.md](docs/BASELINE.md).

Os requisitos abaixo definem o destino do desenvolvimento. Sua presença neste documento não significa implementação. Uma entrega está concluída quando todos os requisitos obrigatórios de seu perfil têm implementação, testes relevantes e evidência vinculada à revisão e ao artefato avaliados. Não existe promessa de compatibilidade universal ou de ausência absoluta de defeitos.

## Perfis de entrega

| Perfil | Escopo obrigatório | Limite da declaração |
| --- | --- | --- |
| Candidato de integração Link-OS | Linux x86_64, Pacman, Flatpak de usuário e sistema, AppImages gerenciadas, registro confiável para os fluxos oferecidos, CLI, GTK4/libadwaita, serviço D-Bus/Polkit e pacote Arch integrado | Candidato qualificado para as versões e operações testadas no Link-OS. Não equivale à v1.0 multidistribuição concluída. |
| Unify v1.0 | Operações dos providers na matriz declarada, descoberta ampliada, registro assinado com pelo menos 50 aplicações de fontes oficiais verificadas, CLI/GUI, serviço, DEB, RPM, PKGBUILD e artefato portátil | Suporte limitado às combinações de sistema, versão, arquitetura, provider, operação e escopo documentadas. A qualificação upstream não depende de uma ISO downstream estar disponível. |

O gate Link-OS pode ser exercitado antes da qualificação global. Os requisitos multidistribuição e as 50 aplicações oficiais permanecem no escopo da v1.0 estabelecido pelo [plano mestre](docs/MASTER_PLAN.md). Qualquer redução desse escopo exige decisão explícita em [DECISIONS.md](docs/DECISIONS.md).

## Usuários e jornadas

O usuário deve conseguir encontrar um aplicativo, distinguir suas origens, compreender o que está instalado e executar a ação adequada sem precisar descobrir sozinho qual ferramenta controla cada cópia. O administrador precisa de planos verificáveis, autorização delimitada, diagnóstico e recuperação documentada. A manutenção de uma distribuição precisa de pacotes versionados e contratos estáveis.

As jornadas obrigatórias são descobrir e consultar instalações; pesquisar no catálogo; escolher origem e escopo; revisar um plano; autorizar quando necessário; acompanhar a operação; reconhecer sucesso, falha ou recuperação pendente; atualizar aplicativos; remover uma instalação selecionada preservando dados; e diagnosticar problemas sem ampliar permissões implicitamente.

## Requisitos funcionais e de qualidade

“Ambos” significa obrigatório nos dois perfis dentro do escopo declarado. As tarefas adicionais de descoberta manual, reconciliação por eventos, curadoria de 50 fontes e qualificação global pertencem ao gate v1.0. Os gates do [roadmap](ROADMAP.md) explicitam essa divisão. Operações não implementadas ou não verificadas continuam indisponíveis na CLI e na interface.

| ID | Requisito | Aceite observável | Perfil e tarefas |
| --- | --- | --- | --- |
| UR-001 | Inventário passivo e limitado | Scanner sem elevação; comandos nativos com limites de tempo e saída; arquivos descobertos não são executados; falhas de fonte são identificáveis. | Ambos para fontes oferecidas; UNI-007. Ampliação v1.0: UNI-009, 011. |
| UR-002 | Identidade e instalação separadas | Aplicativos agrupam instalações sem perder provider, escopo e ID nativo. Ambiguidade mantém identidade local; evidência de identidade não concede posse ou autorização. | Ambos; UNI-006, 022. Descoberta adicional: UNI-009. |
| UR-003 | Persistência consistente | Falhas conservam snapshots válidos; migrações são testadas; concorrência não permite que observações antigas substituam silenciosamente as novas. | Ambos; UNI-008. Reconciliação por eventos v1.0: UNI-010. |
| UR-004 | Contratos versionados | CLI JSON, modelos e IPC têm versões, erros e compatibilidade explícitos; capabilities representam operações executáveis. | Ambos; UNI-006, 013, 015. |
| UR-005 | Compatibilidade verificável | A matriz distingue detecção, leitura e escrita por ambiente. Sistemas imutáveis recusam ações incompatíveis. Fixtures não equivalem a validação de sistema. | Recusa segura em ambos: UNI-012. Matriz global v1.0: UNI-005, 011, 037. |
| UR-006 | Planejamento antes da execução | Planos identificam alvo, origem, escopo, efeitos, condições e limites; estado alterado ou plano obsoleto exige revalidação. | Ambos; UNI-013, 019. |
| UR-007 | Operações coordenadas e recuperáveis | Fila, journal e locks nativos evitam concorrência indevida; falhas e reinícios deixam estado consultável; cancelamento respeita pontos seguros. | Ambos; UNI-014, 018. |
| UR-008 | Autorização mínima | IPC tipado e serviço separado revalidam chamador e operação; Polkit tem testes positivos e negativos; a GUI não roda como root. | Ambos; UNI-015, 016, 017. |
| UR-009 | Ciclo de vida Pacman | Consulta, instalação, atualização e remoção funcionam no Arch declarado. Atualização da base usa a transação completa apropriada, sem induzir atualizações parciais. | Ambos; UNI-019, 020. |
| UR-010 | Ciclo de vida Flatpak | Refs, remotes e escopos usuário/sistema permanecem explícitos; operações são testadas com serviços reais e autorização correspondente. | Ambos; UNI-021. |
| UR-011 | Registro de fontes confiável | Esquema declarativo sem comandos arbitrários; origem, integridade, assinatura e revogação verificadas. A v1.0 exige 50 aplicações oficiais distintas, com evidência por entrada. | Ambos para fluxos oferecidos: UNI-022, 023. Curadoria v1.0: UNI-024. |
| UR-012 | AppImages gerenciadas | Importação explícita registra posse; atualização verifica artefato, usa staging e recupera interrupções; descoberta não autoriza remoção. | Ambos; UNI-026, 027. |
| UR-013 | Importação de pacotes externos | Formato, arquitetura, origem e provider são verificados antes do plano; formatos incompatíveis são recusados; o registro não executa comandos arbitrários. | Ambos nos formatos declarados; UNI-025. |
| UR-014 | Diagnóstico, reparo e rollback honestos | Diagnóstico do inventário é separado da instalação; reparos têm efeitos explícitos; rollback só é anunciado com implementação e garantia testadas. | Ambos nas capacidades declaradas; UNI-028. |
| UR-015 | Ciclo de vida multidistribuição | APT, DNF, Zypper, Snap e variantes cumprem as operações anunciadas em ambientes reais da matriz. Restrições são visíveis. | v1.0; UNI-033, 034, 035, 036, 037. |
| UR-016 | CLI completa | Comandos compartilham contratos do backend, com seleção inequívoca, erros estruturados, progresso e cancelamento documentados. | Ambos; UNI-029. |
| UR-017 | Interface GTK4/libadwaita funcional | Catálogo, inventário, origem, escopo, plano e resultado usam o backend real; operações de sistema passam pela autorização prevista. | Ambos; UNI-030. |
| UR-018 | Acessibilidade e localização | Fluxos essenciais funcionam com teclado e tecnologia assistiva; textos e traduções seguem política de idiomas declarada e validação reproduzível. | Ambos; UNI-031. |
| UR-019 | Desempenho mensurado | Orçamentos de tempo, memória e trabalho em segundo plano são definidos antes da qualificação e medidos em cenários reproduzíveis. | Ambos; UNI-032. |
| UR-020 | Pacotes instaláveis e atualizáveis | Instalação, atualização, migração e remoção preservam dados e respeitam o proprietário dos arquivos. O portátil documenta limites e componentes privilegiados. | Arch em ambos: UNI-038. DEB/RPM/portátil v1.0: UNI-039, 040, 041. |
| UR-021 | Release verificável | Licença decidida pelo mantenedor; versões, checksums, assinaturas, SBOM, revisão e documentação correspondem ao artefato publicado. | Ambos: UNI-003, 042, 044. Qualificação/promoção v1: UNI-045, 046. Aceite Link-OS: UNI-043. |
| UR-022 | Contrato Link-OS | Revisão e pacote fixados; Wayland, agente Polkit, providers e migrações testados no live e no sistema instalado. O pacman atualiza a cópia fornecida pela distro. | Link-OS; UNI-043. |
| UR-023 | Uso e suporte documentados | Usuário e administrador conseguem instalar, atualizar, diagnosticar e recuperar situações suportadas usando a documentação da versão. | Ambos; UNI-047. |
| UR-024 | Progresso rastreável | Issues têm dependências, aceite e evidências; documentos concluídos são distinguidos de validação funcional; bloqueios permanecem visíveis. | Ambos; UNI-001, 002, 004. |

## Limites e preservação de dados

AUR não integra o caminho obrigatório desta entrega, pois não há escopo aprovado e implementado para esse provider. rpm-ostree e bootc não recebem operações de pacote tradicional por aproximação. Novos formatos e providers exigem contrato e qualificação próprios.

Uma operação que afete dados pessoais precisa de seleção e consentimento específicos. Atualizar ou remover o pacote Unify não remove automaticamente o inventário nem dados de aplicativos. Operações entre providers não têm atomicidade global; a interface apresenta resultados parciais e ações de recuperação com precisão.

O PC principal do mantenedor não é ambiente de teste autorizado nesta fase. Testes usam VMs, contêineres ou runners descartáveis adequados. A linguagem Rust não substitui a medição de desempenho.

## Critérios de promoção

O candidato Link-OS exige os gates UG-01–UG-08 e os requisitos aplicáveis ao perfil. A v1.0 exige UG-01–UG-07 e UG-09–UG-12, com revisão de segurança obrigatória mesmo quando a ISO Link-OS não estiver disponível. Bloqueio crítico ou alto que afete segurança, dados, atualização ou recuperação impede a promoção até resolução ou alteração explícita de escopo pelo mantenedor.

A conclusão é registrada no [checklist de release](docs/RELEASE_CHECKLIST.md). Contagem de issues fechadas é uma medida de trabalho, não uma certificação de prontidão.
