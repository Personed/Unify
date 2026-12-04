# Segurança do Unify

Este documento separa proteções já implementadas no inventário de requisitos para operações futuras. Os requisitos futuros não constituem uma auditoria concluída nem habilitam capabilities. A revisão de segurança rastreada por UNI-044 deve vincular cada conclusão ao código, à versão e às evidências da execução real.

## Fronteiras da primeira fase

- A CLI exige um usuário comum com UID e GID reais e efetivos iguais. O processo escreve no inventário do usuário. As consultas aos gerenciadores são de leitura.
- Comandos nativos de inventário usam executáveis absolutos em `/usr/bin`, argumentos fixos, locale `C`, stdin fechado e um executor comum com ambiente controlado, prazo e limites de saída. Nomes de pacotes, catálogos e caminhos encontrados são dados.
- O scanner de AppImages lê 11 bytes de arquivos regulares. Ignora symlinks na entrada, abre com `O_NOFOLLOW` e `O_NONBLOCK`, e valida o tipo após a abertura. Ele não executa, monta, extrai ou modifica o arquivo.
- O scanner de lançadores abre diretórios e arquivos `.desktop` com descritores e `O_NOFOLLOW`, ignora arquivos especiais e limita cada arquivo a 1 MiB, cada árvore raiz a 4.096 diretórios, 100.000 itens, 20.000 lançadores e 64 MiB lidos. `Exec` e `TryExec` são apenas campos de texto e nunca são executados ou resolvidos. Um lançador é evidência de presença de metadados, não prova de posse ou de instalação do aplicativo.
- Um lançador só recebe identidade AppStream quando um catálogo associa seu desktop-file ID exato a um único componente por `launchable type="desktop-id"`. Ausência ou ambiguidade preserva a identidade local; nomes semelhantes não são usados para fundir registros.
- A confiança da identidade é persistida junto da evidência por instalação e classifica apenas como o vínculo foi obtido: `unverified`, `provider_reported`, `catalog_matched` ou `explicit_mapping`. A classe não valida assinatura, procedência do catálogo ou autenticidade do fornecedor e não autoriza operações de escrita ou remoção.
- Catálogos podem conter dados incorretos. DTD está desabilitada no XML e o tamanho descompactado é limitado. A saída de texto escapa caracteres de controle. IDs automáticos servem ao inventário.
- O SQLite usa arquivo privado do usuário, rejeita links simbólicos no arquivo final, valida proprietário e permissões e desabilita `trusted_schema`. Mantenha o banco em um diretório sob controle do usuário. O inventário pode conter nomes de software e caminhos pessoais.
- Os providers desta fase têm somente a capability de inventário. Instalação, atualização, manutenção e remoção ainda não têm métodos expostos.

## Critérios para operações futuras

O processo de inventário permanecerá sem elevação. Operações que exigirem poderes de sistema passarão por um componente de autorização separado, com IPC tipado, validação de origem e de instalação nativa, revalidação após aquisição dos locks e registro de decisões. Pacotes e AppImages só poderão ser removidos por uma evidência verificável de posse e uma seleção explícita. Dados do usuário serão preservados por padrão. Uma ação futura que os afete terá consentimento específico e critérios de recuperação. A execução deverá usar a transação da ferramenta nativa quando ela existir.

### Evidências que não são intercambiáveis

| Evidência | O que pode estabelecer | O que não autoriza por si só |
| --- | --- | --- |
| ID AppStream, manifesto ou classe de identidade | Correspondência entre registros de um aplicativo lógico | Remoção de arquivo, confiança no fornecedor ou operação de sistema |
| Digest | Igualdade dos bytes com um valor esperado | Autenticidade de um valor obtido de uma fonte não confiável |
| Assinatura verificada | Autenticidade segundo a chave, escopo e política aceitos | Compatibilidade, inocuidade do software ou posse da instalação |
| Registro nativo ou manifesto de gestão protegido | Instância instalada e arquivos sob gestão, dentro do alcance comprovado | Consentimento do usuário ou poderes sobre outro escopo |
| Identidade D-Bus e autorização Polkit | Chamador autenticado e permissão para a ação específica | Aprovação de um plano diferente ou execução de argumentos arbitrários |

### Consultas limitadas e ordenação — UNI-007 e UNI-008

Os providers de comandos usam um executor comum exclusivo para consultas de leitura. Ele executa o alvo por caminho absoluto com argumentos estruturados, stdin fechado, ambiente controlado por uma lista explícita, prazo de 20 segundos, stdout limitado a 16 MiB e stderr limitado a 1 MiB. As duas saídas são drenadas em paralelo; exceder um limite interrompe a árvore da consulta e produz erro tipado. O supervisor `setsid` isola a consulta em um grupo de processos; um shell fixo interno apenas identifica o pid líder e executa o alvo sem interpretar dados externos. Término, timeout ou excesso encerram o grupo para não deixar descendentes mantendo pipes abertos. A consulta que falha ou excede um limite não publica um snapshot incompleto; saída truncada nunca é inventário completo.

