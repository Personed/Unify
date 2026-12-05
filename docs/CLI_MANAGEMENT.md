# CLI de gerenciamento — UNI-029

A CLI pública continua sem elevação. Planejamento e buscas usam somente consultas de leitura dos backends nativos. Toda execução mutável é serializada em um plano versionado e enviada por `SubmitPlannedOperation` ao serviço `dev.unify.Manager1` no barramento de sistema; não há atalho de CLI que execute transação de sistema fora do serviço, do journal ou da autorização Polkit.

## Fluxo obrigatório

1. Selecione explicitamente provider, escopo quando existir, origem e instalação/artefato.
2. Gere o plano com `unify plan` e revise alvo, efeitos, precondições e expiração.
3. Envie o plano com `unify submit PLANO --yes` somente após revisar esses campos.
4. Acompanhe ou reconecte a operação durável com `unify operation wait OP_ID`.
5. Se ainda não começou o provider, cancele com `unify operation cancel OP_ID`.

`unify plan` não executa mutação. `unify submit` exige confirmação vinculada ao `plan.id` e ao `effects_fingerprint`; em modo não interativo a ausência de `--yes` retorna `invalid_usage` antes de qualquer contato com o serviço. Em terminal interativo sem `--yes`, a CLI mostra o plano e exige digitar o identificador exato. Um plano expirado é rejeitado antes da submissão. A chave idempotente padrão é única por invocação da CLI para não confundir intenções distintas com a mesma forma de plano. Um automação que precise repetir com segurança uma submissão incerta deve persistir e informar a mesma `--idempotency-key`; o serviço deduplica somente quando todos os campos da operação coincidem.

`unify submit --wait` e `unify operation wait` retornam estados terminais `SuccessConfirmed`, `Failed`, `Cancelled` ou `PartialFailure`. `SuccessConfirmed` é o único resultado tratado como sucesso. O array `progress` registra transições `status/phase` observadas; `ipc_unavailable` registra indisponibilidade transitória durante a espera. O timeout não cancela a operação: reconecte com o mesmo identificador. A view IPC pública expõe identificador, fase, estado, cancelamento, chave idempotente e `outcome_detail` quando presente; providers assíncronos como Snap podem atualizar esse detalhe com o resumo da change/tarefas enquanto executam.

## Catálogo

```sh
# APT system: consulta apt-cache nativa, sem mutação
unify --json catalog apt TERMO

# DNF/RPM system: consulta dnf nativa, sem mutação
unify --json catalog dnf TERMO

# Zypper/RPM system: consulta zypper nativa, sem mutação
unify --json catalog zypper TERMO

# Snap system: consulta a loja pelo snapd, sem mutação
unify --json catalog snap TERMO

# Pacman system: consulta sync nativa, sem mutação
unify --json catalog pacman TERM

# Flatpak: escopo e remote são obrigatórios; resultado são refs completas
unify --json catalog flatpak --scope user REMOTE TERM
unify --json catalog flatpak --scope system REMOTE TERM
```

A busca Flatpak filtra refs completas presentes no remote. Ela não é um índice AppStream completo nem resolve nomes ambíguos. Pacman pesquisa o catálogo sync configurado da máquina; a CLI não instala nada durante a busca.

## Planos implementados

```sh
# DNF/RPM system em Fedora tradicional validado; pacote pode ser nome ou nome:arquitetura
unify --json plan dnf install PACOTE[:ARQUITETURA] > plano.json
unify submit plano.json --yes --wait

# Zypper/RPM system em openSUSE Leap 16.0 tradicional validado; pacote pode ser nome ou nome:arquitetura
unify --json plan zypper install PACOTE[:ARQUITETURA] > zypper-install.json
unify --json plan zypper update PACOTE[:ARQUITETURA] > zypper-update.json
unify --json plan zypper remove PACOTE[:ARQUITETURA] > zypper-remove.json

# APT system em Ubuntu/Debian tradicionais validados; pacote pode ser nome ou nome:arquitetura
unify --json plan apt install PACOTE[:ARQUITETURA] > apt-install.json
unify --json plan apt update PACOTE[:ARQUITETURA] > apt-update.json
unify --json plan apt remove PACOTE[:ARQUITETURA] > apt-remove.json

# Snap system em Ubuntu tradicional validado; canal explícito é obrigatório
unify --json plan snap install NOME@TRILHA/RISCO > snap-install.json
unify --json plan snap update NOME@TRILHA/RISCO > snap-update.json
unify --json plan snap remove NOME@TRILHA/RISCO > snap-remove.json

# Pacman, sempre escopo system porque o backend é o sistema nativo
unify --json plan pacman install PACOTE > pacman-install.json
unify --json plan pacman update PACOTE > pacman-update.json
unify --json plan pacman update-system > pacman-update-system.json
unify --json plan pacman remove PACOTE > pacman-remove.json
unify --json plan pacman repair-sync-database > pacman-repair-sync.json
unify --json plan pacman import-external /caminho/abs/pacote.pkg.tar.zst --origin-url https://ORIGEM/pacote.pkg.tar.zst --sha256 DIGEST > pacman-external.json

# Flatpak exige escopo, remote e ref completa app/id/arquitetura/branch
unify --json plan flatpak --scope user install REMOTE app/ID/ARCH/BRANCH > flatpak-install.json
unify --json plan flatpak --scope user update REMOTE app/ID/ARCH/BRANCH > flatpak-update.json
unify --json plan flatpak --scope user remove REMOTE app/ID/ARCH/BRANCH > flatpak-remove.json
# o mesmo formato vale para --scope system

# AppImage gerenciada do usuário atual
unify --json plan appimage install CAMINHO.AppImage > appimage-install.json
unify --json plan appimage update DIGEST_ATUAL DIGEST_NOVO --file NOVO.AppImage > appimage-update.json
unify --json plan appimage update DIGEST_ATUAL DIGEST_NOVO --url https://HOST/NOVO.AppImage > appimage-update-url.json
unify --json plan appimage remove DIGEST > appimage-remove.json
```

