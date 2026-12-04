# Evidência UNI-021 — Flatpak lifecycle

Ambiente: VM QEMU/KVM Arch Linux x86_64 descartável, Flatpak 1.18.6, `unifyd` em systemd/D-Bus/Polkit reais. Remote local `unify-fp` assinado com chave GPG descartável; runtime real `org.freedesktop.Platform/x86_64/25.08` resolvido pelo Flatpak a partir do Flathub.

Principais artefatos:

- `user-install-*`: instalação user confirmada; log mostra runtime e app instalados.
- `user-update-permission-*`: atualização user confirmada; plano contém `flatpak_permission_change` para `[Context] filesystems=home;`.
- `system-install-*`/`system-remove-*`: mesma ref no escopo system, confirmada e removida sem alterar o escopo user.
- `user-remove-*` + `native-comparisons.txt`: remoção user confirmada e marcador `preserve-me` em `~/.var/app` preservado.
- `system-update-missing-runtime-*` + log: runtime inexistente resultou em `failed`/`runtime_missing`, sem mudança de commit.
- `user-install-stale-*`: alteração do commit remoto antes do despacho rejeitou o plano sem transação.
- `authorization.txt`: Polkit negou instalação user com política alterada para `no`; root também foi impedido de operar plano `flatpak/user` pertencente ao UID 1000.
- `service-absence.txt`: com `unifyd` parado, D-Bus retornou `ServiceUnknown`.
- `journal.tsv`: estados finais e reconciliação registrados no journal.

Limites: evidência de uma VM Arch x86_64; fixture local assinada; não qualifica derivados, outras distribuições, instalações nomeadas ou release.
