# Evidência UNI-033 — lifecycle APT

## Escopo validado

- Commit de implementação: `f8211e959abeb009f0619516090f89bd4932b5ac`.
- Binários debug candidatos, idênticos nas duas VMs: `unify` SHA-256 `907523b199ba4cb23d02354ce9dcc18a9701c3c8b2449cf6b9b6e798eaba6cc3`; `unifyd` SHA-256 `32f1ed13421c5d665d2e3e589d96385d81e307fb4991df2e88e748029947e2a8`.
- VMs QEMU/KVM descartáveis com systemd, D-Bus e Polkit reais; CLI uid 1000 sem elevação; mutações somente pelo serviço/journal.
- Política Polkit descartável permitia `yes` fora do cenário de autorização negada; não há agente gráfico interativo validado.

## Ambientes e resultados

| VM | Plataforma | APT/dpkg | Resultado |
| --- | --- | --- | --- |
| `ubuntu/` | Ubuntu 24.04.5 LTS x86_64, dpkg architecture `amd64` | APT 2.8.3, dpkg 1.22.6ubuntu6.6 | `RESULTADO: PASSOU` |
| `debian/` | Debian GNU/Linux 13 (trixie) x86_64, dpkg architecture `amd64` | APT 3.0.4, dpkg 1.22.22 | `RESULTADO: PASSOU` |

## Cenários executados em cada VM

1. Busca read-only `catalog apt sl` antes das mutações.
2. Instalação real de `sl` pelo Unify e confirmação com `dpkg-query`.
3. Atualização real com dependência explícita no plano: Ubuntu `distro-info` 1.7build1 → 1.7ubuntu0.1 com `python3-distro-info`; Debian `openssl` 3.5.9-1~deb13u1 → 3.5.10-1~deb13u1 com `libssl3t64`.
4. Remoção real de `sl` pelo Unify sem purge.
5. Pacote fixture com conffile: instalação, edição local, atualização 1.0-1 → 2.0-1 preservando hash e remoção deixando `config-files` com o conteúdo editado.
6. Conflito real entre fixtures: instalação de `unify-conflict-b` planejou/executou remoção de `unify-conflict-a` como `apt_conflict_or_dependency_remove`.
7. Plano obsoleto: alteração nativa após planejamento rejeitada antes da transação pela nova simulação fingerprintada.
8. Autorização negada: submit rejeitado por Polkit, sem `operation_id` e sem instalação.
9. Lock externo fcntl em `/var/lib/dpkg/lock-frontend`: operação permaneceu `queued`, concluiu após liberação e o arquivo de lock permaneceu.
10. Cancelamento antes do provider durante lock externo: operação terminou `cancelled/completed` e o pacote não foi instalado.
11. Disco cheio real em tmpfs de 1 MiB no diretório do payload: `failed` com `disk_full`; nova consulta confirmou ausência de efeito.
12. Restart de `unifyd` durante `postinst` lento: somente o processo principal foi morto; a transação nativa continuou e a reconciliação confirmou instalação.
13. Fonte HTTP local fechando conexões: `failed` com `network_interruption` antes da mutação.
14. Comparação final com `dpkg-query`/`apt-cache policy`, hashes de dados do usuário inalterados e locks nativos ainda presentes.

Os IDs, status e detalhes completos estão em `ubuntu/journal-final.tsv` e `debian/journal-final.tsv`. Planos, envelopes JSON, logs apt por operação, logs `unifyd`, estados dpkg e comparações ficam nos respectivos diretórios. O harness reproduzível é `ubuntu-e2e.sh`; na evidência Debian ele foi executado com `UPDATE_PACKAGE=openssl UPDATE_DEPENDENCY=libssl3t64 UPDATE_INSTALLED_VERSION=3.5.9-1~deb13u1 UPDATE_EXPECTED_VERSION=3.5.10-1~deb13u1`.

## Verificações locais

- `cargo fmt --all -- --check`
- `cargo +1.85.1 clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --locked --workspace`
- `python3 scripts/project.py check`
- `python3 -m unittest discover -s tests/project -v`
- `python3 -m unittest discover -s tests/failure_harness -v`
- `python3 scripts/project.py render`

## Limites

A evidência qualifica somente Ubuntu 24.04 x86_64 e Debian 13 x86_64 tradicionais. Não qualifica derivados, outras arquiteturas, sistemas imutáveis, reparo APT, rollback, atomicidade entre providers, instalação de `.deb` solto ou agente Polkit gráfico interativo. Fixtures locais demonstram conflito/conffile/falhas; pacotes reais de repositório demonstram install/update/remove.
