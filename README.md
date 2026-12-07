# Unify

Inventário local e gerenciamento de aplicativos no Linux. O Unify reúne pacotes nativos, Flatpaks e AppImages em um banco SQLite. Use a CLI ou a interface GTK4 para consultar o inventário. As operações de instalação, atualização e remoção passam por um plano explícito, pelo serviço do sistema e pela autorização Polkit.

[Primeiros passos](#primeiros-passos) · [Provedores](#provedores) · [Interface gráfica](#interface-gráfica) · [Documentação](#documentação)

## Primeiros passos

Execute como usuário comum. O build da CLI requer Linux, Rust 1.85.1 ou posterior e um compilador C para o SQLite incluído.

```sh
cargo build --locked -p unify-cli
target/debug/unify scan
target/debug/unify list
target/debug/unify search editor
target/debug/unify providers
target/debug/unify doctor
```

Use `unify info ID` com um identificador mostrado em `list`. O inventário fica em `$XDG_STATE_HOME/unify/inventory.sqlite3` ou `~/.local/state/unify/inventory.sqlite3`. Use `--db` para selecionar outro banco e `--json` para consumir a saída pelo [contrato JSON versionado](docs/JSON_CONTRACT.md).

`unify doctor` verifica a integridade do SQLite e informa a versão do esquema. `unify diagnose` separa problemas de inventário, instalação do provedor, fonte e serviço. Consulte a [matriz de reparo](docs/PROVIDER_REPAIR_MATRIX.md) para os limites de cada operação.

## Provedores

O inventário consulta os gerenciadores nativos disponíveis, além de descobrir AppImages e lançadores XDG. A execução de operações pela CLI depende do escopo, da plataforma validada e das capacidades observadas pelo serviço.

| Provedor | Escopo das operações validadas pela CLI |
| --- | --- |
| [APT](docs/APT_LIFECYCLE.md) | Sistema, nas instalações tradicionais de Ubuntu e Debian documentadas. |
| [Pacman](docs/PACMAN_LIFECYCLE.md) | Sistema, em Arch Linux tradicional. |
| [DNF](docs/DNF_LIFECYCLE.md) | Sistema, no Fedora tradicional documentado. |
| [Zypper](docs/ZYPPER_LIFECYCLE.md) | Sistema, no openSUSE Leap 16.0 tradicional. |
| [Snap](docs/SNAP_LIFECYCLE.md) | Sistema, no Ubuntu tradicional documentado, com canal explícito. |
| [Flatpak](docs/FLATPAK_LIFECYCLE.md) | Usuário e sistema. |
| [AppImage](docs/APPIMAGE_LIFECYCLE.md) | Usuário, para AppImages gerenciadas pelo Unify. |

Consulte `unify providers` para o estado e as capacidades do ambiente atual. A [CLI de gerenciamento](docs/CLI_MANAGEMENT.md) explica como consultar fontes, revisar o plano, confirmar a operação e acompanhar o resultado pelo IPC.

## Interface gráfica

A [interface GTK4/libadwaita](docs/GUI.md) já oferece catálogo, inventário, revisão de planos, progresso e histórico. A evidência de ponta a ponta cobre Pacman em uma VM Arch x86_64 com Wayland. A [integração com o Link-OS](docs/LINK_OS_INTEGRATION.md) e a [versão 1.0 multidistribuição](docs/RELEASE_CHECKLIST.md) seguem critérios de aceitação próprios.

## Como o inventário identifica aplicativos

A busca de AppImages examina o primeiro nível de `~/Applications`, `~/Downloads` e `~/.local/bin` por padrão. Use `--appimage-dir` para mudar os diretórios. O scanner verifica a assinatura ELF/AppImage sem executar nem montar os arquivos. Use `--appstream` para acrescentar catálogos locais.

Os lançadores `.desktop` nas pastas XDG são evidências de descoberta. A identidade AppStream exige um vínculo exato e único, ou um mapeamento explícito. A saída JSON informa a origem do vínculo em `unverified`, `provider_reported`, `catalog_matched` ou `explicit_mapping`. Consulte [descoberta manual](docs/MANUAL_DISCOVERY.md) e o [contrato JSON](docs/JSON_CONTRACT.md).

### Manifesto de identidade

Todos os mapeamentos vinculam um provedor e um escopo a um `native_id` exato. Obtenha esse valor com `unify info --json`. Um AppImage usa o caminho absoluto observado com codificação de percentuais para bytes fora do conjunto ASCII seguro.

```toml
[[mapping]]
provider = "appimage"
scope = "user"
native_id = "/home/ana/Applications/Editor.AppImage"
appstream_id = "org.example.Editor"
```

```sh
target/debug/unify scan --manifest identity.toml
target/debug/unify info appstream:org.example.Editor
```

Passe os mesmos catálogos e manifestos explícitos nas próximas varreduras para reaplicar seus vínculos. Quando falta evidência ou o catálogo atribui mais de um componente a um pacote, a instalação recebe um ID local com prefixo `native:`. As consultas nativas de leitura têm prazo de 20 segundos, stdout de até 16 MiB, stderr de até 1 MiB, ambiente controlado e encerramento da árvore de processos da consulta. Uma falha, timeout ou excesso de saída mantém o último snapshot da fonte e faz o scan terminar com código 1. O relatório JSON indica `updated`, `unavailable` ou `failed`, erro estruturado por fonte e o timestamp do último sucesso. `list` e `info` leem o inventário salvo.

## Documentação

| Assunto | Referência |
| --- | --- |
| Produto e arquitetura | [PRD](PRD.md), [SDD](SDD.md) e [arquitetura](ARCHITECTURE.md) |
| Desempenho | [Metodologia e medições](docs/PERFORMANCE_BASELINE.md) |
| Desenvolvimento | [Contribuição](CONTRIBUTING.md) e [fluxo de trabalho](docs/DEVELOPMENT_FLOW.md) |
| Evolução | [Roadmap](ROADMAP.md), [backlog](docs/BACKLOG.md) e [issues](https://github.com/Personed/Unify/issues) |
| Segurança | [Política de segurança](SECURITY.md) |
| Integração e release | [Link-OS](docs/LINK_OS_INTEGRATION.md), [marcos](https://github.com/Personed/Unify/milestones) e [critérios de release](docs/RELEASE_CHECKLIST.md) |
