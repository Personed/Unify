# Evidência UNI-027 — atualização recuperável de AppImages

## Ambiente e artefatos

- VM QEMU/KVM descartável Ubuntu 24.04.5 LTS x86_64, criada de `ubuntu-24.04-server-cloudimg-amd64.img` SHA-256 `04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94`, com systemd, D-Bus e Polkit reais.
- Binários candidatos construídos com Rust 1.85.1 por `cargo +1.85.1 build --locked -p unify-ipc --bins -p unify-cli` seguido de `strip`; hashes em `binary-sha256.txt`.
- Versão anterior real: `AppImageUpdate-x86_64.AppImage` 2.0.0-alpha-1-20241225, SHA-256 `f1747cf60058e99f1bb9099ee9787d16c10241313b7acec81810ea1b1e568c11`, 53.359.808 bytes.
- Versão nova real: `AppImageUpdate-x86_64.AppImage` 2.0.0-alpha-1-20251018, SHA-256 `52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e`, 48.638.456 bytes, baixada pela URL HTTPS registrada em `real-update-source.txt`.
- Os artifacts reais foram lidos/copiados/baixados/verificados, nunca executados. A prova instrumentada de não execução continua sendo a fixture de UNI-026; UNI-027 usa fixtures sintéticas pequenas/grandes somente para falhas controladas.

## Procedimento executado

Os scripts versionados `appimage-update-real-e2e.sh` e `appimage-update-failure-e2e.sh` foram copiados para a VM e executados por SSH contra os binários candidatos. Eles criam planos pelo contrato D-Bus, submetem, aguardam e comparam filesystem, ownership, launcher e journal SQLite. `RUN_ID=r5` foi a execução real final e `RUN_ID=r9` a execução final da matriz de falhas; tentativas anteriores expuseram problemas de teste e uma corrida real de recuperação, corrigida antes da execução final.

## Resultado observado

`uni027-real-run.log`:

- instalação da versão anterior real terminou `SuccessConfirmed` (`op-54e3d003c23897f1`);
- atualização HTTPS digest-fixada terminou `SuccessConfirmed` (`op-7fce467d4743c303`);
- o artifact novo teve SHA-256 `52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e` e modo `755`;
- o backup retido teve SHA-256 `f1747cf60058e99f1bb9099ee9787d16c10241313b7acec81810ea1b1e568c11` e modo `755`;
- o caminho do launcher permaneceu `unify-appimage-f1747cf60058e99f.desktop`, com `X-Unify-Managed-Digest` e `Exec` apontando ao novo digest;
- `ownership.json` schema 2 preservou `app_key` da linhagem, URL HTTPS exata, owner UID 1000, `updated_at`, `previous_digest` e `previous_artifact`;
- arquivo de configuração fora da posse gerenciada e a fonte original permaneceram byte a byte preservados;
- remoção da versão atualizada terminou `SuccessConfirmed` (`op-fcdc921479ecc8d0`), removendo artifact/backup/ownership/launcher gerenciados e preservando fonte/dados externos.

`uni027-failure-run.log`:

- artifact baixado divergente do digest planejado terminou `Failed`/`artifact_changed` sem substituir a versão ativa;
- URL HTTPS indisponível terminou `Failed`/`network_interruption` sem substituir a versão ativa;
- arquivo local alterado após planejamento foi rejeitado antes da mutação como plano obsoleto;
- tmpfs controlada produziu `Failed`/`disk_full` durante staging/backup sem substituir a versão ativa;
- `unifyd` foi morto com `SIGKILL` durante update de artifacts de 512 MiB; `restart-helper-ps.txt` mostra `runuser`/helper ativos, o systemd reiniciou o serviço e a operação `op-fbc6bb44d75a736e` permaneceu em reconciliação até o helper concluir, terminando `SuccessConfirmed` com artifact novo e backup byte a byte verificados;
- update ainda antes do provider terminou `Cancelled` (`op-c7cda32d1eda9d61`) e a versão ativa permaneceu íntegra;
- instalações/remoções auxiliares terminaram `SuccessConfirmed` e limparam a posse gerenciada.

A execução final terminou com `REAL_UPDATE_E2E_RESULT=PASS` e `FAILURE_UPDATE_E2E_RESULT=PASS`. `operations.sqlite3`, `final-journal.csv`, `real-journal.csv`, `failure-journal.csv` e `txlogs/` preservam journal e saídas dos helpers.

## Corrida encontrada e corrigida durante a validação

Uma tentativa anterior matou o serviço enquanto o helper ainda validava o artifact grande antes de criar o marcador de mutação. O serviço reiniciou antes do marcador existir e classificou a operação como falha sem efeito, embora o helper continuasse e depois concluísse a troca. A implementação foi corrigida para criar o marcador no início do update e fazer a própria verificação interna ignorar somente o marcador do próprio PID. A execução `r9` validou o comportamento corrigido: o serviço reiniciou, a operação permaneceu `unknown/verifying` enquanto o helper estava ativo e só depois virou `success_confirmed`. A revisão posterior também endureceu a leitura de ownership: schema, `app_key`, origem ou metadados de backup inconsistentes viram `Invalid`/estado divergente sem panic; isso é coberto por teste unitário e não altera o fluxo válido medido.

## Limites da evidência

- Uma VM Ubuntu 24.04 x86_64; não qualifica outras distribuições/arquiteturas.
- Escopo user não-root apenas; instalações system/multiusuário não são anunciadas.
- A atualização exige digest SHA-256 completo previamente conhecido; não há inferência semântica de versão nem índice de atualizações AppImage.
- URL aceita é HTTPS e o artifact baixado precisa ter o digest planejado; isso valida integridade do artifact recebido, não autenticidade/procedência upstream nem assinatura do projeto.
- Uma versão anterior é retida como backup interno. Não existe rollback público/automático validado nesta fatia.
- Renomear staging e substituir launcher são operações atômicas individuais; não há atomicidade global entre artifact, launcher e remoção da versão anterior. Se o próprio helper ou a máquina morrer entre esses passos, o verificador deve reportar estado parcial/divergente e a reconciliação manual/futura precisa preservar dados externos.
- O cenário de restart validado matou o serviço, não o helper nem a máquina; interrupções de hard crash foram analisadas e limitadas na documentação, mas não são transformadas em garantia de atomicidade.
