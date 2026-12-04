# Design do software

## Estado e escopo deste documento

As seções **Modelo e resolução**, **Consultas**, **Persistência** e **Semântica da CLI** descrevem a implementação de inventário atual. As seções posteriores especificam trabalho futuro; a baseline histórica auditada permanece em [docs/BASELINE.md](docs/BASELINE.md). Um contrato descrito aqui não habilita uma capability nem comprova que a operação foi implementada ou testada.

O fluxo prioriza um perfil de integração verificável com o Link-OS, preservando o objetivo multidistribuição do [plano mestre](docs/MASTER_PLAN.md). Rust, GTK4/libadwaita, gerenciadores nativos como autoridade e a validação do backend antes da GUI continuam sendo as decisões de base. Os identificadores `UNI-XXX` relacionam o design ao backlog operacional.

## Modelo e resolução

`Application` reúne um ID, um nome de exibição e a evidência de resolução. `Installation` guarda provider e escopo, ID nativo, localizador, versão, arquitetura, origem e caminho, conforme informados pela fonte. O registro observado conserva o timestamp Unix e a evidência daquela instalação. O localizador do dpkg é `pacote:arquitetura`. O RPM conserva o NEVRA para distinguir instalações simultâneas. Zypper registra edição, arquitetura e repositório. O Pacman usa o nome do pacote. O Flatpak usa a ref completa por escopo. O AppImage usa o caminho absoluto canonizado na raiz e codificado byte a byte.

