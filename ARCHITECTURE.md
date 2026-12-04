# Arquitetura

## Implementação atual

Esta seção descreve o inventário existente na implementação atual. O desenho de evolução abaixo é uma especificação de trabalho, não uma declaração de funcionalidades entregues; a baseline histórica auditada permanece em [docs/BASELINE.md](docs/BASELINE.md).

```mermaid
flowchart TD
    CLI[unify-cli]
    Core[unify-core]
    Providers[unify-providers]
    Inventory[unify-inventory]
    SQLite[(SQLite privado)]
    Native[dpkg-query, RPM, Pacman, Flatpak]
    Images[Arquivos AppImage]
    Launchers[Entradas desktop XDG]
    Catalog[Metadados AppStream e manifestos]
    CLI --> Core
    CLI --> Providers
    CLI --> Inventory
    CLI --> Catalog
    Providers --> Core
    Inventory --> Core
    Inventory --> SQLite
    Providers --> Native
    Providers --> Images
    Providers --> Launchers
```

| Crate | Responsabilidade |
| --- | --- |
| `unify-core` | Tipos compartilhados, resolução de identidade e contrato `Provider`. |
| `unify-providers` | Detecção do host, consultas dos gerenciadores, leitura passiva de AppImages e descoberta limitada de lançadores XDG. |
| `unify-inventory` | Banco SQLite, migrations, snapshots, consultas por aplicativo e histórico da última leitura bem-sucedida de cada fonte. |
| `unify-cli` | Leitura de AppStream e manifestos, seleção de providers, coordenação do scan e apresentação. |

`unify-core` também conserva os tipos do envelope JSON versionado, erros públicos, disponibilidade e descrição de backend definidos em [docs/JSON_CONTRACT.md](docs/JSON_CONTRACT.md). O trait `Provider` informa sua `Source`, declara `Capabilities` e produz um snapshot completo de instalações para aquela fonte. O contrato declara descoberta, busca, informação, consulta de atualizações, instalação, atualização, remoção, diagnóstico, reparação, rollback e integridade. Os providers atuais expõem apenas descoberta. Cada outra capability é Unsupported até uma operação correspondente estar implementada e validada.

O scanner roda como usuário comum. Uma futura camada de escrita deve receber operações estruturadas e validadas, ter autorização separada e revalidar a instalação selecionada durante a execução. O provider nativo seguirá responsável pelo estado da instalação, pelos locks e pela transação que oferece. Uma transação SQLite do inventário cobre apenas observações locais. Cada provider documentará o alcance de seus commits e do rollback. Operações entre providers não terão garantias de atomicidade global.

## Evolução proposta para operações reais

O [SDD](SDD.md) especifica os contratos e os limites de cada fatia. O objetivo é preservar módulos Rust pequenos e dependências explícitas. Nomes de módulos ou crates novos só devem ser consolidados junto da implementação de um contrato real; este desenho não exige criar esqueletos sem comportamento.

```mermaid
flowchart TD
    CLI["CLI sem elevação"]
    UI["GUI GTK4/libadwaita"]
    Client["Cliente de operações tipadas"]
    User["Operações do usuário"]
    IPC["D-Bus versionado"]
    Service["Serviço de sistema"]
    Policy["Identidade e Polkit"]
    Native["Providers e gerenciadores nativos"]
    UserJournal["Journal privado do usuário"]
    SystemJournal["Journal protegido do serviço"]
    CLI --> Client
    UI --> Client
    Client --> User
    Client --> IPC
    IPC --> Service
    Service --> Policy
    Service --> Native
    User --> Native
    User --> UserJournal
    Service --> SystemJournal
```

| Componente proposto | Responsabilidade e dependências |
| --- | --- |
| Tipos de domínio | Alvos, planos, ações, capacidades, estados, erros e versões. Permanecem independentes da GUI e do transporte D-Bus. |
| Executor de consultas | Limites de tempo e saída para leitura, ambiente controlado e resultados estruturados. Não implementa a política de cancelamento de commits nativos. |
| Providers | Descoberta, catálogo, planejamento e execução das operações realmente suportadas. Delegam resolução, transações e locks aos gerenciadores responsáveis. |
| Coordenação de operações | Validade do plano, fila, idempotência, journal, eventos e reconciliação. A instância de usuário e a instância de sistema possuem estados e autoridades separados. |
| IPC e cliente | Protocolo versionado, transporte de pedidos estruturados e reconexão. Não transforma uma string recebida em um comando privilegiado. |
| Serviço de sistema | Identifica o chamador pelo barramento, aplica Polkit e política local, revalida o alvo e executa apenas ações permitidas no escopo de sistema. |
| Registro de fontes | Esquema declarativo, validação de confiança e compatibilidade. Fornece dados aos providers, sem autoridade para autorizar comandos arbitrários. |
| CLI e GUI | Apresentação de planos, seleção, confirmação e acompanhamento; ambas usam o mesmo comportamento de backend validado. |

