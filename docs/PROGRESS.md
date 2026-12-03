# Unify Progress

Review date: 2026-12-03. Inspected revision: c326a10.

## Implemented with evidence
- Rust workspace with core, providers, inventory, and CLI.
- scan, list, info, SQLite initial migration and per-source snapshots.
- Read-only RPM, dpkg, Pacman, Flatpak queries.
- Passive AppImage header discovery.
- AppStream and exact TOML identity mapping.
- Parser, identity, CLI, persistence, rollback-retention tests.
- Real bash inventory smoke on Fedora, Ubuntu, and Arch containers.
- Real Flatpak fixture installed and inventoried in Ubuntu container.
- GitHub Actions matrix for Ubuntu, Fedora, Arch.
- Current fmt, clippy with all targets/features, locked all-features tests, and locked release build passed before the Zypper batch. Complete fmt, all-features clippy, 18 locked all-features tests, release build, shell syntax, and workflow lint all pass after this batch.

## Partial
- Native queries verified in base images. Full Fedora and Arch dependency provisioning has not been verified in this environment.
- CI is configured, remote workflow has not been observed in this run.
- AppStream reads local and explicit catalogs. There is no signed source registry.
- Provider capabilities are partial. Current implementations are read-only.
- Local search by app name, identity, source, and native locator is implemented. It searches the saved inventory, not a remote catalog.
- Read-only Zypper XML parser and openSUSE/SLES detection are implemented and fixture-tested. The CI matrix includes openSUSE Leap 16.0. Native openSUSE Leap 16.0 inventory smoke returned 115 installed package records and successfully queried Bash details. Mirrors returned 403 and Zypper exit status 106. Zypper still emitted the installed-only results, which the provider parsed.

## Pending
See docs/superpowers/plans/2026-12-03-unify-v1.md. No install, update, import, repair, removal, daemon, or UI feature is ready for users.

## Next action
Review and harden SQLite path handling, including unsafe parent directories and symlinks, before widening discovery or enabling writes.
