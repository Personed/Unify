# Evidência UNI-036 — ciclo de vida Snap

Validação executada em VM QEMU/KVM descartável Ubuntu 24.04.5 x86_64 com systemd, D-Bus, Polkit e snapd 2.78 reais. A CLI rodou como uid 1000 sem elevação; instalação, refresh e remoção passaram por `dev.unify.Manager1` e snapd. Os hashes dos binários candidatos estão em `ubuntu-artifacts/binary-sha256.txt`.

Cenários cobertos por `ubuntu-e2e.sh`:

- catálogo Snap somente leitura;
- snapd parado/indisponível antes do planejamento;
- autorização Polkit negada antes do provider;
- instalação `hello-world@latest/stable` com restart de `unifyd` durante `provider_started` e reconciliação;
- preservação nativa de dados: remoção terminou `PartialFailure`, arquivo permaneceu byte a byte idêntico e snapshot automático snapd foi registrado;
- remoção sem `purge` confirmada depois da limpeza descartável do artefato artificial de teste;
- atualização real da revisão 27 para a revisão estável observada no canal explícito;
- plano obsoleto rejeitado antes da transação;
- recusa de snap tipo `os`/base e canal com branch;
- change externa de remoção no snapd sem intercalação de mutação do Unify.

Limites: uma VM Ubuntu 24.04 x86_64; política Polkit descartável usava `yes` fora do cenário de negação, portanto não prova agente gráfico interativo. A amostra de daemon ocupado não capturou a operação ainda `queued` dois segundos depois porque a change externa foi curta; o resultado final `Failed`/plano obsoleto e o histórico snapd mostram que a mutação do Unify não foi intercalada. Não há rollback, reparo, classic/base/branches, `.snap` local nem atomicidade entre providers.
