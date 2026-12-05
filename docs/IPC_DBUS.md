# IPC D-Bus tipado e versionado

UNI-015 define o IPC `dev.unify.Manager1` em `/dev/unify/Manager1`. O serviço não oferece shell, comando arbitrário, caminho privilegiado arbitrário nem parâmetros livres de gerenciador.

## Contrato

Versão atual: `1`. Mensagens JSON têm limite de 64 KiB. Campos textuais são limitados e rejeitam caracteres de controle. Campos desconhecidos são rejeitados. `schema_version` diferente de 1 é erro de compatibilidade; consumidores devem usar `Ping`.

| Método | Entrada | Saída | Uso |
|---|---|---|---|
| `Ping` | `u16 schema_version` | `u16 min(cliente, serviço)` | Negociação de versão. |
| `SubmitOperation` | `s` JSON `SubmitOperationRequest` | `s` JSON `SubmitOperationReply` | Enfileira metadados legados sem payload executável; não é suficiente para lifecycle Pacman. |
| `SubmitPlannedOperation` | `s` JSON `SubmitPlannedOperationRequest` | `s` JSON `SubmitOperationReply` | Enfileira um `OperationPlan` completo e confirmado para execução suportada. |
| `CancelOperation` | `s operation_id` | `s` JSON `CancelOperationReply` | Cancela antes do início do provider; não mata transação nativa em andamento. |
| `GetOperation` | `s operation_id` | `s` JSON `OperationView` | Consulta estado persistido, incluindo `outcome_detail` quando presente. |

`SubmitPlannedOperationRequest` contém `schema_version`, `idempotency_key`, `plan`, `confirmation` e `resource_key`. O plano precisa estar íntegro, dentro da validade, ter alvo seguro e pertencer ao recurso informado. `confirmation.plan_id` e `confirmation.effects_fingerprint` precisam corresponder exatamente ao plano; alteração de efeitos exige nova confirmação. Não há shell nem comando; para Flatpak/AppImage user, `owner_uid` existe somente dentro do alvo estruturado e é comparado ao UID real observado no barramento. A identidade do chamador registrada na resposta é o nome único fornecido pelo barramento (`:1.x`), não um valor declarado pelo cliente.

Uma vez que a conexão cai, o cliente reenvia a mesma `idempotency_key`; o serviço retorna o mesmo `operation_id` com `duplicate=true`. Reutilizar a chave com outro plano, alvo ou efeitos é conflito `idempotency_key_reuse`.

## Autorização e execução

No serviço de sistema, a submissão verifica Polkit antes de enfileirar, conforme [POLKIT_AUTHORIZATION.md](POLKIT_AUTHORIZATION.md). Além de `install`, `update` e `remove`, a ação `dev.unify.operation.cancel` autoriza cancelamento. O fingerprint autorizado inclui os efeitos serializados do plano executável.

UNI-020 conecta operações planejadas de `pacman/system` ao executor Pacman descrito em [PACMAN_LIFECYCLE.md](PACMAN_LIFECYCLE.md). UNI-021 conecta `flatpak/system` e `flatpak/user/<uid>` ao executor descrito em [FLATPAK_LIFECYCLE.md](FLATPAK_LIFECYCLE.md). UNI-026 conecta `appimage/user/<uid>` ao executor descrito em [APPIMAGE_LIFECYCLE.md](APPIMAGE_LIFECYCLE.md). Cada executor revalida o plano contra o estado verificável no momento do despacho; plano expirado ou estado alterado é rejeitado sem executar mutação. UNI-036 conecta `snap/system` ao executor snapd descrito em [SNAP_LIFECYCLE.md](SNAP_LIFECYCLE.md); `outcome_detail` pode expor o resumo da change/tarefas enquanto a operação está ativa. Demais providers permanecem sem lifecycle. Os binários `pacman_contract_client`, `flatpak_contract_client` e `appimage_contract_client` são ferramentas de contrato/validação que montam e submetem planos reais; a CLI pública de catálogo/execução é escopo posterior de UNI-029.

## Limites

O IPC não prova disponibilidade de um agente gráfico Polkit e não substitui a revalidação nativa. O modo de sessão usado em testes continua sem elevação e não é evidência de lifecycle privilegiado. Cancelamento durante `provider_transaction` é recusado nesta fatia; a transação pertence ao provider nativo e seu resultado é reconciliado por nova consulta.

## Histórico limitado

`ListOperations(limit)` retorna JSON versionado com no máximo 100 operações recentes do journal, incluindo provider, escopo, ação, alvo, status, fase, cancelamento e detalhe. O método é de leitura e usa o serviço como fronteira de acesso; clientes não precisam abrir o SQLite diretamente. UNI-030 consome esse contrato na GUI.
