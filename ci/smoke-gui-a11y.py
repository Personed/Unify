#!/usr/bin/env python3
"""Confere o foco da GUI via AT-SPI em um Weston descartável."""
import os
import re
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

import pyatspi


def wait_for(probe, description):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if result := probe():
            return result
        time.sleep(0.1)
    raise AssertionError(description)


def walk(node):
    if node is None:
        return
    yield node
    for child in node:
        yield from walk(child)


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def x11_window(log):
    if not log.is_file():
        return None
    output = log.read_text(encoding="utf-8", errors="replace")
    match = re.search(r"\bx11 output \d+x\d+, window id (\d+)\b", output)
    return match[1] if match else None


def main(binary):
    with tempfile.TemporaryDirectory(prefix="unify-a11y-") as workspace:
        with ExitStack() as stack:
            runtime = Path(workspace)
            environment = dict(
                os.environ, XDG_RUNTIME_DIR=workspace, WAYLAND_DISPLAY="unify-a11y",
                GDK_BACKEND="wayland", GSK_RENDERER="cairo", GTK_A11Y="atspi",
            )
            cli = runtime / "unify-fixture"
            cli.write_text("#!/bin/sh\nexit 1\n")
            cli.chmod(0o700)
            environment["UNIFY_CLI"] = str(cli)
            for key in ("CONFIG", "CACHE", "DATA", "STATE"):
                environment[f"XDG_{key}_HOME"] = str(runtime / key.lower())

            weston_log = runtime / "weston.log"
            weston = subprocess.Popen(
                ["weston", "--backend=x11-backend.so", "--shell=kiosk-shell.so",
                 "--use-pixman", "--no-config", "--idle-time=0",
                 "--socket=unify-a11y", "--width=1200", "--height=800", f"--log={weston_log}"],
                env=environment,
            )
            stack.callback(stop, weston)
            wait_for((runtime / "unify-a11y").is_socket, "Weston não criou o socket Wayland")

            gui = subprocess.Popen([binary], env=environment)
            stack.callback(stop, gui)

            def frame():
                for application in pyatspi.Registry.getDesktop(0):
                    for child in application:
                        if child is not None and child.name == "Unify":
                            return child
                return None

            window = wait_for(frame, "Unify não apareceu na árvore AT-SPI")

            weston_window = wait_for(lambda: x11_window(weston_log), "Janela X11 do Weston ausente")
            subprocess.run(["xdotool", "windowfocus", "--sync", weston_window], check=True, timeout=5)

            def key(keys):
                subprocess.run(["xdotool", "key", keys], check=True, timeout=5)

            def expect_focus(label):
                def focused_names():
                    return [
                        node.name for node in walk(window)
                        if node.getState().contains(pyatspi.STATE_FOCUSED)
                    ]

                wait_for(
                    lambda: label in focused_names(),
                    f"Foco AT-SPI esperado em {label}",
                )
                print(f"Foco AT-SPI · {label}", flush=True)

            key("ctrl+f")
            expect_focus("Buscar no catálogo")
            key("shift+Tab")
            expect_focus("Repositório Flatpak")
            key("shift+Tab")
            expect_focus("Escopo da instalação")
            key("shift+Tab")
            expect_focus("Provedor do catálogo")
            key("Tab")
            expect_focus("Escopo da instalação")


if __name__ == "__main__":
    main(sys.argv[1])
