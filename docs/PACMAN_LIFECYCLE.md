# Ciclo de vida Pacman

UNI-020 implementa a primeira execução real de lifecycle nativo: Pacman em Arch Linux tradicional, escopo `system`. Outros providers e derivados Arch continuam sem lifecycle declarado.

## Escopo executável

- Alvo de pacote: `pacman/system/<nome nativo exato>`.
- Alvo reservado de base: `pacman/system/arch-base-system`.
- Ações: `install`, `update` e `remove`.
- Não há AUR, repositório arbitrário, flags livres, downgrade, rollback automático nem atomicidade com outro provider.
- Instalação e remoção usam o nome nativo validado; nenhum nome vindo de metadados é executado como shell.

## Comandos nativos

O executor invoca `/usr/bin/pacman` com argumentos estruturados:

| Ação | Comando lógico |
|---|---|
| Instalação | `pacman --sync --noconfirm --needed --noprogressbar --color never <pacote>` |
| Atualização de pacote ou base | `pacman --sync --refresh --sysupgrade --noconfirm --noprogressbar --color never` |
| Remoção | `pacman --remove --noconfirm --noprogressbar --color never <pacote>` |

Atualização de pacote intencionalmente usa a transação completa equivalente a `pacman -Syu`; o plano contém o efeito explícito `pacman_full_system_upgrade` para exibir esse alcance. Não é oferecida atualização parcial após sincronização.

## Plano, revalidação e verificação

A submissão exige plano completo e confirmação do fingerprint dos efeitos. Antes de despachar, o executor revalida:

- schema, validade e alvo seguro;
- versão oferecida pelo índice para instalação/atualização;
- ausência/presença e versão instalada exata para instalação/remoção/atualização;
- efeito explícito de atualização completa para a base.

Qualquer divergência é `plano obsoleto`; nenhuma transação é iniciada e o usuário precisa replanejar contra o estado atual. Após saída do Pacman, o estado é consultado novamente com `pacman -Q` ou `pacman -Qu`. Sucesso só vira `success_confirmed` depois dessa consulta. Se a falha ocorreu antes da linha nativa `Processing package changes`, o journal classifica falha sem efeito com base no log da transação; se a fase mutável foi alcançada e a consulta não confirma o resultado, o estado é `partial_failure` ou `unknown`, nunca sucesso presumido.

## Locks, falhas e preservação

- `/var/lib/pacman/db.lck` é apenas observado. Com lock presente, a operação permanece `queued`; o arquivo nunca é removido. Quando o dono legítimo libera o lock, a fila continua.
- Saída e erro do Pacman vão para `/var/lib/unify/transactions/<operation>.pacman.log`, preservando evidência mesmo se o serviço morrer.
- Logs são classificados de forma limitada como `external_lock`, `network_interruption`, `disk_full`, `file_conflict` ou `provider_error`. A classificação não altera a transação nem promete reparo.
- Remoção usa `pacman --remove` sem `--nosave`/`--recursive` explícitos; dados pessoais fora da base de pacotes não são alvo. Arquivos preexistentes não pertencentes ao pacote permanecem preservados quando o Pacman rejeita conflito.
- Não há timeout nem kill automático de transação mutável. `KillMode=process` na unidade impede que o systemd encerre o filho Pacman ao reiniciar o serviço; `unifyd` reinicia, recupera a operação como desconhecida e reconcilia por consulta.
- O serviço não declara `User=root`; root já é o padrão do systemd. Declarar usuário faz o systemd remover `CAP_SETUID`, necessário ao sandbox de download `alpm` do Pacman 7.

## Validação em VM Arch descartável

A validação manual registrada para UNI-020 usou uma VM QEMU/KVM descartável com imagem oficial Arch cloud, Pacman real, D-Bus, Polkit e repositório local de teste assinado como `SigLevel = Never` apenas dentro da VM. O pacote `unify-e2e-test` foi versionado em `1.0-1`, `1.0-2` e versões maiores de teste; comparações nativas usaram `pacman -Q` e conteúdo instalado. Os resultados completos e limites estão em `project/evidence.json` depois da revisão/merge.
