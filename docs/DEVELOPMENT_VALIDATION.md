# Validação do fluxo de desenvolvimento

Data: 2026-12-03. Escopo: documentação, catálogo, sincronização de issues e
regras de prontidão. Esta entrega não altera o código Rust e não executa
operações de aplicativos, serviços privilegiados ou a ISO Link-OS.

## Verificação local executada

| Verificação | Resultado |
| --- | --- |
| `python3 scripts/project.py check` | 47 tarefas, nove marcos, 24 requisitos e 12 gates com referências e dependências válidas. |
| `python3 -m unittest discover -s tests/project -v` | 18 testes passaram. |
| `python3 scripts/project.py render` | Backlog gerado a partir do catálogo. |
| `python3 scripts/project.py status` | Sem estado remoto consultado, nenhum item é presumido concluído; Link-OS 0/8 gates e v1 0/11 gates. |
| Links relativos e requisitos do PRD | Arquivos existentes e 24 IDs coerentes com o catálogo. |
| YAMLs em `.github/` | Parsing local passou. Execução efetiva do workflow depende do GitHub Actions. |
| `git diff --check` | Passou. |

Os testes da automação verificam ciclos, dependências desconhecidas,
idempotência da sincronização e preservação de alterações humanas. Também
verificam que issues fechadas sem evidência não aprovam gates, que dependências
transitivas precisam estar comprovadas e que a aprovação se refere ao commit e
ao hash da candidata exata. O perfil Link-OS exige ainda a composição downstream
e o hash da ISO.

Um teste detectou que a seleção da próxima tarefa verificava apenas a
dependência direta. A correção passou a verificar toda a cadeia, preservando o
teste de regressão. Nenhum desses testes demonstra operações de runtime do
Unify.

## Verificação remota

O fluxo foi publicado no commit
[`c6159e2`](https://github.com/Personed/Unify/commit/c6159e2f544e16d37a07bdaad0e8f558842db335).
O [run 47210743887](https://github.com/Personed/Unify/actions/runs/47210743887)
concluiu `validate`, `sync` e `report` com sucesso. A consulta posterior ao
GitHub confirmou 47 issues com IDs únicos e nove marcos M0–M8. A licença foi
registrada como bloqueio explícito em UNI-003.

O [run do backend 47210743801](https://github.com/Personed/Unify/actions/runs/47210743801)
também passou nos cinco jobs: Ubuntu, Debian, Fedora, Arch e openSUSE. Esse
workflow permanece separado e não amplia o escopo dos testes existentes.
A CI verde da baseline
[661f3eb](https://github.com/Personed/Unify/actions/runs/47041897502) comprova
somente o escopo de inventário documentado.

As evidências formais das tarefas de documentação e fluxo ficam em
[`project/evidence.json`](../project/evidence.json). Nenhuma candidata de produto
ou aprovação de gate foi criada por esta entrega.
