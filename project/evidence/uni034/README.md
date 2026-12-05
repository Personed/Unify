# Evidência UNI-034 — ciclo de vida DNF/RPM Fedora

`fedora-e2e.sh` é o harness reproduzível executado em uma VM QEMU/KVM descartável Fedora Linux 44 Cloud Edition x86_64 com systemd, D-Bus, Polkit, dnf5 e RPM reais. A CLI roda como usuário sem elevação; toda mutação passa por `dev.unify.Manager1`, journal e Polkit. Os pacotes `unify-dnftest`, `unify-dnfdep`, fixtures de conflito e `unify-dnfrestart` são RPMs reais construídos durante a execução e publicados em repositório local descartável.

Cenários cobertos:

- catálogo DNF read-only;
- instalação real com dependência, preservando NEVRA, repositório, efeitos e fingerprint da resolução;
- atualização real 1.0→2.0 com dependência;
- remoção real sem apagar dados fora da posse do pacote;
- conflito explícito entre fixtures;
- lock fcntl do repositório de sistema DNF sondado sem remoção enquanto a operação permanece enfileirada;
- plano obsoleto rejeitado;
- autorização Polkit negada antes do provider;
- restart forçado do serviço durante uma transação RPM lenta e reconciliação posterior;
- journal SQLite, logs nativos por transação e hashes dos artefatos/binários.

Limites da evidência: uma VM Fedora Cloud x86_64; não qualifica Workstation/Server, outras arquiteturas, derivados, Fedora Atomic/bootc/rpm-ostree, reparo, rollback, instalação de `.rpm` solto nem agente gráfico interativo. A política Polkit de teste é alterada para `yes` fora do cenário de negação.
