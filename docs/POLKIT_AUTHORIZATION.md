# Autorização Polkit por ação, chamador e plano

UNI-016 introduz a fronteira de autorização do serviço de sistema. Scanner, CLI e GUI continuam sem elevação; o IPC de sessão UNI-015 permanece um serviço sem privilégio e não é o executor de operações de sistema.

## Modelo implementado

- Ações Polkit de sistema: `dev.unify.operation.install`, `dev.unify.operation.update`, `dev.unify.operation.remove`, `dev.unify.operation.repair` e `dev.unify.operation.cancel`. A política candidata em `polkit/dev.unify.policy` exige `auth_admin` sem retenção por padrão. UNI-021 adiciona `dev.unify.operation.user.install/update/remove/cancel` para Flatpak no escopo `user`; UNI-026/027 usam a mesma família para importação, atualização e remoção de AppImage gerenciada do próprio usuário. UNI-028 não adiciona reparo em escopo user; providers user permanecem sem reparo executável. Essas ações distinguem posse da instalação de usuário de administração do sistema.
- O serviço de sistema é criado com `serve_system(Manager::new(...).with_polkit_authorization())`. Ele aceita `system` para operações administrativas e `flatpak/user`/`appimage/user` somente quando o plano carrega `owner_uid` igual ao UID real do chamador D-Bus; o modo de sessão continua apenas enfileirando no journal e não comprova execução privilegiada.
- A identidade inicial é o nome único D-Bus (`:1.x`) observado no cabeçalho. O serviço resolve esse nome com `GetConnectionUnixProcessID` e lê `/proc/<pid>/stat` para formar um sujeito `unix-process` com `pid` e `start-time`. UID, usuário ou autorização declarados pelo cliente não existem no contrato; campos desconhecidos, inclusive um hipotético `target_uid`, são rejeitados.
- Antes de enfileirar, o serviço calcula no lado confiável um SHA-256 sobre `plan_id`, provider, escopo, ação, `target_key` e `resource_key`. Esse fingerprint, o plano e o alvo são passados como detalhes a `CheckAuthorization`. Não há token/cache de aprovação no Unify: cada submissão exige uma nova verificação; alterar plano, alvo ou efeitos altera o fingerprint e não reutiliza a verificação anterior.
- Resultados internos distintos: `Authorized`, `Denied`, `ChallengeRequired`, `AgentUnavailable`, `Cancelled` e `Failed`. `polkit.dismissed=true` é classificado como cancelamento pelo usuário/agente. Erros de submissão preservam prefixos distintos como `authorization_denied`, `authorization_cancelled` e `authorization_agent_unavailable`.

## Fronteira de privilégios

Polkit rejeita chamadores não confiáveis que passam detalhes em `CheckAuthorization`; por isso o serviço autorizador precisa ser uid 0 ou dono declarado da ação. A configuração D-Bus candidata `dbus/dev.unify.Manager1.conf` permite que somente root possua `dev.unify.Manager1` e que usuários enviem chamadas ao serviço. O serviço não executa shell, flags livres, caminhos arbitrários nem comandos descobertos em metadados.

A verificação ocorre antes do enqueue e os executores de provider revalidam estado/capacidade no momento do despacho. Autorização não substitui replanejamento: alteração de estado ou efeitos invalida o plano. Esta entrega habilita os lifecycles APT, Pacman e Flatpak validados; demais providers e a GUI pública continuam fora do escopo.

## Reprodução descartável

Os testes reais usam uma política de teste que não deve coexistir com a política candidata nem ser instalada fora de ambiente descartável:

```sh
sudo install -m 0644 polkit/dev.unify.test.policy /usr/share/polkit-1/actions/dev.unify.test.policy
sudo install -m 0644 dbus/dev.unify.Manager1.conf /etc/dbus-1/system.d/dev.unify.Manager1.conf
sudo kill -HUP <pid do dbus-daemon de sistema>
sudo -E env PATH="$PATH" cargo test -p unify-ipc --test polkit real_polkit -- --nocapture
sudo -E env PATH="$PATH" cargo test -p unify-ipc --test polkit_service real_system -- --nocapture
```

A política de teste define update permitido, install negado e remove exigindo autenticação. Os testes criam clientes separados como uid 1000. Como esta VM não possui sessão loginctl (`loginctl` reporta `No sessions.`), a prova interativa usa um agente de teste root registrado para o `unix-process` do cliente: a primeira autenticação responde sucesso e a segunda retorna `org.freedesktop.PolicyKit1.Error.Cancelled`. Isso prova o protocolo real D-Bus/Polkit e os resultados positivo/cancelado, mas não substitui a validação futura de um agente gráfico em sessão Wayland real.
