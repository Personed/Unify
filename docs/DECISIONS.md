# Technical Decisions

- 2026-12-03: Keep write operations disabled until a provider and its authorization path have real tests.
- 2026-12-03: AppStream app identity and installation identity are separate. Ambiguous evidence keeps a local ID.
- 2026-12-03: Delegate dependency resolution to the installation's native provider.
- 2026-12-03: Never execute discovered AppImages.
- 2026-12-03: Project license remains unresolved. External reference licenses do not license this repository.
- 2026-12-03: GUI follows validated backend contracts.
- 2026-12-03: Persist identity evidence and a per-installation trust class. The class describes the evidence channel only; it is not a signature or authenticity verdict and cannot authorize writes.
- 2026-12-03: Match desktop entries to AppStream only through a unique exact `desktop-id` launchable. Missing or conflicting launchables keep a path-local identity.
- 2026-12-03: Match Snap package names to AppStream only through a unique exact `pkgname`. This is catalog identity evidence only; it does not prove package ownership or authorize writes.

## Link-OS integration planning — 2026-12-03

The maintainer requested a complete development flow to make Unify ready for Link-OS integration. The following decisions define that planning baseline; they do not mark the described capabilities as implemented or validated.

- Prioritize a verifiable Link-OS acceptance profile while preserving the broader multidistribution v1.0 objective. Track its requirements and evidence explicitly; do not silently remove existing v1.0 commitments or claim universal support from an Arch result.
- Stabilize the current read-only contract and bounded query execution before expanding mutable operations. UNI-007 is the first small implementation slice: query timeout/output limits and snapshot retention, without changing SQLite locking in the same patch. Manual-install discovery remains in the backlog.
- Preserve the ordering guarantee of concurrent inventory snapshots. UNI-008 uses monotonic scan generations and per-source short publication transactions; stale generations are rejected instead of overwritten, with overlapping-scan evidence. Atomicity remains per source, never global across providers.
- Keep read-query cancellation separate from mutable native transaction policy. A UI timeout or disconnected client does not authorize killing a commit or removing a native lock.
- Bind operation plans to exact installation targets, caller scope, native state, origins and expiration. UNI-013 implements this as typed pure planning: expired/changed state requires replanning and changed effects invalidate prior confirmation; Polkit authorization and approval of consequences remain distinct.
- Keep a durable operation journal separate from observed inventory. After an ambiguous interruption, reconcile with the native manager before retrying. No cross-provider atomicity or generic rollback is promised.
- Version JSON and D-Bus contracts before stable consumers depend on them. The future privileged service authenticates the caller from the bus and accepts typed operations rather than arbitrary commands. CLI, scanner and GTK4/libadwaita UI remain unprivileged.
- Preserve Pacman's complete-system update semantics for Link-OS and Flatpak's explicit remote/ref/installation/user/system boundaries. AUR and incompatible immutable-system writes stay unavailable until their own scope and validation exist.
- Separate identity, artifact authenticity, installation ownership and authorization. A signed declarative registry does not execute commands; imported AppImages become managed only through an explicit, verifiable ownership record.
- Link-OS owns distro packaging and delivery of its selected Unify revision. The Pacman-installed copy is updated through Pacman; Unify does not overwrite files owned by its own distribution package.
- Keep project licensing unresolved until the maintainer chooses it. This planning update does not select a license or authorize publication of distributable application artifacts.

The detailed proposed behavior is in [SDD.md](../SDD.md), its component boundaries in [ARCHITECTURE.md](../ARCHITECTURE.md), and the release security requirements in [SECURITY.md](../SECURITY.md). Existing inventory evidence remains separate from future lifecycle, service and UI acceptance.

## Support matrix — 2026-12-04

The versioned support matrix is `project/support_matrix.json`. CI-container inventory evidence is distinct from lifecycle support; Mint, Zorin, CachyOS and Manjaro remain fixture-only variants. The Link-OS candidate is Arch x86_64 with Pacman full-system updates, user/system Flatpak, managed AppImages, GUI, D-Bus/Polkit and exact Unify/Link-OS/ISO evidence. The v1 profile retains at least 50 official applications and Arch/DEB/RPM/portable artifacts. Scope changes require a dated decision and matrix update.

- Compatibilidade de escrita nativa é tri-estado: tradicional comprovada, bloqueada por modelo imagem/imutável ou desconhecida. `ID_LIKE` e o nome da distribuição não provam mutabilidade. A recusa conservadora é o comportamento seguro até existir provider dedicado validado.

- 2026-12-04: Registry metadata trust uses a locally pinned Ed25519 root, detached domain-separated signatures, monotonic revisions and explicit key rotation/revocation. Registry trust authenticates metadata only; it does not prove installation ownership or authorize writes. Offline cache never extends signed expiration.

- 2026-12-04: Inventory watching is optional, unprivileged polling of bounded metadata roots. Any event batch, overflow or degraded observation reconciles through the existing full scan/publication path rather than incremental SQLite edits; scan remains the explicit no-watcher mode.

- 2026-12-04: Pacman package updates execute the native full-system transaction `pacman -Syu`; partial update after sync is not offered. The plan must display `pacman_full_system_upgrade`, native state is revalidated immediately before dispatch, and success requires a fresh Pacman query.
- 2026-12-04: Mutable Pacman transactions have no Unify timeout or process-tree kill. Service restart terminates only `unifyd`, leaves the native transaction under Pacman authority, and reconciles through fresh native state queries. The systemd unit must not declare `User=root` because that drops CAP_SETUID required by Pacman's `alpm` download sandbox.
