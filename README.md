# Unify

O Unify reúne em um inventário local as instalações de aplicativos Linux que hoje ficam espalhadas entre gerenciadores de pacotes, Flatpak e AppImages. A CLI continua sem elevação e somente lê o sistema/aplicativos; seu estado persistente é o inventário SQLite do usuário. Um serviço separado executa backends de escrita validados para APT, Pacman, Flatpak e AppImages gerenciadas. A CLI pública de gerenciamento planeja e submete operações por IPC com confirmação explícita, sem contornar serviço ou autorização.

## Executar

Requer Linux, Rust 1.85.1 ou posterior e um compilador C para o SQLite incluído. Execute como usuário comum.

```sh
cargo build --locked -p unify-cli
target/debug/unify scan
target/debug/unify list
target/debug/unify search editor
target/debug/unify providers
target/debug/unify doctor
target/debug/unify info 'ID exibido em list'
```

Use `--json` para saída estruturada e `--db /caminho/inventory.sqlite3` para escolher outro inventário. O padrão é `$XDG_STATE_HOME/unify/inventory.sqlite3` ou `~/.local/state/unify/inventory.sqlite3`. A saída JSON usa um envelope versionado (`unify.cli` versão 1), erros estruturados e códigos de saída documentados em [JSON_CONTRACT.md](docs/JSON_CONTRACT.md).

`unify providers` informa backend, disponibilidade observada e quais operações cada provider declara por provider/escopo. Um executável presente aparece como `unknown` até o backend ser exercido; isso não comprova serviço disponível. A CLI pública de lifecycle cobre APT system nas plataformas validadas de UNI-033, Pacman system, Flatpak user/system e AppImage gerenciada user conforme [CLI_MANAGEMENT.md](docs/CLI_MANAGEMENT.md); capabilities de escrita fora desses contratos permanecem indisponíveis. Em Ubuntu/Debian tradicionais validados, APT declara install/update/remove como `requires_authorization` após UNI-033. Em Arch tradicional, Pacman declara install/update/remove como `requires_authorization` após UNI-020. Flatpak user/system e AppImage gerenciada user também declaram operações lifecycle validadas por suas fatias, incluindo atualização AppImage digest-fixada após UNI-027; rollback público de AppImage permanece indisponível.

`unify doctor` executa `PRAGMA integrity_check` no inventário e informa versão do esquema, contagens e páginas SQLite. `unify diagnose` complementa esse diagnóstico sem elevação, separando instalação, fonte e serviço; reparos mutáveis são limitados à matriz documentada e exigem serviço/Polkit.

O scan consulta a base RPM usada pelo DNF no Fedora, a base dpkg usada pelo APT no Ubuntu, a base do Pacman no Arch, o Zypper no openSUSE, Snap quando o daemon responde e as instalações padrão de usuário e sistema do Flatpak, quando disponíveis. Os providers RPM, APT e Pacman também incluem pacotes instalados sem componente gráfico. Em sistemas Ubuntu/Debian, somente registros no estado `installed` entram no inventário.

Por padrão, a busca de AppImages examina o primeiro nível de `~/Applications`, `~/Downloads` e `~/.local/bin`. Passe um ou mais `--appimage-dir DIRETÓRIO` para substituir esse conjunto. A descoberta inspeciona a assinatura ELF/AppImage de arquivos regulares com extensão `.AppImage`, sem executar ou montar arquivos. O catálogo AppStream local fornece nomes e vínculos exatos de pacotes quando disponíveis. `--appstream` acrescenta catálogos XML ou DEP-11 YAML, incluindo gzip.

O scan também lê lançadores `.desktop` em `XDG_DATA_HOME/applications` e em cada `XDG_DATA_DIRS/applications`. Ele percorre diretórios sem seguir links simbólicos e nunca executa nem resolve `Exec` ou `TryExec`. O ID do lançador segue o caminho relativo a `applications`, com `/` convertido em `-`. A identidade AppStream só é vinculada quando um catálogo declara exatamente esse ID como `launchable type="desktop-id"` e há um único componente correspondente; IDs ausentes ou ambíguos permanecem locais. Um lançador é evidência de descoberta, não prova de instalação ou de posse, e não habilita instalação ou remoção.

`info --json` e `list --json` incluem a evidência e a classe de confiança de cada identidade. `unverified` indica identidade somente local, `provider_reported` uma identidade informada pelo provider, `catalog_matched` um vínculo exato no AppStream local e `explicit_mapping` um vínculo exato fornecido por manifesto. Essas classes descrevem a origem do vínculo; não atestam assinatura ou autenticidade do fornecedor.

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

- [Requisitos do produto](PRD.md)
- [Design do software](SDD.md)
- [Arquitetura](ARCHITECTURE.md)
- [Política de segurança](SECURITY.md)
- [Roadmap](ROADMAP.md)
- [Plano mestre v1.0](docs/MASTER_PLAN.md)
- [Contribuição](CONTRIBUTING.md)
- [Instruções para agentes](AGENTS.md)

## Desenvolvimento até a integração com Link-OS

O fluxo operacional está em [DEVELOPMENT_FLOW.md](docs/DEVELOPMENT_FLOW.md). O
[backlog](docs/BACKLOG.md) relaciona 47 tarefas a nove marcos e às
[issues do GitHub](https://github.com/Personed/Unify/issues). Cada tarefa possui
dependências, critérios de aceite e evidências esperadas.

Os [marcos do GitHub](https://github.com/Personed/Unify/milestones) agrupam as
entregas M0–M8. O relatório do workflow separa tarefas encerradas de gates
aprovados; as labels permitem filtrar prioridade, área, perfil e bloqueios.

- [Prompt padrão para o Codex](docs/CODEX_PROMPT.md)
- [Baseline auditada](docs/BASELINE.md)
- [Infraestrutura descartável e preflight](docs/INFRASTRUCTURE.md)
- [Contrato JSON da CLI](docs/JSON_CONTRACT.md)
- [CLI de gerenciamento](docs/CLI_MANAGEMENT.md)
- [Contrato de integração Link-OS](docs/LINK_OS_INTEGRATION.md)
- [Critérios de release](docs/RELEASE_CHECKLIST.md)
- [Workflow de acompanhamento](https://github.com/Personed/Unify/actions/workflows/project.yml)

Há dois perfis de aceitação: **candidata de integração Link-OS** e **v1.0
multidistribuição**. Tarefas fechadas não comprovam prontidão. Cada perfil exige
gates aprovados com revisão, ambiente, commit e artefato identificados. O estado
atual inclui inventário e backends APT/Pacman/Flatpak/AppImage validados somente nas plataformas documentadas; GUI, lifecycle DNF/Zypper/Snap e os perfis Link-OS/v1 ainda não estão completos.
