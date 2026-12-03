# Unify

## Limites do projeto

- Use Rust. Preserve o workspace modular e a direção das dependências em [ARCHITECTURE.md](ARCHITECTURE.md).
- Use os gerenciadores nativos como fonte de verdade. Mantenha o scanner sem elevação e execute os comandos de leitura com caminho absoluto e argumentos explícitos.
- Uma identidade AppStream descreve um aplicativo. Enderece uma instalação por provider, escopo e identificador nativo. Preserve a origem da evidência.
- A descoberta de AppImages é passiva. Dados do usuário e aplicativos ficam preservados.
- Operações destrutivas futuras exigem evidência verificável e autorização. Preserve dados do usuário por padrão e use transações nativas quando disponíveis.
- A fase atual é a validação do backend. A interface gráfica fica condicionada a essa validação.

## Verificação

Rode `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings` e `cargo test --locked --workspace`. Para mudanças em providers, valide o smoke test com o gerenciador real na distribuição correspondente. Registre os comandos, as plataformas verificadas e os limites da evidência antes de declarar um marco concluído.
