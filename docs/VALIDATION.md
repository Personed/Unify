# Validation

## Inspected revision
c326a10 (Implement initial Unify inventory backend), branch work, clean tree at inspection.

## Existing reproducible evidence
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace --all-features --locked
- cargo build --workspace --release --locked
- Real RPM, dpkg, Pacman inventory smoke in Fedora 44, Ubuntu 24.04, and Arch Linux base containers.
- Real Flatpak local fixture build/export/install followed by Unify scan/info on Ubuntu 24.04.
- Passive discovery of official appimagetool AppImage.

On 2026-12-03, after the SQLite path hardening, all four commands above passed. All 16 tests passed, with all features enabled. The local search integration test confirms case-insensitive name lookup against a scanned AppImage. The new symlink-parent regression test was first run against the old implementation and failed because it created the database through the symlink. It passed after the fix.

The openSUSE Leap 16.0 base container ran the native Zypper query. Scan returned 115 installed packages and info successfully returned the Bash package record. Zypper exited with status 106 because blocked repository metadata was skipped, while still emitting its complete installed-only result.

## Limits
Flatpak was validated end to end on Ubuntu. This environment's proxy blocked Fedora and Arch mirror metadata with HTTP 403. The native inventory smoke used installed databases without refreshing them. The SQLite guard walks each existing path component without following symlinks, rejects group/world writable directories except root-owned sticky directories such as /tmp, canonicalizes the parent, and opens the database with O_NOFOLLOW. This protects cross-user path redirection. Same-UID hostile process races are outside the isolation boundary. Existing checks do not validate Unify lifecycle write flows.
