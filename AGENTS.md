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

## Continuidade por issues

- Use [docs/DEVELOPMENT_FLOW.md](docs/DEVELOPMENT_FLOW.md) e [docs/CODEX_PROMPT.md](docs/CODEX_PROMPT.md). Inspecione a revisão, o trabalho local e as issues antes de escolher uma tarefa desbloqueada.
- Preserve IDs `UNI-XXX`, requisitos `UR-XXX`, dependências e critérios do catálogo `project/tasks.json`. GitHub Issues mantém o estado operacional; `project/issues.json` mantém somente os vínculos.
- Registre provas em `project/evidence.json`. Issue fechada não aprova gate. Os perfis Link-OS e v1 têm aceites distintos e vinculados à candidata exata.
- Para mudanças apenas na documentação/automação do projeto, execute `python3 scripts/project.py check`, `python3 -m unittest discover -s tests/project -v`, `python3 -m unittest discover -s tests/failure_harness -v`, `python3 scripts/project.py render` e verifique links/diff. As verificações Rust continuam obrigatórias quando código, dependências ou comportamento do aplicativo forem afetados.
- A automação de manutenção usa Python 3 da biblioteca padrão e não é dependência de execução do aplicativo Rust. Sua sincronização planeja por padrão e só escreve com `--apply` em contexto autorizado.
- Preserve o plano histórico em `docs/superpowers/plans/`; os novos marcos operacionais estão no roadmap e nas issues. Licença segue uma decisão do mantenedor em UNI-003.
