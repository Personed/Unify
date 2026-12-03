# Unify Progress

Review date: 2026-12-03. Changes are based on revision 70d6a5d.

## Implemented with evidence
- Rust workspace with core, providers, inventory, and CLI.
- scan, list, info, SQLite initial migration and per-source snapshots.
- Read-only RPM, dpkg, Pacman, Flatpak queries.
- Passive AppImage header discovery.
- AppStream and exact TOML identity mapping.
- Parser, identity, CLI, persistence, rollback-retention tests.
- Concurrent SQLite writer and forced process termination recovery tests for source snapshots.
- Real bash inventory smoke on Fedora, Ubuntu, and Arch containers.
- Real Flatpak fixture installed and inventoried in Ubuntu container.
- GitHub Actions matrix for Ubuntu, Fedora, Arch.
- `unify providers` reports executable presence and the full explicit provider capability contract in text and JSON.
- Full fmt, all-features clippy, 26 locked all-features tests, and release build pass after provider status and SQLite recovery tests were added.

## Partial
- Native queries verified in base images. Full Fedora and Arch dependency provisioning has not been verified in this environment.
- CI is configured. Remote run `70d6a5d` passed Ubuntu and Fedora but failed Arch during the Flatpak fixture because Accounts D-Bus could not launch, and failed openSUSE because the image lacked `dbus-daemon`. The pending fix runs Flatpak end to end only on Ubuntu and starts the system bus only there; native inventory smoke still runs in every matrix entry.
- AppStream reads local and explicit catalogs. There is no signed source registry.
- The provider API now explicitly declares discovery, search, information, update checks, install, update, remove, diagnosis, repair, rollback, and integrity. Existing providers mark unsupported operations Unsupported. `unify providers` exposes this contract to users.
- Local search by app name, identity, source, and native locator is implemented. It searches the saved inventory, not a remote catalog.
- Read-only Zypper XML parser and openSUSE/SLES detection are implemented and fixture-tested.
- Read-only Snap JSON provider and AppStream package-name resolution are implemented and fixture-tested. Native Snap daemon smoke remains pending because Snap is unavailable in this environment.
- Distribution detection now identifies Mint, Zorin, CachyOS, Manjaro, Fedora Atomic variants, and booted Fedora OSTree systems. Parser fixtures pass, while native lifecycle compatibility remains unvalidated. The CI matrix includes openSUSE Leap 16.0. Native openSUSE Leap 16.0 inventory smoke returned 115 installed package records and successfully queried Bash details. Mirrors returned 403 and Zypper exit status 106. Zypper still emitted the installed-only results, which the provider parsed.

## Pending
See docs/superpowers/plans/2026-12-03-unify-v1.md. No install, update, import, repair, removal, daemon, or UI feature is ready for users.

## Next action
Add SQLite schema/state diagnostics and measure resource use on a reproducible inventory size before implementing lifecycle writes.