### Limites de estado e autoridade

O inventário é uma visão observada, com timestamp e evidência. Mesmo íntegro, pode estar desatualizado e não concede autoridade para escrita. O planejamento consulta o provider; a execução revalida o estado real e a autorização. O ID AppStream identifica o aplicativo lógico. Uma operação usa o endereço completo da instalação, incluindo provider, escopo, localizador/ref e instância/UID pertinentes.

O journal registra decisões e execução; não substitui a base nativa. Após uma queda com resultado desconhecido, o serviço consulta o gerenciador para reconciliar a operação. Um rollback de SQLite não é um rollback de Pacman, Flatpak ou AppImage. Conjuntos de ações entre providers podem terminar parcialmente e precisam conservar esse resultado.

O scan usa gerações monotônicas e publicação curta por fonte. Consultas de providers ficam fora da transação SQLite; uma publicação é rejeitada quando a fonte já contém uma geração mais nova. Isso preserva a ordenação sem manter o lock de escrita durante consultas demoradas, mas não promete atomicidade entre fontes.

### Sequência de implementação

1. Com JSON, execução limitada de leitura e concorrência por gerações entregues (UNI-006 a UNI-008), preparar ambientes descartáveis e diagnóstico prévio (UNI-004) e fixar a matriz de suporte (UNI-005).
2. Com planos tipados definidos (UNI-013), implementar journal/fila (UNI-014) e transporte/autorização (UNI-015, UNI-016).
3. Validar o serviço e a matriz de falhas em ambientes com serviços reais (UNI-017, UNI-018).
4. Entregar fatias completas de Pacman e Flatpak, com catálogo, operações e provas de estado final (UNI-019 a UNI-021).
5. Completar registro de fontes, importações e AppImages gerenciadas (UNI-022, UNI-023, UNI-025 a UNI-027), mantendo descoberta e posse separadas.
6. Expor diagnóstico/reparo e CLI reais, então conectar GTK4/libadwaita aos contratos validados (UNI-028 a UNI-030). A revisão UNI-044 verifica as fronteiras antes da promoção do perfil.

Contratos independentes podem avançar em paralelo, mas uma capability mutável só é habilitada depois da autorização e dos testes do caminho correspondente. Os demais providers do objetivo multidistribuição continuam no backlog; detecção de uma distribuição não comprova seu ciclo de vida.

### Integração com o Link-OS

O Unify mantém backend, serviço, GUI, protocolos e migrações. O Link-OS fixa a revisão, empacota para Arch, entrega dependências e configurações, publica pelo repositório da distro e valida a integração com Hyprland/Caelestia. A atualização da cópia instalada por Pacman pertence ao Pacman; um atualizador interno não deve sobrescrever arquivos pertencentes ao pacote.

O perfil de integração precisa de evidências em VM para o pacote e as operações anunciadas. A primeira ISO da distro e a conclusão do Unify mantêm critérios próprios; uma aprovação de inventário não vale como aprovação de gestão de aplicativos. A disponibilidade de uma GUI depende da validação do backend, conforme [AGENTS.md](AGENTS.md).

## Referências técnicas

As referências orientaram as fronteiras e os formatos. A implementação é original e usa interfaces publicadas. A tabela aponta para os termos upstream. Confirme a licença do componente específico antes de incorporar qualquer código.

| Projeto | Referência adotada | Licença upstream |
| --- | --- | --- |
| Topgrade | Detecção de ferramentas e delegação para gerenciadores existentes | [GPL-3.0](https://github.com/topgrade-rs/topgrade/blob/main/LICENSE) |
| PackageKit | Contrato por backend e modelo de autorização para operações futuras | [GPL-2.0, consulte o componente](https://github.com/PackageKit/PackageKit/blob/main/COPYING) |
| AppStream | Identificador e vínculos publicados em metainfo e catálogos XML/DEP-11 | [LGPL-2.1, consulte o componente](https://github.com/ximion/appstream/blob/main/COPYING) |
| bauh | Inventário de múltiplas fontes e escopos de instalação | [Zlib](https://github.com/vinifmor/bauh/blob/master/LICENSE) |
| AM | Distinção entre AppImages gerenciadas e arquivos encontrados, e entre instalação local e de sistema | [GPL-3.0](https://github.com/ivan-hc/AM/blob/main/LICENSE) |
| AppImageUpdate | Metadados de atualização e deltas como referência para um provider futuro | [MIT](https://github.com/AppImageCommunity/AppImageUpdate/blob/main/LICENSE.txt) |

Consulte as especificações de [AppStream](https://www.freedesktop.org/software/appstream/docs/) e do [formato AppImage](https://docs.appimage.org/reference/specification.html).
