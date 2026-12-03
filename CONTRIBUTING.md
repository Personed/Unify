# Contribuição

## Ambiente e comandos

Use Linux, Rust 1.85.1 ou superior e um compilador C. Os testes usam inventários temporários e devem rodar como usuário comum.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p unify-cli
```

A matriz em `.github/workflows/ci.yml` provisiona ambientes descartáveis de Fedora, Ubuntu, Debian, Arch e openSUSE. Os testes de integração da CLI usam arquivos temporários, e o smoke test consulta os gerenciadores instalados no contêiner. A preparação do contêiner instala dependências. O build, os testes e o scanner rodam com um UID comum. O smoke de Flatpak instala uma fixture pelo comando Flatpak e a consulta pelo Unify; isso ainda não comprova gerenciamento de aplicativos pelo Unify.

Ao adicionar um provider, mantenha o formato da consulta explícito. Registre a ferramenta, a origem do fixture e o comando que pode reproduzir sua estrutura. Inclua entrada vazia, erros e casos ambíguos. Migrations são incrementais. Exercite reabertura de banco, rollback e retenção após falha quando alterar a persistência.

Mantenha o `Cargo.lock` atualizado junto com qualquer mudança de dependência. Confira a licença e a proveniência antes de incorporar código ou dados de terceiros. A licença de distribuição do código original do Unify fica a cargo da manutenção do projeto.

Para reproduzir o job do Ubuntu com Docker a partir da raiz do repositório, execute:

```sh
docker run --rm -v "$PWD:/source:ro" ubuntu:24.04 bash /source/ci/container.sh ubuntu
```

Os pares equivalentes são `fedora:44` com `fedora` e `archlinux:base` com `arch`.

## Fluxo de desenvolvimento

Escolha uma tarefa desbloqueada no [backlog](docs/BACKLOG.md), confira seus
critérios e siga [DEVELOPMENT_FLOW.md](docs/DEVELOPMENT_FLOW.md). Use um PR com
escopo verificável. Preserve alterações locais e decisões existentes; não
implemente simultaneamente todas as fases do roadmap.

Para a automação de projeto, Python 3 e sua biblioteca padrão são suficientes:

```sh
python3 scripts/project.py check
python3 -m unittest discover -s tests/project -v
python3 scripts/project.py render
python3 scripts/project.py status --github
```

`sync --dry-run` consulta o GitHub e apresenta as criações necessárias.
`sync --apply` escreve apenas quando autorizado e requer token com permissão de
issues. O workflow faz essa aplicação somente a partir da branch confiável
`main`; PRs recebem apenas verificações. A sincronização preserva issues
existentes, inclusive texto, labels, estado e anotações humanas. Mudanças nos
critérios de uma issue existente devem ser revisadas e aplicadas explicitamente
ao catálogo e à issue, mantendo seus IDs.

Fechar uma tarefa e aprovar um gate são decisões distintas. Consulte o
[checklist de release](docs/RELEASE_CHECKLIST.md) e a
[integração Link-OS](docs/LINK_OS_INTEGRATION.md) antes de anunciar prontidão.
