# Evidência UNI-020 — VM Arch descartável

Data UTC: 2026-12-04. Ambiente: QEMU/KVM na VM descartável do agente; imagem oficial `Arch-Linux-x86_64-cloudimg.qcow2`, SHA-256 `5f4797b16fa8a3eb8a0fcb1bb14ba779e5f229122a23c605715ad43a4d57f361`; Pacman, D-Bus, Polkit e systemd reais. A imagem usou overlay qcow2 e conta `arch` descartável. Um repositório local `unify-e2e` foi criado apenas para o teste com `SigLevel = Never`; isso não é configuração recomendada para sistemas reais.

O serviço `unifyd` foi instalado na VM com a unidade `systemd/unifyd.service`, política D-Bus e política Polkit do commit testado. Planos reais foram montados por `pacman_contract_client` e submetidos por `SubmitPlannedOperation`. O estado nativo foi comparado com `pacman -Q` e arquivos instalados. `journal.tsv` é a exportação do journal SQLite sem o payload JSON completo; os logs Pacman citados estão neste diretório.

## Ciclo de vida confirmado

| Cenário | Operação | Resultado nativo/journal |
|---|---|---|
| Instalação | `op-054e21c64e1fda74` | `success_confirmed`; `pacman -Q unify-e2e-test` retornou `1.0-1`; conteúdo `version-1.0-release-1`. |
| Atualização de pacote | `op-89721cdebb575c5c` | `success_confirmed`; log mostra sincronização e `Starting full system upgrade`; estado final `1.0-2`. |
| Remoção | `op-3850118478f6113f` | `success_confirmed`; pacote e arquivo pertencente ao pacote ausentes; marcador pessoal `/home/arch/unify-personal-data.txt` permaneceu `personal-data-before-remove`. |
| Atualização da base | `op-aa0840565078d27d` | `success_confirmed`; log `Starting full system upgrade`/`there is nothing to do`; plano continha efeito `pacman_full_system_upgrade`. |

## Falhas, locks e recuperação

| Cenário | Evidência | Resultado |
|---|---|---|
| Lock externo + cancelamento antes do provider | `op-1890075c4fdc6a98` | Com `/var/lib/pacman/db.lck` presente ficou `Queued`; `CancelOperation` retornou `cancelled`; lock não foi alterado; pacote não instalado. |
| Lock externo + continuação | `op-3588ba15b21a6fc5` e `lock-resume.pacman.log` | Ficou `Queued` com lock; após remoção manual do lock de teste completou `success_confirmed`; o lock externo não foi removido pelo Unify enquanto presente. |
| Plano obsoleto | `op-d1c65fe11c333e4c` | Remoção planejada para versão instalada foi rejeitada antes da transação depois que o pacote foi removido manualmente: `plano obsoleto: pacote não está instalado`. |
| Autorização negada | chave `e2e-auth-denied` | Com ação Polkit alterada para `no` na VM, a submissão uid 1000 retornou `org.freedesktop.DBus.Error.AccessDenied: authorization_denied`; contagem no journal permaneceu zero para essa chave e o pacote continuou instalado. |
| Interrupção de rede | `op-37bfb4c2407b3d81` e `network-interruption.pacman.log` | Servidor apontado para `127.0.0.1:9`; resultado `network_interruption` antes da fase de mutação; pacote permaneceu `1.0-2`. |
| Disco cheio | `op-ae9c35f56f957b36` e `disk-full.pacman.log` | tmpfs de 1 MiB em `/var/cache/pacman/pkg`; resultado `disk_full` antes da mutação; pacote permaneceu `1.0-2`. |
| Conflito de arquivo/dados | `op-b931d1fd70bc3d1f` e `file-conflict.pacman.log` | Arquivo `/usr/share/unify-e2e-test/content` preexistente e não pertencente ao pacote causou `file_conflict`; pacote não foi instalado e o arquivo permaneceu `preexisting-user-managed-file`. |
| Restart em transação | `op-ac830803e377e957` e `restart-recovery.pacman.log` | `unifyd` foi morto com `kill -9` durante atualização de pacote de 200 MiB após `ProviderStarted`. O Pacman filho continuou; o serviço reiniciou e a reconciliação terminou `success_confirmed` somente após consulta nativa observar `1.0-4`. |

## Incidente de configuração corrigido

A primeira tentativa de atualização falhou porque a unidade declarava `User=root`; no systemd isso remove `CAP_SETUID` mesmo para root e impedia o sandbox de download `alpm` do Pacman 7. A unidade foi corrigida para não declarar `User=root` (root já é o padrão). As operações de sucesso acima ocorreram depois dessa correção. As falhas iniciais permanecem no journal como evidência do diagnóstico, mas não contam como suporte validado.

## Limites

- Evidência de uma VM Arch x86_64 tradicional, não de CachyOS, Manjaro, Link-OS ou derivados.
- Repositório de teste local sem assinatura; assinaturas/infraestrutura real de repositório Arch não foram qualificadas nesta fatia.
- O cenário de falha parcial pós-mutação é coberto por harness/fake provider, mas não foi induzido de forma destrutiva na VM real.
- Não há rollback automático, AUR, CLI pública de lifecycle nem suporte a outros providers.
