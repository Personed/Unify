# Evidência UNI-029 — CLI de gerenciamento

Data UTC: 2026-12-04. Implementação evidenciada pelos binários SHA-256 em `arch/binary-sha256.txt` e `ubuntu/binary-sha256.txt` (`unify` `ee70eee1242aee18c81d4dc73f24c7a237d0c89b42c569c3e9e3d5fa2c1a3ef4`). Os dois ambientes usaram QEMU/KVM descartáveis, systemd/D-Bus/Polkit reais e o `unifyd` construído da mesma árvore; a CLI executou como usuário uid 1000, sem elevação.

## Contratos locais testados

`cargo test --locked --workspace` cobriu os novos contratos de CLI: descoberta dos comandos, envelope/schema JSON para `catalog`/`plan`/`submit`/`operation`, seleção explícita AppImage por digest/owner/origem byte-exata, modo não interativo sem `--yes` falhando antes do IPC, plano expirado rejeitado antes do IPC e provider sem execução CLI validada explicando indisponibilidade. O esquema `contracts/json/unify-cli-response.schema.json` foi ampliado de forma aditiva para os quatro novos comandos.

## Arch — Pacman system

VM Arch x86_64 descartável. O alvo de instalação/remoção foi o pacote real `sl`; o alvo de atualização foi `libcap-ng`; `update-system` executou `pacman -Syu` pelo backend nativo já validado. Saídas completas estão em `arch/`.

| Fluxo CLI | Operação | Resultado |
|---|---|---|
| `catalog pacman sl` | — | envelope `ok` em `catalog-pacman-sl.json` |
| instalação com lock externo + `operation cancel` | `op-ef46a9849bcf7c44` | `cancelled`; o lock `/var/lib/pacman/db.lck` criado para o teste permaneceu até remoção manual |
| instalação após liberar lock | `op-6b555d62ff579ea3` | `SuccessConfirmed`; `pacman -Q sl` retornou `sl 5.05-6` |
| `operation get`/`wait` após conclusão | `op-6b555d62ff579ea3` | reconexão pelo ID retornou o estado terminal em `get-install-reconnect.json` e `wait-install-reconnect.json` |
| atualização `libcap-ng` | `op-88cf9f6a757ab940` | `SuccessConfirmed`; estado nativo em `native-after-update.txt` |
| `update-system` | `op-a2112def01c573f5` | `SuccessConfirmed`; `native-after-update-system.txt` registra a ausência de atualizações pendentes após a transação |
| remoções inicial/final | `op-8d8c77105ee1b030`, `op-ddf434cc1359b87a` | `SuccessConfirmed`; estado final em `native-after-remove-final.txt` |

`arch/journal-final.csv` filtra somente as operações da rodada; `arch/txlogs/` contém os logs nativos das operações que iniciaram provider. A operação cancelada antes do provider não possui log de transação, como esperado.

## Ubuntu 24.04 — Flatpak user/system e AppImage user

VM Ubuntu 24.04 x86_64 descartável. Flatpak usou o remote local assinado `unify-e2e` já utilizado na validação do backend, com ref completa `app/org.example.UnifyFlatpakFixture/x86_64/stable`; a política Polkit da VM descartável foi ajustada para permitir o fluxo sem agente interativo, enquanto a submissão continuou passando pelo serviço/Polkit. AppImage usou fixtures ELF/AppImage locais de 128 bytes, sem execução. Saídas completas estão em `ubuntu/`.

| Fluxo CLI | Operação | Resultado |
|---|---|---|
| `catalog flatpak --scope user` | — | retornou somente a ref completa do fixture em `catalog-flatpak-user.json` |
| instalar/atualizar/remover Flatpak user | `op-0acd4db8b25ca7c4`, `op-c020d3b7f7846e6d`, `op-5f81f730cd3c0d3c` | todos `SuccessConfirmed`; atualização aplicou o commit v2 e dados pessoais permaneceram em `native-flatpak-user-data-preserved.txt` |
| `catalog flatpak --scope system` | — | envelope `ok` em `catalog-flatpak-system.json` |
| instalar/atualizar/remover Flatpak system | `op-910afab3ef655ac2`, `op-23c4810b1b25ca89`, `op-cfce76b4b4312bbc` | todos `SuccessConfirmed`; `native-flatpak-final.txt` mostra os aplicativos removidos |
| instalar AppImage digest-fixada | `op-eeb25229d847f852` | `SuccessConfirmed`; digest antigo em `appimage-digests.txt` |
| `operation get`/`wait` após conclusão | `op-eeb25229d847f852` | reconexão pelo ID retornou o estado terminal em `get-appimage-install-reconnect.json` e `wait-appimage-install-reconnect.json` |
| atualizar AppImage por arquivo/digest novo | `op-05936c8a1315a156` | `SuccessConfirmed` |
| remover AppImage atualizada | `op-5911e89a6927a745` | `SuccessConfirmed`; fixtures de origem permaneceram fora da posse gerenciada em `native-appimage-final.txt` |

`ubuntu/journal-final.csv` filtra as nove operações da rodada; `ubuntu/txlogs/` contém os logs nativos correspondentes.

## Interpretação e limites

- Entregue: comandos reais de catálogo, planejamento, submissão, acompanhamento/reconexão e cancelamento sobre os contratos IPC existentes, com confirmação explícita e sem bypass do serviço/autorização.
- A evidência cobre Pacman system em Arch, Flatpak user/system em Ubuntu 24.04 e AppImage user em Ubuntu 24.04. Ela não amplia as plataformas suportadas pelos providers nem valida APT, DNF, Zypper ou Snap.
- `update-system` Pacman foi executado em VM descartável; não é qualificação de Arch derivatives nem do Link-OS.
- A CLI não executa AppImages nem `Exec` de lançadores. Não há rollback público, operações compostas ou atomicidade global.
- A GUI ainda não foi implementada; a convergência exigida é de contratos/resultados consumíveis, não evidência de interface gráfica nesta fatia.
