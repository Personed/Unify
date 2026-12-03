# Contrato de integração com o Link-OS

## Objetivo e estado

Este documento define o que precisa ser comprovado para o Unify se tornar a central de aplicativos do [Link-OS](https://github.com/Personed/Link-OS). É um contrato de entrega e validação; sua existência não aprova uma release nem demonstra que as operações planejadas já funcionam.

A referência inicial é o Unify no commit [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3), uma CLI de inventário. A [composição experimental do Link-OS](https://github.com/Personed/Link-OS/blob/700c2130cb50c2fd8272983a82903339642649be/docs/UNIFY.md) fixa esse commit em `unify-cli 0.1.0.r16.g661f3eb-1`. Ela registra testes de instalação, atualização e remoção **do pacote Unify pelo pacman**. Isso não demonstra instalação, atualização ou remoção de aplicativos pelo Unify; o [teste da composição](https://github.com/Personed/Link-OS/blob/700c2130cb50c2fd8272983a82903339642649be/scripts/test-unify-package) exige que essas capacidades ainda sejam `unsupported`.

O pacote experimental está fora dos manifests de ISO e de publicação na referência examinada. A decisão de licença continua pendente do mantenedor. Nenhuma nova validação de runtime foi executada para escrever este contrato.

## Dois perfis de conclusão

| Perfil | Escopo obrigatório | Evidência final |
| --- | --- | --- |
| Integração Link-OS | Arch Linux x86_64; operações Pacman com atualização completa da base; Flatpak nos escopos de usuário e sistema; AppImages gerenciadas; GUI GTK4/libadwaita; autorização Polkit; pacote Arch e composição Hyprland/Caelestia. | Candidata upstream e pacote testados em VM live e instalada do Link-OS, com serviços reais e operações completas. |
| Unify v1 completo | Requisitos do produto e todos os providers, distribuições, versões e arquiteturas anunciados na matriz aprovada; registro de fontes com pelo menos 50 aplicativos oficiais verificados; artefatos DEB, RPM, Arch e portátil; CLI, GUI, segurança e documentação completas para esse escopo. | Qualificação multidistribuição e checklist de release completo, com resultados por operação e artefato. |

O perfil Link-OS pode ser aceito antes da conclusão do perfil v1 completo. Aceitar o primeiro não permite anunciar a v1 completa nem suporte de escrita nos demais providers. Os 50 aplicativos são identidades verificadas no registro; variantes da mesma aplicação não contam como 50 aplicações diferentes. A integração Link-OS precisa validar todas as fontes habilitadas nesse perfil, mesmo antes da meta completa do catálogo.

As tarefas do Unify estão em [project/tasks.json](../project/tasks.json); os marcos e perfis, em [project/config.json](../project/config.json). A operação das issues e das evidências está em [DEVELOPMENT_FLOW.md](DEVELOPMENT_FLOW.md). O [checklist de release](RELEASE_CHECKLIST.md) separa as duas aceitações.

## Responsabilidades

| Componente | Responsabilidade |
| --- | --- |
| Unify upstream | Identidade e inventário, registro de fontes, contratos públicos, providers, planejamento e execução das operações, serviço autorizado, CLI, GUI, migrações e versões. |
| Gerenciador nativo | Dependências, banco de instalações, locks e garantias da transação que ele realmente oferece. |
| Link-OS | Revisão adotada, pacote e repositório assinado, política padrão de fontes, dependências de sessão, integração visual, testes da composição e promoção da candidata. |
| Caelestia | Lançador e apresentação de estados por interfaces documentadas, sem um segundo executor concorrente das mesmas atualizações. |
| distroctl | Diagnóstico e configuração do sistema operacional, sem duplicar o gerenciamento de aplicativos. |

Melhorias gerais pertencem ao Unify. Ajustes específicos da ISO, do pacote e da sessão pertencem ao Link-OS. A instalação distribuída do próprio Unify deve ser atualizada pelo pacman; um autoatualizador paralelo não integra este contrato.

## Contratos obrigatórios

### Identidade, inventário e capacidades

- Identificar separadamente o aplicativo lógico e cada instalação por provider, escopo, identificador nativo e localizador quando aplicável.
- Preservar a evidência de identidade e a origem declarada. Associação AppStream ou manifesto de identidade não prova posse do arquivo, autenticidade do fornecedor nem autorização de alteração.
- Manter registros ambíguos separados. A escolha de origem feita pelo usuário não pode ser substituída silenciosamente por uma preferência da distro.
- Informar último sucesso e falha de cada fonte. Um snapshot preservado após falha deve aparecer como informação anterior, sem indicar atualização bem-sucedida.
- Distinguir ação implementada, ação não suportada, ferramenta ausente, serviço indisponível, falta de autorização e configuração inválida.
- Versionar os contratos públicos consumidos pela GUI ou pela distro, incluindo JSON, erros e futuras interfaces D-Bus. Mudanças incompatíveis exigem coordenação com a composição.

### Operações e autorização

- Planejar a operação antes de executá-la e apresentar alvo, origem, escopo, dependências e efeitos relevantes. O plano deve ser revalidado se o estado mudar antes da execução.
- Executar descoberta e GUI como usuário comum. O serviço privilegiado recebe operações tipadas e verifica alvo, origem e autorização; não recebe comandos arbitrários para um shell.
- Usar os locks e transações nativos. A coordenação do Unify deve impedir duplicação de uma operação e apresentar a espera por um lock externo.
- No Arch, atualizar a base por uma transação completa equivalente a `pacman -Syu`. Uma solicitação sobre um aplicativo deve revelar a atualização mais ampla necessária antes da confirmação. Uma sincronização dos bancos não deve preparar uma atualização parcial.
- Testar Flatpak de usuário e sistema separadamente, inclusive a diferença de autorização e as instalações da mesma aplicação nos dois escopos.
- Gerenciar AppImages somente após importação ou instalação explícita, com registro de posse e origem. Encontrar um arquivo ou lançador não autoriza apagar, substituir ou executar seu conteúdo.
- Exibir fases quando não existir progresso mensurável. Sucesso de um provider e falha de outro produzem resultado parcial, seguido de nova leitura do estado real.
- Permitir cancelamento antes do início. Durante uma transação, habilitá-lo apenas quando o provider oferecer um mecanismo testado; documentar o limite e o estado final observado.
- Publicar recuperação e rollback somente onde houver implementação comprovada. O snapshot do inventário SQLite não desfaz alterações dos gerenciadores nem torna o lote globalmente atômico.

### Política de fontes e configuração padrão

A composição deve registrar, antes de habilitar operações, quais repositórios Pacman, remotes Flatpak e fontes de AppImage serão oferecidos; o escopo de cada um; a regra de preferência; e quem pode alterá-los. O Unify deve consumir uma configuração documentada, sem embutir preferências exclusivas do Link-OS no núcleo.

O registro e seus artefatos devem passar pelas verificações previstas no contrato de fontes. Falha de assinatura, integridade, validade ou autorização não pode resultar em instalação silenciosa. A UI precisa mostrar a origem escolhida e permitir que instalações distintas continuem distintas. Fontes adicionais, incluindo AUR ou Snap, exigem escopo e testes próprios; o provider Pacman não implica suporte ao AUR.

### Pacote e estado persistente

- Fixar tag/commit, checksum das fontes, dependências e versão de pacote; construir como usuário comum em Arch limpo.
- Instalar CLI, GUI, metadados desktop, ícones e arquivos de serviço/política corretos para a candidata. Não publicar atalhos para componentes inexistentes.
- Verificar instalação nova e atualização a partir da versão anterior suportada. Testar migração de schema com dados representativos, interrupção e recuperação.
- Preservar por padrão inventário, preferências, dados pessoais e aplicações gerenciadas ao atualizar ou remover o pacote Unify.
- Se houver downgrade suportado, testar compatibilidade e restauração. Se não houver, bloquear o caminho incompatível com uma mensagem clara; não presumir migração reversa.

## Matriz mínima em VM

Todos os cenários usam máquinas descartáveis. O PC principal do mantenedor não é ambiente de teste nesta etapa. Ryzen 5 4600G, 16 GB de RAM e Radeon RX 580 8 GB são uma referência futura, não hardware validado.

| Cenário | Resultado exigido |
| --- | --- |
| Live e primeiro login instalado | Provider Arch correto, inventário sem elevação, GUI aberta e launcher Caelestia funcional. |
| Pacman | Instalação, atualização completa e remoção de alvos de teste; plano e estado final conferidos pela ferramenta nativa. |
| Flatpak usuário/sistema | Operações reais em ambos os escopos; separação de instalações, origens e autorização. |
| AppImage gerenciada | Importação/instalação explícita, atualização, lançamento solicitado e remoção com posse verificada; arquivos apenas descobertos permanecem intactos. |
| Polkit e serviço real | Autorização concedida, negada e cancelada; agente ausente; sessões/usuários diferentes; chamadas inválidas rejeitadas. |
| Concorrência | Lock de outra ferramenta, duas solicitações equivalentes e lote entre providers; nenhum sucesso duplicado ou resultado perdido. |
| Falhas e cancelamento | Rede interrompida, assinatura inválida, disco insuficiente, provider indisponível e cancelamento nas fases suportadas; resultado e recuperação verificáveis. |
| Reinicialização | Encerrar serviço/processo e reiniciar a VM durante fases controladas; reconciliar operações e banco com o estado nativo. |
| Inventário e migração | Snapshot anterior preservado em falha de leitura, migração de versão anterior e integridade do banco após interrupção. |
| Pacote Unify | Instalação nova, atualização assinada e remoção preservam dados e aplicativos; serviço e arquivos desktop correspondem ao pacote instalado. |
| Experiência | Teclado, foco, leitores de tela quando aplicáveis, escala, mensagens úteis e métricas de desempenho dentro das metas aprovadas. |

O uso de snapshot de VM serve para restaurar o ambiente de teste. Ele não é evidência de rollback fornecido pelo Unify.

## Evidência de aceitação

Cada relatório deve incluir:

- SHA do Unify, SHA da composição Link-OS, versão do pacote e hash da ISO testada.
- Ambiente: imagem/base, arquitetura, kernel, serviços, sessão, versões das ferramentas e configuração de fontes.
- Comandos ou procedimento reproduzível, resultado esperado, resultado observado, códigos de saída e logs sanitizados.
- Estado antes/depois e verificação pelo gerenciador nativo para operações de escrita; integridade e preservação dos dados pessoais.
- Resultado separado para cada provider, escopo, cenário, instalação nova e versão anterior suportada.
- Limitações, falhas restantes, links de CI/artefatos e responsável pela revisão.

Evidências revisadas pertencem a [project/evidence.json](../project/evidence.json). Fechar uma issue, compilar o código, passar fixtures ou gerar o perfil archiso não aprova uma ISO. Alterações materiais de código, contrato, dependência ou composição exigem reavaliar os cenários afetados. O status deve indicar pendência quando a infraestrutura impedir a execução, sem converter bloqueio de ambiente em sucesso.

## Coordenação entre repositórios

| Link-OS | Contrapartida no Unify |
| --- | --- |
| [LOS-036 / issue #36 — auditoria](https://github.com/Personed/Link-OS/issues/36) | Matriz de capacidades, contratos e revisão candidata; [UNI-005](https://github.com/Personed/Unify/issues?q=UNI-005), [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043). |
| [LOS-037 / issue #37 — pacote](https://github.com/Personed/Link-OS/issues/37) | Licença, pacote Arch e evidências de ciclo de vida; [UNI-003](https://github.com/Personed/Unify/issues?q=UNI-003), [UNI-038](https://github.com/Personed/Unify/issues?q=UNI-038), [UNI-042](https://github.com/Personed/Unify/issues?q=UNI-042). |
| [LOS-038 / issue #38 — central gráfica](https://github.com/Personed/Link-OS/issues/38) | GUI, acessibilidade, desempenho, operações e qualificação da composição; [UNI-030](https://github.com/Personed/Unify/issues?q=UNI-030), [UNI-031](https://github.com/Personed/Unify/issues?q=UNI-031), [UNI-032](https://github.com/Personed/Unify/issues?q=UNI-032), [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043). |

A aceitação do perfil exige candidata identificada, revisão de segurança, gates do perfil aprovados e decisão registrada do mantenedor em [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043), com a revisão de [UNI-044](https://github.com/Personed/Unify/issues?q=UNI-044). A promoção à central padrão é decidida downstream em [LOS-038](https://github.com/Personed/Link-OS/issues/38). O aceite Link-OS não depende da qualificação/promoção multidistribuição UNI-045/UNI-046. Nenhuma dessas tarefas autoriza automaticamente publicar ou promover a versão no outro repositório.

Na política atual do Link-OS, LOS-036/037/038 pertencem ao marco opcional M7 e não bloqueiam a primeira ISO principal. Este fluxo não altera os gates G1–G8 do Link-OS. Tornar o Unify obrigatório para essa primeira ISO exige uma decisão de escopo registrada pelo mantenedor.
