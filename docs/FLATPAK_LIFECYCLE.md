# Ciclo de vida Flatpak

UNI-021 implementa lifecycle Flatpak real para refs `app/` nos escopos padrão `user` e `system`. A fonte de verdade continua sendo o Flatpak/OSTree; o Unify planeja, autoriza, registra e reconcilia, sem reimplementar dependências, runtimes ou transações.

## Endereçamento e escopo

Um alvo executável preserva provider, escopo, ID nativo, ref completa `app/<id>/<arquitetura>/<branch>`, arquitetura, remote em `origin` e commit/revisão quando aplicável. O `native_id` deve ser exatamente o ID da ref. Refs `runtime/`, IDs sem DNS reverso, componentes vazios ou ambíguos e nomes de remote inseguros são rejeitados.

`system` usa a instalação padrão do sistema. `user` exige `owner_uid` no plano; esse UID entra na chave do alvo como `#uid=<n>` e precisa ser o UID real do chamador D-Bus. Root não pode operar a instalação de usuário de outra pessoa através do Unify. Instalações nomeadas do Flatpak ainda não são capability: o Unify não escolhe silenciosamente outra instalação nem aceita um identificador que não foi modelado e testado.

O remote nunca é adicionado, removido ou reconfigurado implicitamente pelo lifecycle. Criar um remote novo é configuração explícita de confiança fora da operação de instalação. O plano conserva o remote escolhido e inclui permissões declaradas; em atualização, inclui o delta de permissões novo. A confirmação do fingerprint dos efeitos é a confirmação apropriada dessas mudanças nesta fatia.

## Comandos nativos

O executor chama `/usr/bin/flatpak` com argumentos estruturados e `--noninteractive --assumeyes`, após o plano já ter exposto permissões e efeitos:

| Ação | Escopo system | Escopo user |
|---|---|---|
| Instalação | `flatpak --system install <remote> <ref>` | `runuser -u <dono> -- flatpak --user install <remote> <ref>` |
| Atualização | `flatpak --system update <ref>` | `runuser -u <dono> -- flatpak --user update <ref>` |
| Remoção | `flatpak --system uninstall <ref>` | `runuser -u <dono> -- flatpak --user uninstall <ref>` |

Não há `--delete-data`, exclusão de `~/.var/app`, flags arbitrárias, rollback automático nem atomicidade entre refs/providers. Runtimes e dependências são resolvidos pelo Flatpak. A remoção preserva dados do aplicativo por padrão; excluir dados exigiria ação separada ainda não implementada.

## Plano, revalidação e verificação

`flatpak remote-info` e `flatpak remote-info --show-metadata` alimentam commit, runtime e permissões do plano. `flatpak info` e `flatpak info --show-metadata` consultam a instalação. Antes do despacho o executor revalida schema, validade, ref, remote, escopo, UID proprietário, commit remoto e commit instalado conforme a ação. Divergência vira `plano obsoleto` antes de qualquer transação.

Depois do processo nativo, uma nova consulta compara o commit instalado com o commit esperado ou confirma ausência na remoção. Saída com erro nunca vira sucesso: se a consulta mostra ausência de efeito, o resultado é falha terminal; se há efeito inesperado ou parcial, `partial_failure`; se a consulta é inconclusiva, `unknown`. Logs ficam em `/var/lib/unify/transactions/<operation>.flatpak.log` e recebem classificação limitada como `runtime_missing`, `network_interruption`, `disk_full`, `authorization_failed`, `remote_or_ref_missing` ou `provider_error`.

Flatpak 1.12/1.18 pode abortar em `remote-info`/`info` de remote local depois de emitir todos os campos estruturados, com a asserção `!success || error == NULL`. Somente essa assinatura exata é tolerada em consulta somente leitura; qualquer outra saída não zero é erro. Esse desvio não é usado para presumir sucesso de transação.

## Autorização e systemd

Operações `system` continuam usando `dev.unify.operation.install/update/remove/cancel` com política administrativa. Operações `user` usam ações distintas `dev.unify.operation.user.*`; a política as permite porque a instalação já pertence ao usuário, enquanto o serviço impõe a igualdade `owner_uid == UID do chamador`. Isso separa autorização administrativa de posse da instalação de usuário.

O serviço precisa `ProtectHome=false` para que a operação `flatpak/user` escreva na home do próprio usuário. `ProtectSystem=false` permanece necessário para Pacman/Flatpak system. A unidade continua com `KillMode=process`; transações Flatpak iniciadas não recebem timeout nem kill automático do Unify. Na validação Arch, operações de usuário executadas via `runuser` sob systemd emitiram avisos não fatais de `bwrap` sobre `/proc`; o resultado não foi aceito pelo aviso/saída, mas por nova consulta nativa do commit/instalação.

## Evidência e limites

A validação E2E usou VM QEMU/KVM Arch x86_64 descartável, Flatpak 1.18.6, remote local assinado com chave GPG descartável e runtime real `org.freedesktop.Platform/x86_64/25.08` do Flathub. Foram exercitados instalação usuário/sistema, atualização com nova permissão `filesystems=home`, remoção usuário/sistema, preservação de `~/.var/app`, plano obsoleto, runtime ausente, negação Polkit, rejeição de operação por UID diverso e ausência de serviço. Artefatos estão em `project/evidence/uni021/`.

Limites desta fatia: somente refs `app/`; instalações nomeadas não suportadas; busca implementada por listagem/filtro de refs do remote, não índice AppStream completo; permissões são as declaradas nos metadados Flatpak e não uma análise de segurança independente; falha parcial pós-mutação é reconciliada, mas não recebe rollback; não há GUI/CLI pública de lifecycle (UNI-029); validação adicional em outras distribuições ainda não qualifica essas plataformas.
