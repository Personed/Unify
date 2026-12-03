# Contribuição

## Ambiente e comandos

Use Linux, Rust 1.85.1 ou superior e um compilador C. Os testes usam inventários temporários e devem rodar como usuário comum.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p unify-cli
```

A matriz em `.github/workflows/ci.yml` provisiona ambientes descartáveis de Fedora, Ubuntu e Arch. Os testes de integração da CLI usam arquivos temporários, e o smoke test consulta os gerenciadores instalados no contêiner. A preparação do contêiner instala dependências. O build, os testes e o scanner rodam com um UID comum.

Ao adicionar um provider, mantenha o formato da consulta explícito. Registre a ferramenta, a origem do fixture e o comando que pode reproduzir sua estrutura. Inclua entrada vazia, erros e casos ambíguos. Migrations são incrementais. Exercite reabertura de banco, rollback e retenção após falha quando alterar a persistência.

Mantenha o `Cargo.lock` atualizado junto com qualquer mudança de dependência. Confira a licença e a proveniência antes de incorporar código ou dados de terceiros. A licença de distribuição do código original do Unify fica a cargo da manutenção do projeto.

Para reproduzir o job do Ubuntu com Docker a partir da raiz do repositório, execute:

```sh
docker run --rm -v "$PWD:/source:ro" ubuntu:24.04 bash /source/ci/container.sh ubuntu
```

Os pares equivalentes são `fedora:44` com `fedora` e `archlinux:base` com `arch`.