A ordenação do scan é preservada por gerações monotônicas e rejeição de resultados obsoletos, não por uma reserva de escrita mantida durante as consultas. A publicação de cada fonte ocorre em transação curta e compara a geração já commitada antes de substituir o snapshot. Essa atomicidade é por fonte; não é uma transação global entre providers. Não reutilizar esse mecanismo para contornar locks nativos nem para matar transações mutáveis.

O encerramento da árvore limitada é exclusivo das consultas de inventário. Esses mecanismos não autorizam interromper transações mutáveis arbitrariamente. Timeouts de cliente, de apresentação ou de conexão não significam que um gerenciador em escrita pode ser morto com segurança.

### Planos e fronteira privilegiada — UNI-013, UNI-015 e UNI-016

- O plano vincula IDs de operação e ações ao alvo nativo completo, provider, escopo, instância/UID, origem, pré-condições e prazo de validade. Seleção baseada somente no nome ou ID do aplicativo é insuficiente.
- A execução confirma o estado e a capacidade atuais. Mudança de alvo, versão, origem, dependências, permissões ou impacto invalida a confirmação do plano anterior. O executor deve rejeitar planos expirados ou incompatíveis.
- O serviço determina o chamador pelas credenciais do barramento e o revalida como processo nativo (`GetConnectionUnixProcessID`, `/proc/<pid>/stat`, `start-time`). UID, usuário alvo, caminho e autorização alegados pelo payload não são autoridades; campos desconhecidos são rejeitados. Operações entre usuários e alterações de sistema exigem políticas explícitas.
- D-Bus usa tipos e versões definidos, limites de mensagens, erros estruturados e uma lista de operações permitidas. Não expõe shell, flags livres, templates de comandos, caminhos de executáveis ou ambiente arbitrário.
- Nomes, refs e caminhos recebidos são dados. A implementação valida a gramática do provider e impede que se tornem opções extras, comandos ou destinos fora da instalação selecionada.
- Polkit decide autorização da ação; a interface confirma consequências ao usuário. Um token de plano não substitui nenhum desses controles. O serviço calcula o fingerprint do plano no lado confiável, não mantém cache/token de aprovação e trata negação, desafio, agente ausente, cancelamento e falha como resultados distintos. Desconexão, expiração e cancelamento da autenticação precisam de resultados definidos.
- Scanner, CLI e GUI permanecem sem elevação. O usuário não deve precisar executar a interface como root para compensar uma falha de autorização ou de integração do serviço.

### Locks, journal e interrupção — UNI-014, UNI-017 e UNI-018

O journal protegido do serviço registra pedidos, chamadores, planos e transições antes e depois dos pontos relevantes de execução. O journal de usuário fica limitado ao UID responsável. Bancos ou logs editáveis pelo cliente não comprovam que uma ação privilegiada foi autorizada ou concluída. Na recuperação do serviço, estados `dispatching`/`provider_started` viram `unknown`/`verifying` e exigem reconciliação nativa antes de nova escrita; desconexão do cliente não é autoridade para interromper uma transação.

Serializar operações próprias não substitui os locks nativos. O serviço deve respeitar operações iniciadas por Pacman, Flatpak ou outras ferramentas. Não apagar locks por idade aparente, nem alegar que a aquisição de um lock do Unify bloqueou clientes externos.

Cancelamento deve depender da fase: retirar uma ação em fila, cancelar uma etapa suportada pelo backend ou aguardar/reconciliar um commit em andamento. Durante uma transação mutável, somente um mecanismo seguro e documentado do provider pode interromper a operação. A GUI pode fechar sem destruir a fila nem mudar o resultado para cancelado.

Depois de falha de processo, reinício ou perda da resposta, o resultado pode ser desconhecido. Reconciliar com o gerenciador antes de repetir a escrita. Não reconstruir sucesso a partir de logs incompletos nem prometer rollback por causa de uma transação SQLite. Resultados parciais entre providers devem permanecer visíveis.

### Registro, download e importação — UNI-022, UNI-023 e UNI-025

O registro de fontes é declarativo e versionado. Conteúdo de catálogo nunca concede execução arbitrária. A política deve definir raízes de confiança, chaves permitidas, rotação, revogação, validade e rejeição de metadados antigos. Uma assinatura fora do escopo aceito não é suficiente para liberar uma fonte.

Requisições, redirecionamentos e downloads respeitam a política de origens e HTTPS, com limites de tamanho. Conteúdo expirado, revogado, incompatível ou não verificável bloqueia a operação dependente dele e apresenta o motivo. Cache offline não elimina essas regras. Assinaturas de pacote e controles do gerenciador nativo devem ser preservados.

