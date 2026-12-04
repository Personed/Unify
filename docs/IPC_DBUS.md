# IPC D-Bus tipado e versionado

UNI-015 define o IPC de sessão `dev.unify.Manager1` em `/dev/unify/Manager1`. O serviço é executado sem elevação e não oferece shell, comando arbitrário ou caminho privilegiado arbitrário.

## Contrato

Versão atual: `1`. Mensagens JSON têm limite de 64 KiB. Campos textuais são obrigatórios, limitados a 256 bytes lógicos e rejeitam caracteres de controle. Campos desconhecidos são rejeitados. `schema_version` diferente de 1 é erro de compatibilidade; consumidores devem usar `Ping`.

| Método | Entrada | Saída | Erros |
|---|---|---|---|
| `Ping` | `u16 schema_version` | `u16 min(cliente, serviço)` | `InvalidArgs` para versão zero |
| `SubmitOperation` | `s` JSON `SubmitOperationRequest` | `s` JSON `SubmitOperationReply` | `InvalidArgs` para mensagem malformada/versão/campo inseguro; `Failed` para conflito ou journal indisponível |
| `GetOperation` | `s operation_id` | `s` JSON `OperationView` | `InvalidArgs` para ID inválido; `Failed` para inexistente/indisponível |

`SubmitOperationRequest` contém `schema_version`, `idempotency_key`, `plan_id`, `provider`, `scope`, `action`, `target_key` e `resource_key`. Não há campo de UID, usuário alvo nem comando. A identidade do chamador registrada na resposta é o nome único fornecido pelo barramento (`:1.x`), não um valor declarado pelo cliente. Uma vez que a conexão cai, o cliente reenvia a mesma `idempotency_key`; o serviço retorna o mesmo `operation_id` com `duplicate=true`, permitindo reconexão/consulta sem repetir a operação.

## Limites atuais

O IPC apenas enfileira operações no journal UNI-014 e não executa lifecycle. No serviço de sessão, usado sem elevação, não há autorização administrativa. No serviço de sistema com `with_polkit_authorization`, `SubmitOperation` verifica Polkit antes de enfileirar conforme [POLKIT_AUTHORIZATION.md](POLKIT_AUTHORIZATION.md). A integração systemd e o executor nativo continuam sem evidência. O contrato pode evoluir de forma aditiva dentro da mesma versão; mudanças de tipo, significado ou remoção exigem nova versão.
