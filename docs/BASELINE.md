# Baseline do Unify para o fluxo de desenvolvimento

## Revisão inspecionada

| Campo | Valor observado |
| --- | --- |
| Repositório | [Personed/Unify](https://github.com/Personed/Unify) |
| Branch observada | `main` |
| Commit base | [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3) |
| Versão do workspace | `0.1.0`; versão declarada não equivale a release publicada |
| CI remota consultada | [Unify backend — run 47041897502](https://github.com/Personed/Unify/actions/runs/47041897502), concluída com sucesso nessa revisão |
| Matriz daquele workflow | Ubuntu, Debian 13, Fedora, Arch e openSUSE, conforme jobs e escopos existentes |
| Método desta revisão | Inspeção de código, documentos e resultados remotos existentes; nenhum novo teste de ciclo de vida, daemon ou GUI executado para estabelecer este baseline |

Fontes fixadas: [Cargo.toml](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/Cargo.toml), [README](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/README.md), [CI](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/.github/workflows/ci.yml), [compatibilidade](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/docs/COMPATIBILITY.md) e [validação histórica](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/docs/VALIDATION.md).

## Capacidades observadas

| Área | Implementação observada | Limite da evidência |
| --- | --- | --- |
| Organização | Crates `unify-core`, `unify-providers`, `unify-inventory` e `unify-cli` | Não há GUI ou serviço de ciclo de vida implementado no baseline. |
| CLI | `scan`, `list`, `info`, `search`, `providers` e `doctor`, com JSON | Busca e informação consultam inventário local; `doctor` verifica SQLite, não repara aplicativos. |
| Providers nativos | Leitura dpkg/APT, RPM/DNF, Pacman, Zypper e consulta Snap | Evidência varia por provider; Snap real permanece pendente. Consultas não habilitam escrita. |
| Flatpak | Inventário de aplicativos nos escopos padrão usuário e sistema | Fixture real de instalação e inventário exercitado no Ubuntu; não valida ciclo de vida executado pelo Unify. |
| AppImages | Descoberta passiva de candidatos e identidade local ou mapeada | Assinatura de formato não comprova autenticidade, posse ou integridade. |
| Lançadores | Descoberta XDG limitada e vínculo AppStream exato quando único | `.desktop` é metadado; não autoriza executar `Exec` ou remover uma instalação. |
| Identidade | Aplicativo separado de instalações, proveniência e classes de confiança | Classe informa o canal da evidência, não assinatura, posse ou autorização. |
| Persistência | SQLite privado, migrations, snapshots por fonte e retenção após falhas | Concorrência e interrupção históricas cobrem inventário, não transações dos gerenciadores. |
| CI | Compilação, verificações e smoke tests do workflow existente | Resultado verde se limita aos comandos dos jobs e ao commit correspondente. |

O contrato de capabilities declara operações futuras, mas providers existentes apresentam escrita como indisponível. Fontes: [contratos](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-core/src/lib.rs) e [arquitetura](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/ARCHITECTURE.md).

## Evidência histórica preservada

`docs/VALIDATION.md` e a seção histórica de [PROGRESS.md](PROGRESS.md) registram formatação, clippy, testes Rust, build de release, consultas nativas, fixtures Flatpak, migrations e perfis sintéticos de inventário. Parte desses registros referencia `8b4768f`, `f4d26da` e `d17a3ad`, além de uma árvore de trabalho daquele momento.

Os relatos de 38 testes e números de memória/tempo não foram produzidos novamente por esta revisão documental. As medições sintéticas de 10.000 instalações são resultados pontuais com limitações históricas; não são orçamentos aprovados para GUI, daemon ou operações de pacote.

O run remoto de `661f3eb` atualiza a referência de CI observada. Isso não altera retrospectivamente o commit de resultados locais anteriores nem transforma suporte parcial em completo.

## Lacunas para o destino do produto

Permanecem por implementar ou qualificar: planos, escrita, journal/fila, serviço/autorização, catálogo remoto e registro assinado, importação gerenciada, atualização e remoção de aplicativos, reparos suportados, GUI, pacotes completos, qualificação multidistribuição e integração final Link-OS. A lista operacional usa `UNI-001` a `UNI-047`, conforme o [roadmap](../ROADMAP.md).

Há dois riscos concretos no caminho imediato de leitura:

- Consultas em [packages.rs](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-providers/src/packages.rs), [snap.rs](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-providers/src/snap.rs) e [zypper.rs](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-providers/src/zypper.rs) capturam processos sem timeout ou teto de saída explícitos no código examinado.
- O [scan](https://github.com/Personed/Unify/blob/661f3eb252d4fff7c2e3d732d9470da0ca3768c3/crates/unify-cli/src/main.rs) reserva a escrita SQLite antes das consultas para conservar a ordenação. Consulta demorada pode prolongar a reserva. O redesenho deve preservar essa garantia; retirar o lock antecipado sem coordenação equivalente criaria outro problema.

Esses achados fundamentam UNI-007 e UNI-008. A descoberta manual prevista anteriormente continua em UNI-009.

## Fronteira com o Link-OS

O contrato inicial da distro fixa esta revisão para uma CLI experimental. O [documento Link-OS](https://github.com/Personed/Link-OS/blob/700c2130cb50c2fd8272983a82903339642649be/docs/UNIFY.md) registra o pacote fora dos manifests de ISO/release e testes de instalação, atualização e remoção do pacote **pelo pacman**. Isso não comprova operações de gerenciamento executadas pelo Unify.

O Unify mantém capacidades e contratos; o Link-OS mantém pacote, configuração, revisão e testes de integração. A promoção à central padrão depende de gates próprios, sem alterar implicitamente a prontidão da primeira ISO.

## Bloqueios e decisões

A licença continua pendente do mantenedor. A documentação anterior registra HTTP 403 de proxy no provisionamento local; CI remota é evidência separada. Testes de systemd, D-Bus e Polkit exigem serviços reais em ambiente descartável. Consulte [BLOCKERS.md](BLOCKERS.md) e [COMPATIBILITY.md](COMPATIBILITY.md) para o estado mantido dessas condições.

## Regra para novas evidências

Cada resultado deve informar tarefa, requisito, commit, ambiente, comando/procedimento, resultado, logs e artefato quando aplicável. “Não executado”, “bloqueado”, “falhou” e “passou” são estados distintos. Evidência antiga só é reaproveitada com justificativa de que ainda cobre o contrato; alteração relevante exige validação proporcional.
