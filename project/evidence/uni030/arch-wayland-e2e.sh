#!/usr/bin/env bash
# Reprodutor operacional da evidência manual UNI-030. Deve ser executado pelo
# mantenedor da VM descartável; não é um teste unitário nem substitui as capturas.
set -euo pipefail
: "${VM_SSH:?ex: ssh -i key -p 10022 arch@127.0.0.1}"
$VM_SSH 'sudo pacman -S --noconfirm --needed gtk4 libadwaita weston seatd ydotool'
$VM_SSH 'sudo -n nohup seatd -g arch >/tmp/seatd.log 2>&1 & sleep 1; export LIBSEAT_BACKEND=seatd; nohup weston --backend=drm --socket=wayland-drm >/tmp/weston-drm.log 2>&1 &'
$VM_SSH 'WAYLAND_DISPLAY=wayland-drm XDG_RUNTIME_DIR=/run/user/1000 UNIFY_CLI=/usr/bin/unify nohup /home/arch/unify-gui >/tmp/gui-drm.log 2>&1 &'
# A interação manual registrada usou ydotool: foco inicial na busca, texto ^sl$,
# Enter, Ctrl+I, Enter para confirmar. As capturas foram feitas pelo monitor QEMU
# com `screendump`; os artefatos versionados preservam as telas e consultas JSON.