A saída `--json` de `plan` é o envelope público da CLI e contém `data.plan`. `unify submit` aceita esse envelope, um objeto `{ "plan": ... }` ou um plano serializado diretamente. O plano é a prova de seleção: Snap usa nome/canal explícitos, revisão/confinement/publisher reportados pelo snapd/loja e fingerprint do estado consultado; Zypper usa pacote/arquitetura exatos, edição/repositório nativos e fingerprint da solução `zypper --dry-run`; DNF usa pacote/arquitetura exatos, NEVRA canônico e fingerprint da solução `dnf --assumeno`; APT usa pacote/arquitetura exatos e fingerprint da solução `apt-get --simulate`; Pacman usa pacote exato; importação externa Pacman usa caminho absoluto `.pkg.tar.zst`, digest SHA-256, assinatura destacada validada pelo chaveiro nativo, origem HTTPS explícita e fingerprint da resolução `pacman -U --print`; Flatpak usa remote/ref/escopo exatos e `owner_uid` para user; AppImage usa digest SHA-256 e origem `filehex:`/`urlhex:` byte-exata. Nomes amigáveis não selecionam instalações mutáveis.

## Diagnóstico e reparo limitado

```sh
unify --json diagnose
unify --json plan pacman repair-sync-database > pacman-repair-sync.json
unify --json plan pacman import-external /caminho/abs/pacote.pkg.tar.zst --origin-url https://ORIGEM/pacote.pkg.tar.zst --sha256 DIGEST > pacman-external.json
unify --json submit pacman-repair-sync.json --yes --wait
```

`unify diagnose` é read-only e separa inventário, instalação do provider, fonte/remotes e serviço IPC. A matriz normativa está em `docs/PROVIDER_REPAIR_MATRIX.md`. Nesta revisão o único reparo mutável implementado é o refresh da base sync Pacman quando ausente/obsoleta; ele usa `pacman -Sy` no serviço autorizado, altera somente os índices sync declarados no plano e não altera pacotes instalados. Não há rollback do estado anterior nem reparo para Flatpak, AppImage, APT, DNF, Zypper ou Snap.

## Execução e acompanhamento

```sh
unify --json submit pacman-install.json --yes > submit.json
OP=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["data"]["submission"]["operation_id"])' < submit.json)
unify --json operation get "$OP"
unify --json operation wait "$OP" --timeout-secs 600
unify --json operation cancel "$OP"   # somente antes do início do provider
unify --json submit pacman-install.json --yes --wait --timeout-secs 600
```

`submit` sem `--wait` retorna após a submissão durável. Isso não significa sucesso da transação. `wait` pode ser repetido e é o modo de reconexão depois de fechar o terminal, perder a CLI ou observar indisponibilidade transitória do serviço. `cancel` passa pela mesma autorização Polkit vinculada ao alvo e só é aceito conforme a capacidade da fase; uma transação nativa já iniciada não é morta pela CLI.

## Erros e comandos indisponíveis

Com `--json`, todas as respostas usam o envelope `unify.cli` v1. Falhas antes da submissão têm `data:null` e código 2 para entrada/política inválida ou 3 para falha fatal de ambiente/serviço. Se o executável nativo necessário estiver ausente, a busca/planejamento falha com `provider_tool_missing` e informa que nenhuma operação foi enviada. Se o serviço IPC estiver ausente, a submissão falha com `provider_service_unavailable`. Se a autorização for negada, o erro é `provider_authorization_denied`. Planos de providers/escopos sem execução CLI validada falham antes do IPC com `invalid_usage` e a mensagem “não possui execução CLI validada”.

## Limites

- Providers implementados nesta CLI: Snap system na plataforma validada de UNI-036, Zypper system na plataforma validada de UNI-035, DNF system na plataforma validada de UNI-034, APT system nas plataformas validadas de UNI-033, Pacman system, Flatpak user/system e AppImage gerenciada user. Demais providers/escopos não listados permanecem sem execução CLI validada nesta revisão.
- A CLI não executa AppImages nem comandos `Exec` descobertos.
- A transação concreta continua pertencendo ao backend nativo e ao serviço já validados em UNI-020, UNI-021, UNI-025, UNI-026, UNI-027, UNI-033, UNI-034, UNI-035 e UNI-036. As garantias APT estão em `docs/APT_LIFECYCLE.md`, as DNF em `docs/DNF_LIFECYCLE.md` e a importação Pacman externa em `docs/PACMAN_EXTERNAL_IMPORT.md`.
- Rollback público, operações compostas entre providers e atomicidade global continuam indisponíveis. O reparo Pacman é limitado à base sync e não é rollback de aplicações.

## Histórico e reconexão

`unify operation list --limit N` consulta até 100 operações recentes pelo serviço IPC, sem ler o journal diretamente como usuário. `get`, `wait` e `cancel` continuam disponíveis para reconexão, acompanhamento e cancelamento limitado.
