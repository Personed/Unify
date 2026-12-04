# UNI-028 — evidência Arch de diagnóstico e reparo limitado

## Ambiente e binários

- VM descartável Arch Linux x86_64, systemd/D-Bus/Polkit reais, acesso em `127.0.0.1:10022`.
- Binários release/strip instalados na VM durante a validação:
  - `unify`: `e4b67af49534df1db241faa4470fb32cacd7af559b3be12257ebc58d2bd0f7d8`
  - `unifyd`: `18f7eadfead5c0cc9331d262d4b84af52828a91bcc47488ef982d4830e2356ce`
- A VM descartável não tinha agente Polkit interativo. A primeira submissão falhou com `agente_autenticacao_ausente`; para a execução real a política local da VM foi alterada somente na ação `dev.unify.operation.repair` de `auth_admin` para `yes`. Isso valida o caminho IPC/Polkit/journal/executor em ambiente descartável, mas não substitui prova de agente gráfico interativo.

## Cenário executado

1. `pacman -Qq` e o marcador `/home/arch/uni028-preserved.txt` foram preservados em `packages-before.txt` e `marker-before.sha256`.
2. Os três arquivos `.db` de `/var/lib/pacman/sync` foram copiados para backup root e removidos, simulando base sync ausente. Nenhum lock nativo foi removido.
3. `unify --json diagnose` classificou Pacman como instalação `ok`, fonte `degraded` com “base sync ausente”, reparo `requires_authorization` e rollback `not_guaranteed` (`diagnose-missing.json`). Flatpak user/system apareceram como somente diagnóstico e `repair=unsupported`.
4. `unify --json plan pacman repair-sync-database` gerou `repair-plan.json` com ação `repair`, alvo `pacman-sync-database`, fingerprint de estado, efeito `pacman_sync_database_refresh` e efeito `rollback_not_guaranteed`.
5. `unify --json submit repair-plan.json --yes --wait` criou `op-58d4d079f98bfaad` e terminou `SuccessConfirmed` (`submit.json`). O log nativo `repair-transaction.log` mostra somente sincronização das bases `unify-e2e`, `core` e `extra`.
6. Após a operação havia novamente três `.db`; `packages-before.txt` e `packages-after.txt` são idênticos (`cmp` retornou 0), demonstrando que nenhum pacote instalado foi alterado. O marcador do usuário permaneceu com SHA-256 `d4383fc33176254b2abac7cb3c14bcaae5701681537db3d69adf740b1feb1b9c`.
7. A ressubmissão do mesmo plano com nova chave idempotente criou `op-230f33051a3b21f1` e terminou `Failed` porque o fingerprint da base sync já não correspondia; isso demonstra rejeição de plano obsoleto (`submit-stale.json`).
8. `diagnose-after.json` voltou a classificar a fonte Pacman como `ok` e manteve explícito que rollback não é garantido.

## Comandos principais executados na VM

```sh
unify --json diagnose
unify --json plan pacman repair-sync-database
unify --json submit repair-plan.json --yes --wait --timeout-secs 180
unify --json submit repair-plan.json --yes --wait --timeout-secs 60
pacman -Qq | sort
cmp packages-before.txt packages-after.txt
sha256sum /home/arch/uni028-preserved.txt /var/lib/pacman/sync/*.db
```

## Limites da evidência

- Cobertura real de reparo somente para base sync Pacman em Arch tradicional x86_64.
- O reparo não é rollback, não reinstala pacotes, não corrige a base local e não compõe transações com outros providers.
- Flatpak/AppImage/APT/DNF/Zypper/Snap permanecem sem reparo mutável; suas linhas de diagnóstico são evidência de indisponibilidade explícita, não de suporte de reparo.
