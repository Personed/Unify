# Unify Progress

Review date: 2026-12-03. This revision includes the work based on `fa459a3` and the desktop-entry discovery milestone.

## Implemented with evidence
- Rust workspace with core, providers, inventory, and CLI.
- scan, list, info, SQLite initial migration and per-source snapshots.
- Read-only RPM, dpkg, Pacman, Flatpak queries.
- Passive AppImage header discovery.
- AppStream and exact TOML identity mapping.
- Parser, identity, CLI, persistence, rollback-retention tests.
- Concurrent SQLite writer and forced process termination recovery tests for source snapshots.
- Read-only `unify doctor` runs SQLite `integrity_check` and reports schema, page, source, and installation counts.
- A reproducible release-mode inventory profile ran 10,000 synthetic installations and recorded SQLite size, elapsed time, and process RSS.
- Real bash inventory smoke on Fedora, Ubuntu, and Arch containers.
- Real Flatpak fixture installed and inventoried in Ubuntu container.
- GitHub Actions matrix for Ubuntu, Fedora, Arch, and openSUSE.
- `unify providers` reports executable presence and the full explicit provider capability contract in text and JSON.
- The read-only desktop-entry provider scans user and system XDG application directories, preserves each path as a separate local identity, and records the display name without treating the entry as proof of package ownership.
- Desktop-entry traversal skips symlinks and special files and enforces per-file, tree, entry-count, and aggregate byte limits. Fixtures cover malformed, hidden, oversized, nested, and symlinked entries.
- The CLI integration test scans user and system launcher fixtures and proves an `Exec` command is not run. A real Debian host scan found 53 system entries and 0 user entries.
- Full fmt, all-features clippy, 33 locked all-features tests, and release build pass with desktop-entry discovery in the working tree.

## Partial
- Native queries verified in base images. Full Fedora and Arch dependency provisioning has not been verified in this environment.
- CI run `fa459a3` passed on Ubuntu, Fedora, Arch, and openSUSE. The Flatpak install fixture runs on Ubuntu; native inventory smoke runs on the other matrix entries. This desktop-entry change still needs its own CI run.
- AppStream reads local and explicit catalogs. There is no signed source registry.
- The provider API now explicitly declares discovery, search, information, update checks, install, update, remove, diagnosis, repair, rollback, and integrity. Existing providers mark unsupported operations Unsupported. `unify providers` exposes this contract to users.
- Local search by app name, identity, source, and native locator is implemented. It searches the saved inventory, not a remote catalog.
- Read-only Zypper XML parser, openSUSE/SLES detection, and exact AppStream package mapping are implemented and tested. In an openSUSE Leap 16.0 container, the installed `bash` RPM resolved through a local AppStream catalog to `appstream:org.example.UnifySmokeBash`.
- Read-only Snap JSON provider and AppStream package-name resolution are implemented and fixture-tested. Native Snap daemon smoke remains pending because Snap is unavailable in this environment.
- Distribution detection now identifies Mint, Zorin, CachyOS, Manjaro, Fedora Atomic variants, and booted Fedora OSTree systems. Parser fixtures pass, while native lifecycle compatibility remains unvalidated. The CI matrix includes openSUSE Leap 16.0. Native openSUSE Leap 16.0 inventory smoke returned 115 installed package records and successfully queried Bash details. Mirrors returned 403 and Zypper exit status 106. Zypper still emitted the installed-only results, which the provider parsed.
- Desktop-entry discovery records launcher evidence only. AppStream trust/provenance, exact launcher-to-package reconciliation, and broader manual-install discovery remain pending.

## Pending
See docs/superpowers/plans/2026-12-03-unify-v1.md. No install, update, import, repair, removal, daemon, or UI feature is ready for users.

## Next action
Persist identity provenance and trust, then add exact, non-heuristic AppStream reconciliation for desktop entries. Keep launcher evidence distinct from verified package ownership.
