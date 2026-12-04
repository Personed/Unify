# Evidência UNI-026 — importação e posse de AppImages gerenciadas

## Ambiente e artefato

- VM QEMU/KVM descartável Ubuntu 24.04.5 LTS x86_64, criada a partir de `ubuntu-24.04-server-cloudimg-amd64.img` SHA-256 `04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94`.
- systemd, D-Bus e Polkit reais; `unifyd` executou com `PrivateTmp=no` porque o helper user-scope precisa abrir o arquivo byte-exato no `/tmp` compartilhado do chamador.
- Fixture: ELF x86_64 estático marcado como AppImage tipo 2, construída conforme `fixture-build.txt` a partir de `fixture-source.c`. SHA-256 `fcd91ad440152fa6bf37d436b6757b9917d9ddf6d3ddc34ce4163d5060040b76`. Se executada, ela criaria `/tmp/unify-appimage-executed`; esse marcador permaneceu ausente.
- SHA-256 dos binários implantados na VM: `binary-sha256.txt`. O build local repetido com `cargo build -p unify-ipc --bins -p unify-cli` seguido de `strip` reproduziu os mesmos quatro hashes. Versões/ambiente: `os-release.txt`, `machine-arch.txt`, `tool-versions.txt`, `unifyd.service.txt` e `unifyd-status.txt`.

## Procedimento executado

Os scripts versionados `appimage-managed-e2e.sh` e `appimage-failure-e2e.sh` foram copiados para a VM e executados por SSH contra os binários candidatos. Eles usam `appimage-contract-client` para criar planos pelo contrato D-Bus, submeter, aguardar e comparar filesystem/journal. A fixture nunca foi executada.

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
- `unifyd` foi morto com `SIGKILL` durante a importação de uma AppImage de 512 MiB; `restart-helper-ps.txt` mostra `runuser`/helper ainda ativos, `unifyd-journalctl.txt` mostra `operacoes_interrompidas=1` no reinício e a reconciliação aguardou a conclusão do helper até `SuccessConfirmed`;
- a remoção de limpeza da instalação grande também terminou `SuccessConfirmed`.

`uni026-final-journal.csv`, `failure-journal.csv` e `uni026-operations.sqlite3` preservam o journal final. `uni026-evidence-txlogs/` contém a saída real de cada helper. `ownership-installed.json` e `final-state.txt` comprovam a instalação normal remanescente e o modo do launcher/artifact.

Nota de reprodução: na primeira execução registrada em `uni026-run.log`, a consulta SQLite apenas informativa do fim do script colidiu com uma escrita (`database is locked`) antes do resumo final. Todos os fluxos funcionais acima já haviam terminado; o journal final foi então lido com timeout e está em `uni026-final-journal.csv`. Os scripts versionados foram corrigidos para usar `.timeout 5000` nessa consulta.

## Limites da evidência

- Uma VM Ubuntu 24.04 x86_64; não qualifica outras distribuições/arquiteturas.
- Escopo user não-root apenas; instalações system/multiusuário não foram implementadas nesta fatia.
- O artifact é uma fixture ELF/AppImage controlada, não um aplicativo AppImage de terceiro.
- A validação prova integridade byte a byte e posse gerenciada; não prova autenticidade, procedência ou assinatura upstream.
- Atualização/rollback é UNI-027 e permanece fora desta evidência.
