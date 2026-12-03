# Unify v1.0 Master Plan

## Objective

Deliver a stable, installable Linux application lifecycle manager with a Rust backend, native GTK4/libadwaita interface, SQLite inventory, modular providers, a least-privilege D-Bus/Polkit service, and verified packaging. Native package managers remain authoritative for dependency resolution. An operation is complete only when its implementation and reproducible evidence exist; declared-but-unimplemented capabilities stay unavailable.

## Current state

The repository currently provides a read-only inventory CLI, persistent SQLite source snapshots, AppStream and exact-manifest identity evidence with per-installation trust classes, and read-only discovery for several native package providers, Flatpak, Snap, Zypper, AppImages, and XDG desktop launchers. `scan`, `list`, `info`, `search`, and `providers` are implemented. The current implementation and its evidence are summarized in [PROGRESS.md](PROGRESS.md) and [VALIDATION.md](VALIDATION.md).

The v1.0 objective remains in progress. Install, update, import, removal, repair, rollback, privileged service, background maintenance, GUI, and distribution packages are not ready for users.

## Delivery order

Use the milestone checklist in [the implementation plan](superpowers/plans/2026-12-03-unify-v1.md) as the detailed task source. Work in this order, updating evidence and compatibility status at each step:

1. Secure and validate inventory transactions, concurrency, interruption recovery, and diagnostics.
2. Complete read-only provider and distribution compatibility evidence; reject incompatible immutable-system actions.
3. Expand safe discovery and persist identity provenance and trust.
4. Define and validate a signed, declarative source-manifest registry.
5. Add lifecycle operations only through provider capabilities, coordinating native locks and preserving user data.
6. Add typed D-Bus operations, Polkit authorization, and a restart-safe systemd service.
7. Complete the CLI, then build the native interface against validated backend contracts.
8. Produce and test distribution packages and release-candidate artifacts.

## Definition of done

A v1.0 release candidate is ready only when all of the following have reproducible evidence and CI passes on the declared distribution matrix:

- The inventory, provider operations, external imports, and coordinated updates work against real disposable systems and preserve user data.
- The source registry is validated and populated with at least 50 verified official applications.
- The privileged service, Polkit authorization, daemon recovery, and supported repair paths pass integration tests.
- The complete CLI and GTK4/libadwaita interface use the validated backend without simulated flows.
- DEB, RPM, PKGBUILD, and any portable artifacts install and uninstall successfully in disposable environments.
- Security review, compatibility status, documentation, checksums, and release notes match the shipped behavior.

Parser fixtures alone do not establish system support. The [release checklist](RELEASE_CHECKLIST.md) is the final gate.

## Next action

Add exact, non-heuristic AppStream reconciliation for desktop entries and safe vendor metadata, then expand manual-install discovery. Launcher metadata must remain distinct from verified package ownership.

## Continuity and constraints

- [Progress and evidence](PROGRESS.md)
- [Validation commands and results](VALIDATION.md)
- [Compatibility matrix](COMPATIBILITY.md)
- [Technical decisions](DECISIONS.md)
- [External blockers](BLOCKERS.md)
- [Release checklist](RELEASE_CHECKLIST.md)
- [Implementation task checklist](superpowers/plans/2026-12-03-unify-v1.md)

The project license is unresolved; do not choose one without maintainer authorization. Fedora and Arch dependency provisioning is blocked by the current environment's HTTP 403 mirror responses. Real D-Bus, Polkit, and systemd tests require disposable environments that provide those services. Continue independent implementation while these constraints remain active.
