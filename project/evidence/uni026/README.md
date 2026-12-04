# Evidência UNI-026 — importação e posse de AppImages gerenciadas

## Ambiente e artefato

- VM QEMU/KVM descartável Ubuntu 24.04.5 LTS x86_64, criada a partir de `ubuntu-24.04-server-cloudimg-amd64.img` SHA-256 `04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94`.
- systemd, D-Bus e Polkit reais; `unifyd` executou com `PrivateTmp=no` porque o helper user-scope precisa abrir o arquivo byte-exato no `/tmp` compartilhado do chamador.
- Fixture: ELF x86_64 estático marcado como AppImage tipo 2, construída conforme `fixture-build.txt` a partir de `fixture-source.c`. SHA-256 `fcd91ad440152fa6bf37d436b6757b9917d9ddf6d3ddc34ce4163d5060040b76`. Se executada, ela criaria `/tmp/unify-appimage-executed`; esse marcador permaneceu ausente.
- AppImage real: `AppImageUpdate-x86_64.AppImage` 2.0.0-alpha-1-20251018 do projeto AppImageCommunity/AppImageUpdate, baixada da URL registrada em `real-source.txt`; SHA-256 `52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e`, 48.638.456 bytes, cabeçalho ELF/AppImage tipo 2 x86_64. O download prova a origem usada na evidência, não autenticidade upstream.
- SHA-256 dos binários implantados na VM: `binary-sha256.txt`. Eles foram construídos com Rust 1.85.1 por `cargo +1.85.1 build --locked -p unify-ipc --bins -p unify-cli` seguido de `strip`; a repetição local desse build reproduziu os mesmos quatro hashes. Versões/ambiente: `os-release.txt`, `machine-arch.txt`, `tool-versions.txt`, `unifyd.service.txt` e `unifyd-status.txt`.

## Procedimento executado

Os scripts versionados `appimage-managed-e2e.sh`, `appimage-failure-e2e.sh` e `appimage-real-e2e.sh` foram copiados para a VM e executados por SSH contra os binários candidatos. Eles usam `appimage-contract-client` para criar planos pelo contrato D-Bus, submeter, aguardar e comparar filesystem/journal. A fixture nunca foi executada; a AppImage real foi apenas lida/copiada/verificada, sem invocação.

## Resultado observado

`uni026-run.log`:

- descoberta passiva publicou uma AppImage sem executá-la;
- importação normal terminou `SuccessConfirmed`, com digest byte a byte igual, modo `755`, ownership válido, owner UID 1000, origem hexadecimal e launcher marcado;
- symlink foi rejeitado no planejamento por `O_NOFOLLOW`;
- substituição após planejamento terminou `Failed` antes da mutação, sem instalação gerenciada para o digest planejado;
- caminho com byte não UTF-8 foi importado com `SuccessConfirmed` e `origin_hex` exato;
- remoção com conteúdo extra no diretório gerenciado terminou `Failed`/`ownership_conflict` e preservou artifact, launcher e arquivo extra;
- remoção final terminou `SuccessConfirmed`; somente artifact/ownership/launcher gerenciados foram removidos, preservando a fonte não UTF-8 e a AppImage apenas descoberta.

`uni026-failure-run.log`:

- disco cheio em tmpfs de 768 KiB montada somente sobre `~/.local/share/unify` terminou `Failed`/`disk_full`, sem artifact final e sem encher o disco raiz;
- plano user alterado para UID 1001 foi rejeitado no D-Bus/Polkit com `AccessDenied` e não entrou no journal;
- `unifyd` foi morto com `SIGKILL` durante a importação de uma AppImage de 512 MiB; `restart-helper-ps.txt` mostra `runuser`/helper ainda ativos, `restart-recovery-status.txt` preserva o estado intermediário `unknown`/`verifying`, `unifyd-journalctl.txt` mostra `operacoes_interrompidas=1` no reinício e a reconciliação aguardou a conclusão do helper até `SuccessConfirmed`;
- a remoção de limpeza da instalação grande também terminou `SuccessConfirmed`.

`uni026-real-run.log`:

- a AppImage real upstream foi descoberta passivamente e importada com `SuccessConfirmed` pelo digest `52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e`;
- o artifact gerenciado ficou byte a byte igual, com modo `755`, ownership UID 1000, origem exata e launcher marcado `644`;
- nenhum processo novo correspondente à AppImage foi observado na descoberta/importação; a prova instrumentada de não execução continua sendo a fixture controlada;
- a remoção real terminou `SuccessConfirmed`, removeu artifact/ownership/launcher gerenciados e preservou byte a byte a fonte e a cópia apenas descoberta;
- `real-journal.csv` registra as operações `op-256e89dabda46e83` e `op-72249988770c2c58` como `success_confirmed`.

`uni026-final-journal.csv`, `failure-journal.csv` e `uni026-operations.sqlite3` preservam o journal final. `uni026-evidence-txlogs/` contém a saída real de cada helper. `ownership-installed.json` e `final-state.txt` comprovam a instalação normal remanescente e o modo do launcher/artifact. `combined-output.txt` preserva a saída combinada da execução final, que terminou com `E2E_RESULT=PASS` e `FAILURE_E2E_RESULT=PASS`.

## Limites da evidência

- Uma VM Ubuntu 24.04 x86_64; não qualifica outras distribuições/arquiteturas.
- Escopo user não-root apenas; instalações system/multiusuário não foram implementadas nesta fatia.
- A AppImage real validada é um artifact upstream específico; isso não qualifica todo o ecossistema AppImage nem formatos/variantes não testados. A fixture controlada permanece necessária para provar não execução.
- A validação prova integridade byte a byte e posse gerenciada; não prova autenticidade, procedência ou assinatura upstream.
- Atualização/rollback é UNI-027 e permanece fora desta evidência.