A resolução usa primeiro um manifesto TOML exato por fonte e `native_id`. A seguir usa o ID da ref de aplicativo Flatpak, um vínculo inequívoco entre o nome do pacote e o componente no AppStream ou um vínculo exato entre o desktop-file ID observado e um `launchable type="desktop-id"` no catálogo. O desktop-file ID é calculado relativamente ao diretório `applications`, trocando `/` por `-`, conforme a [especificação Desktop Entry](https://specifications.freedesktop.org/desktop-entry/latest-single/#desktop-file-id); a associação usa o valor `launchable` definido pelo [AppStream](https://www.freedesktop.org/software/appstream/docs/chap-Metadata.html#tag-launchable). IDs preservam maiúsculas, minúsculas e possíveis sufixos `.desktop`. Se um desktop-file ID não tiver componente ou apontar para componentes conflitantes, a instalação mantém sua identidade local. O nome sozinho é dado de exibição. Um manifesto com entradas conflitantes é rejeitado antes de atualizar o inventário.

Cada identidade também registra uma classe de confiança por instalação: `unverified` para identidade local sem vínculo canônico, `provider_reported` para ID declarado pelo provider, `catalog_matched` para vínculo exato com AppStream e `explicit_mapping` para vínculo exato no manifesto local. A classe é armazenada no JSON da aplicação dentro do snapshot SQLite; a migration 0002 preenche registros antigos a partir da evidência já persistida. As classes documentam o canal da evidência e não certificam assinatura, procedência ou autenticidade.

Os metadados padrão vêm de `metainfo`, catálogos `swcatalog` e diretórios legados `app-info`. Os leitores suportam XML e DEP-11 YAML com gzip, com limite de 64 MiB descompactados por arquivo. Catálogos explícitos precedem os padrão para nomes. Todos os vínculos exatos participam da detecção de conflitos por pacote. Erros em catálogos padrão são avisos. Erros em entradas explícitas abortam a varredura.

## Consultas

| Provider | Fonte |
| --- | --- |
| APT | `dpkg-query --show` com formato tabulado e estado instalado |
| DNF | `rpm --query --all` com campos NEVRA na base que o DNF usa |
| Pacman | `pacman --query --color never` |
| Zypper | `zypper --xmlout search --details --type package --installed-only`, sem refresh |
| Snap | API REST somente leitura `/v2/snaps` no socket `/run/snapd.socket` do daemon do sistema |
| Flatpak | `flatpak list --app` com ref, versão e origem, uma consulta por escopo |
| AppImage | Diretórios configurados, sem recursão. Raízes reais, limites de quantidade/bytes e cabeçalho ELF com assinatura AppImage tipo 1 ou 2 |

A seleção da distribuição usa `/etc/os-release`, com fallback para `/usr/lib/os-release` quando o primeiro está ausente. `ID` conhecido tem precedência sobre `ID_LIKE`. Debian usa o provider APT. A distribuição desconhecida ainda pode usar Flatpak e AppImage. Instalações nomeadas do Flatpak, árvores de outros usuários e descoberta dentro do sistema de arquivos de AppImages ficam fora da primeira fase. Os limites exatos e a separação entre lançamento, identidade e posse estão em [docs/MANUAL_DISCOVERY.md](docs/MANUAL_DISCOVERY.md).

O AppImage é identificado pela assinatura de formato e extensão. A assinatura identifica um candidato e seu caminho. Ela não certifica integridade, procedência ou validade do sistema de arquivos incorporado. Sem manifesto, cada candidato usa uma identidade local por caminho.

## Persistência

O SQLite guarda snapshots por fonte em `inventory_installations` e registra a última consulta bem-sucedida em `inventory_sources`. A versão do esquema reside em `PRAGMA user_version`. As migrations são incrementais e executadas dentro de uma transação. Versões futuras são rejeitadas.

O scan reserva uma geração em transação curta, consulta os providers fora da reserva de escrita e publica cada fonte em transação própria. A substituição só começa após uma fonte retornar o conjunto completo. Uma fonte bem-sucedida vazia remove as observações da fonte do inventário. Falha de descoberta preserva o snapshot, enquanto as outras fontes bem-sucedidas podem avançar. Falha de persistência reverte a publicação daquela fonte; não há atomicidade entre fontes. `last_seen` descreve uma observação e pode pertencer a um scan anterior.

## Semântica da CLI

`scan` retorna código 1 para falhas de fontes ou erros fatais. Flatpak ausente é reportado como indisponível. `list` pode retornar uma lista vazia. `info` exige um ID exato e retorna 1 para ID desconhecido. `search` procura por substring sem diferenciar maiúsculas em nome, ID, pacote, localizador e origem das instalações locais. Os comandos aceitam `--json`.

## Contratos de leitura — UNI-006 a UNI-008

**JSON e capacidades — UNI-006.** A CLI publica o envelope versionado definido em [docs/JSON_CONTRACT.md](docs/JSON_CONTRACT.md): `contract.name = "unify.cli"`, `contract.version = 1`, `command`, `status`, `data` e `errors`. Respostas de comando e erros fatais posteriores ao parse usam esse envelope quando `--json` está ativo. O contrato separa capability implementada (`unsupported`, `unprivileged`, `requires_authorization`), disponibilidade do backend (`available`, `unknown`, `tool_missing`, `service_unavailable`, `authorization_required`, `authorization_denied`) e erros operacionais estruturados. A presença de um executável produz `unknown`, não comprova serviço nem operação. Alvos de instalação preservam provider, escopo, identificador/localizador nativo, ref Flatpak no localizador, arquitetura, origem e caminho quando existentes. A compatibilidade v0 sem envelope não é convertida silenciosamente; consumidores migram para `data` validando a versão. O protocolo D-Bus futuro terá contrato próprio e não herdará automaticamente o envelope da CLI.

**Executor de consultas — UNI-007.** Introduzir um executor comum para comandos nativos de leitura, com caminho absoluto, argumentos estruturados, ambiente controlado, stdin fechado, prazo por consulta e limites de stdout/stderr. As duas saídas devem ser drenadas sem deadlock. Timeout, excesso de saída, erro de decodificação e falha do processo são resultados explícitos: não produzem um snapshot vazio de sucesso. O executor deve recolher o processo e tratar descendentes que mantenham pipes abertos. Os testes usam subprocessos controlados que travam, excedem limites e encerram com erro; consultas reais continuam necessárias para comprovar suporte do provider.

A UNI-007 não alterou a duração do lock SQLite. Ela tornou finito o trabalho de leitura então feito sob a reserva de escrita e comprovou que uma fonte interrompida preserva sua última observação. O cancelamento automático por prazo é restrito a consultas declaradas como leitura; não é a política de execução de transações mutáveis.

**Concorrência do scan — UNI-008.** O scan reserva uma geração monotônica em uma transação curta e executa as consultas dos providers fora da reserva de escrita SQLite. Cada fonte é publicada em uma transação curta própria: antes de substituir as linhas, o banco compara a geração já commitada da fonte e rejeita uma observação cuja geração seja anterior ou igual a uma publicação mais nova. O resultado rejeitado é reportado como `scan_superseded`; ele não sobrescreve a observação recente. A atomicidade garantida é por fonte, não entre providers. Falha de uma fonte não publica snapshot incompleto e falha durante a publicação faz rollback daquela fonte. Leitores observam o último snapshot commitado; migrações e escritores continuam serializados por SQLite. O teste determinístico cobre dois scans terminando em ordem inversa, falha de publicação e reabertura após interrupção.

## Planejamento tipado e execução — UNI-013

O IPC de sessão segue [docs/IPC_DBUS.md](docs/IPC_DBUS.md): métodos tipados/versionados, limites explícitos, identidade do barramento e idempotência; não há endpoint de shell ou caminho arbitrário. O planejamento Pacman segue [docs/PACMAN_PLANNING.md](docs/PACMAN_PLANNING.md): catálogo disponível é separado do inventário instalado, atualização da base é transação completa e AUR permanece fora do provider. O journal/fila de operações segue [docs/OPERATION_JOURNAL.md](docs/OPERATION_JOURNAL.md): operações persistidas têm idempotência, domínio de lock, estados recuperáveis e cancelamento por fase. O substrato nunca remove locks nativos. UNI-020 implementa lifecycle Pacman conforme [docs/PACMAN_LIFECYCLE.md](docs/PACMAN_LIFECYCLE.md); os demais providers continuam sem execução.

O núcleo define planos tipados conforme [docs/OPERATION_PLANS.md](docs/OPERATION_PLANS.md): alvo exato, efeitos, pré-condições, validade, fingerprints e confirmação vinculada. Planejamento é puro e não modifica instalações. O trait atual de provider ainda contém descoberta e declaração de capabilities. A execução Pacman de UNI-020 fica no serviço privilegiado e usa funções nativas específicas; não é uma interface genérica de lifecycle nem habilita outros providers.

| Contrato proposto | Conteúdo mínimo e finalidade |
| --- | --- |
| Intenção | Tipo de operação, alvo solicitado, escopo e preferências explícitas. Não contém shell, flags arbitrárias nem comandos fornecidos pelo catálogo. |
| Alvo | Provider, escopo, identificador/localizador nativo e instância da instalação. Conforme o backend, inclui ref, arquitetura, branch, origem, instalação Flatpak e UID proprietário. O ID AppStream agrupa aplicativos e não substitui esse endereço. |
| Plano | ID opaco, versão do contrato, ações com IDs estáveis, pré-condições, impacto em dependências e dados, origem dos artefatos, necessidade de autorização, limites de cancelamento e recuperação. |
| Validade | Momento de criação, expiração, versão/configuração do provider e referências verificáveis ao estado consultado, repositórios e artefatos selecionados. |
| Resultado | ID da operação, estados e eventos, ações concluídas/falhas/pendentes, condição observada após execução e próximos passos suportados. |

O provider produz o plano usando o gerenciador nativo. O Unify não implementa outro resolvedor de dependências. A interface apresenta as mudanças efetivas, inclusive dependências, substituições e escopo de sistema. A confirmação do usuário é vinculada ao conteúdo do plano, não somente ao nome do aplicativo.

Antes de executar, o executor valida o chamador, expiração, capacidade, origem e estado atual do alvo. Após adquirir a coordenação necessária e dentro da garantia de exclusão que a interface nativa permitir, revalida as pré-condições. Mudança no plano ou no impacto invalida a confirmação anterior e exige novo plano e confirmação. A autorização Polkit continua sujeita à política e ao chamador reais; um ID de plano não é uma credencial reutilizável.

Planos devem expor limitações de simulação. Uma estimativa não pode ser anunciada como transação exata quando o backend pode resolver algo diferente no momento da execução. Se a interface escolhida não permitir satisfazer uma pré-condição de segurança, a ação permanece indisponível até existir uma implementação que a cumpra.

## Fila, journal e recuperação — UNI-014, UNI-017 e UNI-018

O inventário SQLite conserva observações. Um journal de operações separado registra intenção, plano aprovado, chamador, ações, transições e evidências de execução. O estado de sistema fica sob controle do serviço; o estado de usuário permanece privado ao UID correspondente. O serviço não aceita o banco do usuário como prova de posse, autorização ou resultado.

Estados conceituais: **planejada**, **aguardando autorização**, **em fila**, **executando**, **reconciliando**, **concluída**, **falhou**, **cancelada antes de executar** e **resultado desconhecido**. Uma queda entre o commit nativo e a gravação do resultado pode deixar o journal em estado desconhecido. Nesse caso, uma nova consulta ao gerenciador deve reconciliar o estado; repetir automaticamente a escrita pode duplicar ou alterar uma operação já concluída.

IDs de operação e chaves de idempotência impedem submissões duplicadas dentro de um escopo e chamador definidos. Eles não substituem a leitura do estado real. O journal deve suportar reinício do serviço, reconexão do cliente e consulta de progresso sem depender da vida da janela.

O Unify coordena sua fila, mas respeita os locks do gerenciador nativo e outras ferramentas do sistema. Não remove arquivos de lock arbitrariamente e não trata um lock antigo aparente como prova de que seu proprietário morreu. A política de espera e falha deve ser limitada, visível e específica do backend.

Cancelamento tem semântica por fase. Uma ação ainda na fila pode ser retirada. Uma etapa de download pode oferecer cancelamento se o backend o suportar. Uma transação nativa em commit só pode ser cancelada por um mecanismo e ponto seguro documentados pelo backend. Fechar a GUI ou vencer um prazo de apresentação não autoriza matar o processo, remover locks ou prometer rollback. O executor de consultas da UNI-007 não deve ser aplicado indiscriminadamente a essas escritas.

Não há atomicidade global entre providers. Um conjunto de atualizações pode terminar parcialmente. A resposta deve identificar o que mudou e preservar a possibilidade de continuar ou reconciliar. Compensação e rollback só aparecem como capabilities quando o provider define seu alcance e tem prova de recuperação.

## IPC e autorização — UNI-015 e UNI-016

Definir uma interface D-Bus versionada, com mensagens tipadas, limites de tamanho, erros estáveis e negociação explícita de capacidades. Separar consulta/planejamento, submissão de operação, acompanhamento e pedido de cancelamento. Métodos privilegiados não recebem comandos, flags livres, caminhos de banco privados nem variáveis de ambiente a executar.

O serviço resolve a identidade do chamador por credenciais fornecidas pelo barramento, revalida o processo nativo correspondente e aplica autorização Polkit à ação e ao escopo antes de enfileirar operações de sistema. UID informado no payload nunca prevalece sobre a identidade autenticada. Autorizar a manutenção de um aplicativo de usuário não concede acesso a outros usuários nem à instalação de sistema. A confirmação do impacto e a autorização de privilégios são controles distintos.

Testes em VM com D-Bus e Polkit reais devem cobrir autorização concedida, negada, cancelada e expirada; chamador desconectado; usuário diferente; plano alterado; mensagens inválidas; reinício durante operação e indisponibilidade do agente de autenticação. O serviço deve falhar de maneira compreensível sem instruir o usuário a iniciar a GUI como root. A unidade systemd define estado protegido, reinício, logs e limites; ao introduzir lifecycle, os acessos devem ser abertos somente no mínimo exigido pelo provider. Reinício do serviço não pode assumir sucesso: execuções interrompidas permanecem desconhecidas até reconciliação nativa.

## Semântica dos providers prioritários

### Pacman — UNI-019 e UNI-020

Busca de catálogo e informação de pacotes disponíveis são capacidades diferentes da busca no inventário atual. Origem, versão, arquitetura, dependências e resolução são fornecidas pelo Pacman ou por sua interface nativa escolhida e registrada em decisão técnica.

No Link-OS, a atualização da base Arch corresponde a uma atualização completa do sistema. O Unify não oferece uma sequência que sincroniza bancos novos e depois apresenta uma atualização parcial como operação suportada. Instalações, remoções e atualizações mostram o plano confirmado e respeitam assinaturas, configuração de repositórios e locks do Pacman. A implementação UNI-020 revalida versão/presença nativa antes do despacho, executa transação completa para update e reconcilia o resultado por nova consulta. Hooks e falhas de instalação não recebem promessa genérica de rollback; resultado parcial ou desconhecido permanece visível.

AUR fica fora das operações habilitadas até ter escopo, modelo de confiança, processo de build e critérios de validação próprios. Um pacote estrangeiro encontrado no inventário não implica suporte a sua reconstrução ou atualização.

### Flatpak — UNI-021

UNI-021 implementa refs completas `app/<id>/<arquitetura>/<branch>`, remote/origin, arquitetura, branch e escopo `user`/`system` como endereço executável. Alvos `user` carregam `owner_uid`; o serviço exige que esse UID seja o UID real do chamador e executa a consulta/transação como aquele usuário. Instalações nomeadas não são capability nesta fatia e nunca são escolhidas silenciosamente.

Instalação, atualização e remoção delegam ao Flatpak, incluindo resolução de runtimes e dependências. Alterar ou adicionar remotos é mudança explícita de configuração e confiança fora do lifecycle implícito. O plano conserva o remote escolhido, usa metadados Flatpak para expor permissões e, em atualização, o delta de permissões antes da confirmação. Remoção não usa `--delete-data` e preserva dados do usuário por padrão; exclusão de dados exige ação separada ainda não implementada. Detalhes operacionais e limites estão em [docs/FLATPAK_LIFECYCLE.md](docs/FLATPAK_LIFECYCLE.md).

### Outras distribuições e importações — UNI-025

APT, DNF, Zypper e Snap preservam seus modelos nativos; detecção ou parser validado não habilita escrita. Sistemas imutáveis, rpm-ostree e bootc não recebem ações de gerenciadores mutáveis só porque ferramentas compatíveis estão instaladas. A compatibilidade de escrita nativa é conservadora: variantes rpm-ostree/bootc declaradas ou o marcador `/run/ostree-booted` classificam a base como bloqueada/imutável; Fedora sem variante positiva de mutabilidade fica desconhecida, e sistemas derivados não ganham mutabilidade por ID_LIKE. O provider nativo correspondente publica `write_operations_note` quando o modelo está bloqueado ou desconhecido. Enquanto não existir um contrato específico validado, as capacidades incompatíveis ficam indisponíveis com motivo.

Importar um arquivo de pacote exige identificar formato, arquitetura, provider, origem e alcance da operação. Inspecionar metadados não deve executar scripts do pacote. A instalação, quando suportada, passa pelo gerenciador nativo e sua autorização; não extrair conteúdo diretamente sobre o sistema para simular uma instalação. Arquivos genéricos ou formatos desconhecidos não ganham um instalador implícito.

## Registro declarativo e confiança — UNI-022 e UNI-023

O registro usa esquema versionado definido em [docs/SOURCE_REGISTRY.md](docs/SOURCE_REGISTRY.md) com identidade, origens autorizadas, formato, arquitetura, compatibilidade, versões e verificadores. Não contém shell, comandos pós-instalação arbitrários nem templates de argumentos privilegiados. Cada referência aponta a uma operação suportada por um provider.

A política de confiança deve definir raízes e chaves aceitas, escopo das assinaturas, rotação, revogação, expiração e proteção contra reintrodução de metadados antigos. Um checksum confere bytes; sua autenticidade depende da origem confiável do valor. Assinatura de metadados, assinatura de artefato, identidade AppStream e posse da instalação são evidências diferentes e devem permanecer separadas no modelo.

Downloads e redirecionamentos devem respeitar a política de origens, HTTPS e limites de conteúdo. Metadados vencidos, revogados ou não verificáveis bloqueiam as novas operações que dependem deles, mantendo o inventário legível e um motivo explícito. Cache e funcionamento offline precisam de validade documentada; indisponibilidade da rede não autoriza ignorar expiração ou assinatura.

## AppImages gerenciadas — UNI-026 e UNI-027

UNI-026 implementa importação/remoção user com digest SHA-256 como identidade operacional, `ownership.json`, launcher marcado e helper sem execução do artifact; o contrato concreto está em [docs/APPIMAGE_LIFECYCLE.md](docs/APPIMAGE_LIFECYCLE.md). Atualização permanece em UNI-027.

Preservar a descoberta passiva existente. Um arquivo encontrado permanece externo até uma importação explícita produzir um registro de gestão verificável. O manifesto de posse deve distinguir raiz gerenciada, UID, caminho/localizador exato, versão, digest, origem e lançadores criados pelo Unify. Uma correspondência AppStream ou um nome de arquivo não comprova posse.

A importação valida tipo, formato, tamanho, arquitetura e política de integridade/procedência sem executar a AppImage. Usar o localizador que conserva os bytes originais do caminho; o caminho UTF-8 de exibição não é uma autoridade para operações em arquivos. Symlinks, travessia de caminhos, arquivos especiais, mudanças concorrentes e substituição do arquivo após inspeção precisam de testes próprios.

Atualizações usam staging em localização controlada, verificação antes de ativar e troca atômica somente quando as condições do sistema de arquivos a garantirem. Journal, sincronização dos arquivos/diretórios e reconciliação devem permitir determinar qual versão foi ativada depois de uma interrupção. Se versões antigas forem mantidas para rollback, a política de retenção e o alcance da restauração devem ser explícitos; dados pessoais não são revertidos implicitamente.

Remover uma AppImage gerenciada afeta apenas os arquivos e lançadores cuja posse foi comprovada, com a seleção aprovada. Arquivos descobertos, modificados externamente ou de outro UID exigem reconciliação; não usar correspondência de nome para eliminá-los.

## Diagnóstico, CLI e GUI — UNI-028 a UNI-030

O `doctor` atual verifica apenas o SQLite. Diagnóstico e reparo de instalações serão capacidades próprias por provider, com ações tipadas, impacto, autorização e verificação posterior. Não há comando universal de reparo que remova arquivos ou reconstrua estado sem evidência do gerenciador.

A CLI deve disponibilizar cada operação somente depois de seu contrato funcionar. A GUI Rust com GTK4/libadwaita usa esses mesmos contratos, permanece sem elevação e mostra origem, escopo, estado observado e consequências da seleção. Ações indisponíveis têm motivo; nenhuma tela simula sucesso de uma operação ainda não implementada.

Desconexão da GUI preserva operações em andamento e permite reconexão por ID. O progresso diferencia etapas reais de uma percentagem estimada, e resultados parciais não são apresentados como sucesso completo. A revisão de segurança UNI-044 e a matriz de falhas UNI-018 precisam exercitar o caminho real da seleção até a reconciliação final antes de liberar operações para o perfil Link-OS.