Importações inspecionam metadados sem executar scripts, AppImages ou comandos referenciados. Quando um formato exige extração, o provider precisa delimitar tamanho descompactado, quantidade de entradas, destinos, links e tipos de arquivos, e testar travessia e substituição de caminhos. Formato não suportado continua indisponível. Instalar pacotes nativos passa pelo gerenciador nativo e sua autorização.

### AppImages e dados pessoais — UNI-026 a UNI-028

Descoberta passiva não adota um arquivo. UNI-026 implementa importação explícita registrando posse e escopo em estado protegido do UID correspondente. O artifact nunca é executado pela descoberta, importação, verificação ou remoção; a cópia é endereçada por SHA-256, aberta com `O_NOFOLLOW`/`O_NONBLOCK`, copiada em staging e confirmada por nova leitura. Lançadores exigem marcadores de posse e divergências externas bloqueiam a remoção em vez de serem apagadas por nome. O endereço para operações conserva os bytes originais do caminho; o texto de exibição pode ser uma representação e não deve direcionar remoções.

UNI-027 implementa atualização gerenciada por digest SHA-256 fixo e origem arquivo local/HTTPS. O download usa `/usr/bin/curl` restrito a HTTPS, grava em staging e só ativa após nova leitura do digest e da arquitetura. Uma cópia verificada da versão anterior é retida no mesmo diretório gerenciado como backup interno; isso não é rollback público/automático. O launcher da linhagem é substituído por rename atômico individual, mas não há atomicidade global entre artifact, launcher e remoção da versão anterior. Symlink, alteração entre inspeção/uso, download divergente, rede indisponível, disco cheio, restart e estados parciais precisam permanecer visíveis; hard crash entre passos exige reconciliação, não apagamento por nome.

Remover software preserva dados pessoais por padrão. Exclusão de dados e reparo são ações separadas, com alvo, impacto e consentimento específicos. Uma AppImage encontrada, um lançador ou um diretório com nome parecido não basta para atribuir posse. A recuperação deve recusar alterações ambíguas em vez de apagar arquivos para obter um estado aparentemente limpo.

### Providers e sistemas suportados

Pacman conserva a autoridade sobre resolução, assinaturas, locks e atualização completa da base Arch. Não anunciar atualização parcial após sincronização de bancos como fluxo suportado. AUR permanece fora das operações habilitadas até ter contrato e validação próprios. APT/DNF/Zypper/Snap e sistemas imutáveis só recebem capacidades de escrita comprovadas no modelo correspondente. O IPC não aceita UID declarado pelo cliente nem comandos/caminhos arbitrários; a identidade inicial é o nome único do barramento e Polkit continua não qualificado. O journal de operações observa locks nativos sem removê-los e trata resultado perdido como desconhecido até nova consulta. A classificação de compatibilidade nativa usa evidência de deployment, não apenas o nome da distribuição: rpm-ostree/bootc declarado ou `/run/ostree-booted` bloqueia o caminho tradicional; evidência ambígua permanece desconhecida e igualmente não habilita escrita.

Flatpak distingue remoto, ref e instalação de usuário/sistema. Adicionar remotos ou alterar confiança é uma ação explícita. Um aplicativo em outro escopo não pode ser modificado porque compartilha o mesmo ID AppStream. Capability de rollback, reparo ou cancelamento só existe depois de o provider definir e provar sua garantia.

### Matriz de verificação antes de liberar escritas — UNI-018 e UNI-044

Os testes de parser e do inventário continuam necessários, mas devem ser complementados com a execução de operações em ambientes descartáveis com gerenciadores, D-Bus, Polkit e systemd reais. A matriz deve relacionar provider, operação, escopo, sistema/versão, revisão e evidência, cobrindo:

- Chamador autorizado, negado, desconectado, autenticação cancelada e tentativa de acessar outro UID/escopo.
- Plano expirado, alterado, duplicado ou baseado em estado que mudou antes da execução.
- Lock externo, operações simultâneas, fechamento do cliente e reinício do serviço.
- Rede indisponível, metadados vencidos/revogados, download incompleto, digest ou assinatura inválidos.
- Interrupção antes e depois de pontos de commit, disco cheio, resultado desconhecido e reconciliação sem repetir uma escrita indevidamente.
- Dados pessoais preservados, alvo exato removido e arquivos externos mantidos.

A liberação exige um caminho completo validado; ausência de prova mantém a capability indisponível. Logs e exportações de diagnóstico devem limitar saídas, escapar controles e omitir credenciais e caminhos pessoais desnecessários. A GUI deve apresentar o motivo de indisponibilidade e os passos de recuperação realmente suportados.

## Relato

Use o canal privado de vulnerabilidades do repositório se estiver habilitado. Inclua versão ou commit, distribuição, pré-condições, reprodução e impacto. Evite postar detalhes exploráveis ou caminhos pessoais em issues públicas.
