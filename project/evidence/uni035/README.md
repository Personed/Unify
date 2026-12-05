# Evidência UNI-035 — ciclo de vida Zypper/RPM openSUSE

`opensuse-e2e.sh` é o harness reproduzível executado em uma VM QEMU/KVM descartável openSUSE Leap 16.0 x86_64 com systemd, D-Bus, Polkit, Zypper 1.14.101, libzypp 17.38.16 e RPM 4.20.1 reais. A CLI roda como usuário sem elevação; toda mutação passa por `dev.unify.Manager1`, journal e Polkit. Os pacotes `unify-zyppertest`, `unify-zypperdep`, fixtures de conflito e `unify-zypperrestart` são RPMs reais construídos durante a execução e publicados em repositório local descartável.

Cenários cobertos:

- catálogo Zypper read-only;
- instalação real com dependência, preservando edição, arquitetura, repositório, efeitos e fingerprint da resolução;
- atualização real 1.0→2.0 com dependência;
- remoção real sem apagar dados fora da posse do pacote;
- conflito explícito entre fixtures recusado no planejamento;
- lock nativo `/run/zypp.pid` sondado sem remoção enquanto a operação permanece enfileirada;
- plano obsoleto rejeitado;
- autorização Polkit negada antes do provider;
- restart forçado do serviço durante uma transação RPM lenta e reconciliação posterior;
- journal SQLite, logs nativos por transação e hashes dos artefatos/binários.

Limites da evidência: uma VM openSUSE Leap 16.0 Minimal x86_64; não qualifica Tumbleweed, SLES, outras arquiteturas, derivados, MicroOS/transactional-update, reparo, rollback, instalação de `.rpm` solto nem agente gráfico interativo. A política Polkit de teste é alterada para `yes` fora do cenário de negação.
