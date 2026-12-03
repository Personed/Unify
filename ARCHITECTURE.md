# Arquitetura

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

O trait `Provider` informa sua `Source`, declara `Capabilities` e produz um snapshot completo de instalações para aquela fonte. O contrato declara descoberta, busca, informação, consulta de atualizações, instalação, atualização, remoção, diagnóstico, reparação, rollback e integridade. Os providers atuais expõem apenas descoberta. Cada outra capability é Unsupported até uma operação correspondente estar implementada e validada.

O scanner roda como usuário comum. Uma futura camada de escrita deve receber operações estruturadas e validadas, ter autorização separada e revalidar a instalação selecionada durante a execução. O provider nativo seguirá responsável pelo estado da instalação, pelos locks e pela transação que oferece. Uma transação SQLite do inventário cobre apenas observações locais. Cada provider documentará o alcance de seus commits e do rollback. Operações entre providers não terão garantias de atomicidade global.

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
