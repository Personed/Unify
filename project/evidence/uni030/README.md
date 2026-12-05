# UNI-030 — evidência GUI Wayland em Arch

Ambiente: VM Arch Linux x86_64 descartável reutilizada do projeto, GUI executando como UID 1000, Weston 15.0.1 backend DRM sobre `seatd`, GTK4/libadwaita nativos, `unifyd` systemd/D-Bus/Polkit ativo. Detalhes e hashes dos binários estão em `environment.txt`.

Fluxo real executado:

1. Busca Pacman por `^sl$` e detalhes de origem/escopo/versão (`01-catalog.png`).
2. Plano de instalação revisado com efeitos/dependência/precondições (`02-plan.png`).
3. Confirmação enviou operação real; acompanhamento/histórico IPC (`03-progress.png`, `04-terminal.png`).
4. Instalação confirmada: operação `op-ad1fb9a69e114ea0` terminou `SuccessConfirmed`; `pacman -Q sl` reportou `sl 5.05-6` (`gui-native.txt`, `gui-history.json`).
5. Inventário sem elevação e histórico durável (`05-installed.png`, `06-history.png`).
6. Segundo plano de remoção foi submetido com Polkit temporariamente negando a ação; a GUI reportou `autorizacao_negada` sem simular operação (`07-remove-plan.png`, `08-auth-error.png`).
7. Após restaurar a política descartável, a remoção real foi confirmada: operação `op-84ce89706e50f271` terminou `SuccessConfirmed`; `pacman -Q sl` passou a falhar com pacote ausente (`gui-history-final.json`, `gui-native-after-remove.txt`, `09-remove-result.png`).

Reprodução: `arch-wayland-e2e.sh` descreve o arranjo executado. Capturas são screendumps QEMU do framebuffer Wayland da VM. Limites: sem agente gráfico Polkit; sucesso autorizado usou política permissiva da VM descartável; a negação foi induzida deliberadamente; apenas Pacman/Arch recebeu E2E GUI nesta revisão.
