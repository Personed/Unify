# Changelog

## Unreleased

### Application management

- Added a system service with typed D-Bus requests, Polkit authorization, and a durable operation journal. The CLI can plan, submit, and monitor operations, and diagnose provider, inventory, and service issues.
- Added native installation, update, and removal paths for Pacman, APT, DNF, and Zypper on the traditional Linux environments documented for each provider. Arch base updates use a full Pacman transaction.
- Added Flatpak lifecycle operations in user and system scopes, Snap lifecycle operations with an explicit channel, and management of explicitly imported AppImages.
- Added signed source registry support and optional background observation of inventory sources.
- Added a GTK4/libadwaita interface for catalog search, inventory, operation plans, progress, and history. Flatpak catalog search now sends the selected user or system scope, and catalog controls expose names to assistive technologies.
- Added a staging layout for the CLI, desktop launcher, GUI, and privileged service. Distribution packages and promotion are tracked in the [release checklist](docs/RELEASE_CHECKLIST.md).

### Inventory foundation

- Initial read-only Linux inventory foundation added in c326a10.
- SQLite now rejects symlinked or untrusted writable parent directories before opening the inventory.
- Added local search across application names, IDs, and installation identifiers.
- Added read-only Zypper inventory parsing and openSUSE/SLES distribution detection, including an openSUSE Leap 16 CI job.
- Added a read-only Snap provider using the snap command's JSON inventory output.
- Added named detection for Mint, Zorin, CachyOS, Manjaro, Fedora Atomic, and Fedora OSTree deployments.
- Expanded provider capability declarations and explicitly disabled unsupported lifecycle operations.
- Added the providers command to show installed executables and declared capabilities.
- Added concurrent-writer and forced process-termination recovery coverage for SQLite source snapshots.
- Added a read-only `unify doctor` command for SQLite integrity and inventory state.
- Added a reproducible SQLite storage and RSS profiling example for synthetic inventories.
- Added bounded, read-only XDG desktop-entry discovery for user and system scopes; launcher commands are never executed.
- Added persisted per-installation identity trust classes and a SQLite migration that backfills them from existing identity evidence.
- Added exact AppStream desktop-launchable matching from XML and DEP-11 catalogs; ambiguous links remain installation-local.
- Added the versioned `unify.cli` JSON envelope v1, structured errors, provider/backend availability states, schema/examples, and compatibility tests.
- Reduced scan write-lock scope with monotonic scan generations, short per-source publication, and stale-result rejection.
- Added disposable-environment definitions and infrastructure preflight diagnostics for tools, disk, network/proxy, and service capabilities.
- Added the versioned support matrix separating CI-backed inventory, fixture-only variants, Link-OS candidate scope, and v1 scope.
- Added typed operation plans with exact targets, expiration, state/effect fingerprints, confirmation validation, and Link-OS provider examples.
- v1.0 work remains in progress.
