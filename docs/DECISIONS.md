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
