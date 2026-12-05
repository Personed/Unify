# Evidência UNI-025 — importação externa Pacman

Execução: `project/evidence/uni025/arch-e2e.sh` em VM QEMU/KVM descartável Arch Linux x86_64 com systemd, D-Bus, Polkit, Pacman 7.1.0/libalpm 16.0.1, bsdtar/libarchive 3.8.11, zstd 1.6.0, gpgv/GnuPG 2.4.9 e pacman-key reais. CLI executou como uid 1000 sem elevação; mutações passaram por `dev.unify.Manager1`/Polkit/journal. A VM usou repositório Pacman local descartável para a dependência `uni025-dep` e uma chave OpenPGP de teste importada/assinada localmente no chaveiro Pacman somente dessa VM.

Binários debug candidatos exatos usados na execução final:

- `unify` SHA-256 `7bb484ca929503ef1597491dfbfbc08477041cff2cad42d37176b2e19e038220`
- `unifyd` SHA-256 `15884fd53b6e679068701c3d940f0559120cdcde1414519d2fa3282419f9db14`

Resultados finais:

- Instalação externa `op-1f4c292b2db6e03b`: `SuccessConfirmed`, `unify-external-test 1.0-1` e dependência `uni025-dep 1.0-1` reconsultadas com `pacman -Q`.
- Upgrade externo `op-93223675bcd6de53`: `SuccessConfirmed`, `unify-external-test 1.1-1` reconsultado com `pacman -Q`.
- O plano explicitou arquivo local, SHA-256, origem HTTPS declarada, assinatura destacada verificada por `pacman-key`, confiança/limites, dependência direta, resolução `pacman -U --print` fingerprintada e scriptlets `post_install`, `post_upgrade` e `pre_remove`.
- Nenhum scriptlet executou durante planejamento; `post_install` apareceu somente após a transação nativa autorizada.
- Pacote e assinatura executados foram a cópia staged root-owned; os hashes staged conferem com os hashes planejados.
- Casos recusados antes de alterar o sistema: arquivo textual inválido como `.pkg.tar.zst`, pacote `aarch64` em host `x86_64`, assinatura corrompida, assinatura ausente, assinatura boa mas sem validade full/ultimate no chaveiro nativo e arquivo substituído depois do planejamento.

Artefatos principais estão em `arch-artifacts/`: `console.log`, fixtures reais assinados, planos/submissions JSON, hashes, saída `pacman -Q` e resumo. `install-submit.json` e `upgrade-submit.json` são a evidência terminal; `substitution-submit.json` mostra a substituição detectada.

Limites: uma VM Arch x86_64; chave de teste não é raiz de confiança do produto; a URL HTTPS é provenance declarada/revisada e não é baixada novamente; não há validação de derivados Arch, pacotes sem assinatura, outros formatos de compressão, rollback, reparo ou atomicidade entre providers.
