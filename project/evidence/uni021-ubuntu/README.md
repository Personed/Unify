# Evidência UNI-021 — Ubuntu 24.04 x86_64

Ambiente: VM QEMU/KVM descartável criada a partir de `ubuntu-24.04-server-cloudimg-amd64.img` com SHA-256 `04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94`. Sistema observado: Ubuntu 24.04.5 LTS, Flatpak 1.14.6, systemd, D-Bus e Polkit reais.

Procedimento: `unifyd` e `flatpak_contract_client` foram compilados da árvore cujo conteúdo é idêntico ao commit final `8bb1770` (`deb495f` e `8bb1770` têm a mesma árvore). O remote descartável `unify-e2e` era local, assinado com chave GPG Ed25519 descartável. A dependência `org.freedesktop.Platform/x86_64/25.08` veio do Flathub real. Nenhum remote foi alterado no host do desenvolvedor.

Resultados principais:

- busca user retornou somente `app/org.example.UnifyFlatpakFixture/x86_64/stable` em `search-user.json`;
- instalação user `op-5b70b5bb538a6e1b` terminou `SuccessConfirmed` e instalou o runtime real;
- instalação system `op-66b90f1fb56427b9` terminou `SuccessConfirmed` separadamente;
- atualização user `op-3cd8de10570f8a29` terminou `SuccessConfirmed`; o plano expôs `+ [Context] filesystems=home;` e o novo commit/metadata confirmou a permissão;
- remoção user `op-acd5dbee3e8f8430` terminou `SuccessConfirmed`, preservou `ubuntu-preserve-me` e não removeu a instalação system;
- remoção system `op-dbb1e0428049259e` terminou `SuccessConfirmed`;
- `journal.tsv` e `operations.sqlite3` mostram os cinco fluxos terminais confirmados por nova consulta;
- `native-comparisons.txt` mostra os aplicativos removidos e os runtimes remanescentes nos dois escopos.

Notas de harness: `full-run.log` termina com uma tentativa errada de copiar `/var/lib/unify/operations.db`; o nome real era `operations.sqlite3`. Isso ocorreu depois das cinco operações já confirmadas e foi corrigido manualmente na coleta, sem repetir nem alterar as transações. Os warnings `bwrap` sobre `/proc` em operações user também aparecem nesta plataforma e permanecem documentados como não fatais porque o resultado final foi confirmado nativamente.

Limites: uma VM x86_64 Ubuntu 24.04; remote fixture local; sem instalações nomeadas, rollback, índice AppStream completo, CLI pública, GUI ou qualificação Link-OS. Esta evidência complementa a VM Arch em `project/evidence/uni021/`; não qualifica Debian, Fedora, openSUSE ou derivados para lifecycle Flatpak.
