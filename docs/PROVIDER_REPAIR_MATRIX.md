# Matriz de diagnóstico, reparo e rollback por provider — UNI-028

Esta matriz é deliberadamente limitada. Um diagnóstico read-only não implica reparo; um reparo não implica rollback. `unify diagnose` separa inventário local, instalação do provider, fonte/remotes e serviço IPC. A integridade SQLite continua em `unify doctor`.

| Provider/escopo | Diagnóstico implementado | Reparo mutável implementado | Rollback/atomicidade | Estado nesta revisão |
|---|---|---|---|---|
| Pacman system | Base local consultável e estado da base sync (`missing`, `stale`, `current`) | Somente refresh da base sync ausente/obsoleta com `pacman -Sy --noconfirm`, após plano com fingerprint e autorização Polkit. Nenhum pacote é instalado, atualizado ou removido | Sem rollback do estado anterior da base sync; transação nativa individual, sem atomicidade com outros providers | Reparo validado somente em Arch tradicional x86_64 |
| Flatpak user | `flatpak repair --user --dry-run` read-only e listagem de remotes | Indisponível | Sem rollback anunciado | Somente diagnóstico |
| Flatpak system | `flatpak repair --system --dry-run` read-only e listagem de remotes quando permitido ao chamador | Indisponível | Sem rollback anunciado | Somente diagnóstico |
| AppImage user gerenciada | Ownership, artefato e launcher gerenciados; origem é arquivo/URL byte-exato por instalação | Indisponível | Backup interno da atualização existe, mas não há rollback público nem automático | Somente diagnóstico |
| APT system | Executáveis APT/dpkg, presença de índices e locks fcntl nativos em leitura | Indisponível | Sem rollback anunciado | Lifecycle validado em plataformas UNI-033; sem reparo validado |
| DNF system | Executáveis dnf/rpm, presença de repositórios e lock fcntl `/var/lib/dnf/system-repo.lock` em leitura | Indisponível | Sem rollback anunciado | Lifecycle validado na plataforma UNI-034; sem reparo validado |
| Zypper system | Executáveis zypper/rpm, presença de repositórios e lock nativo `/run/zypp.pid` em leitura | Indisponível | Sem rollback anunciado | Lifecycle validado na plataforma UNI-035; sem reparo validado |
| Snap system | Não inspecionado além da disponibilidade de inventário nesta revisão | Indisponível | Sem rollback anunciado | Sem reparo validado |
| DesktopEntry user/system | Metadados passivos de inventário | Indisponível | Não aplicável | Não é mecanismo de reparo |

## Reparo Pacman limitado

O único reparo habilitado é `unify plan pacman repair-sync-database`. O alvo é `pacman-sync-database`, não um aplicativo. O plano registra fingerprint dos arquivos `.db` observados, expira em 300 segundos e declara dois efeitos: refresh da base sync e ausência de garantia de rollback. O serviço revalida o fingerprint imediatamente antes do despacho; se a base já foi alterada ou reparada, a operação falha como plano obsoleto. O executor usa o lock nativo do Pacman e nunca remove `db.lck`.

Esse reparo não corrige pacotes quebrados, não reinstala arquivos, não remove locks, não reescreve a base local e não sincroniza pacotes. Ele restaura somente os índices sync para permitir novo planejamento. Dados pessoais fora da base de pacotes não são alvo do plano.
