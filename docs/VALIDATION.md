# Validation

## Inspected revision
Validation includes committed changes through `66cddca` and the identity trust-class migration in this working revision.

## Existing reproducible evidence
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace --all-features --locked
- cargo build --workspace --release --locked
- cargo run --release --locked -p unify-inventory --example profile_inventory -- 10000
- Real RPM, dpkg, Pacman inventory smoke in Fedora 44, Ubuntu 24.04, and Arch Linux base containers.
- Real Flatpak local fixture build/export/install followed by Unify scan/info on Ubuntu 24.04.
- Passive discovery of official appimagetool AppImage.

At revision `8b4768f`, fmt, all-target/all-feature clippy, all-feature locked tests (30 passed), and the locked release build passed after adding full capability output, SQLite concurrency/process-termination tests, diagnostics, and Zypper AppStream mapping. The interrupted-writer integration test kills a child process while it has an uncommitted snapshot, then reopens SQLite and confirms the previous committed source remains. `unify doctor --json` reports SQLite integrity, schema, page, source, and installation counts. The release-mode profiling example ran 10,000 synthetic installations with the command above: 4,907,008 SQLite bytes, 490 bytes per row, 60 ms elapsed, and RSS from 1,576 KiB to 10,028 KiB (8,452 KiB delta). The measurement includes construction and insertion while the synthetic rows remain in memory; it is a single run in this environment, not a performance guarantee. The example compiles under all-target clippy. Shell syntax checks pass. CI run `8b4768f` passed Ubuntu, Fedora, Arch, and openSUSE. The local search integration test confirms case-insensitive name lookup against a scanned AppImage. A Snap parser fixture and named distro-variant fixtures pass. The real Snap daemon query and derivative distro scans remain unverified in native environments. A provider-capability test confirms every unimplemented action is explicitly Unsupported, and the CLI integration test confirms the JSON status output reports those capabilities. The new symlink-parent regression test was first run against the old implementation and failed because it created the database through the symlink. It passed after the fix.

The openSUSE Leap 16.0 base container ran the native Zypper query. Scan returned 115 installed packages and info successfully returned the Bash package record. With the current AppStream mapping fix, a real Leap 16.0 container also resolved the installed `bash` RPM to a local test catalog ID with `app_stream_package` evidence. Zypper exited with status 106 because blocked repository metadata was skipped, while still emitting its complete installed-only result.

The earlier GitHub runs exposed Flatpak/D-Bus container limitations and missing Zypper AppStream resolution. CI now runs the real Flatpak install fixture only on Ubuntu, uses native inventory smoke on Fedora, Arch, and openSUSE, and the latest four-matrix run passed.

## Current discovery and identity milestones

With desktop-entry discovery and identity trust classes in the working tree, `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features --locked` (35 tests), and `cargo build --workspace --release --locked` passed. The desktop-entry fixtures cover valid and escaped names, hidden and `NoDisplay` launchers, malformed and oversized files, nested directories, and symlink files and directories. The CLI integration test scanned user and system fixtures and confirmed that an `Exec` marker command was not run.

On the current Debian host, `unify scan` with a temporary database and empty AppImage directory recorded 53 system desktop entries and 0 user entries. These rows use path-based local IDs and `desktop_entry` evidence; they do not establish package ownership or permission to remove anything. A fresh release-mode profile of 10,000 synthetic installations recorded 4,907,008 SQLite bytes (490 bytes per installation), 63 ms elapsed, and RSS from 1,568 KiB to 10,264 KiB (8,696 KiB delta). That single measurement includes construction and insertion while the synthetic rows remain in memory; it is not a performance guarantee.

Identity trust classes are stored with each application observation. Migration 0002 backfills prior records by mapping persisted `IdentityEvidence` to the corresponding trust class; the migration test opens a schema-version-1 fixture and confirms both the JSON record and CLI model report `catalog_matched`. Class labels describe evidence channels and do not prove signatures, publisher authenticity, or package ownership. CI run `66cddca` passed Ubuntu, Fedora, Arch, and openSUSE with desktop-entry discovery. The current trust-class migration change still needs its own CI run.

## Limits
Flatpak was validated end to end on Ubuntu. This environment's proxy blocked Fedora and Arch mirror metadata with HTTP 403. The native inventory smoke used installed databases without refreshing them. The SQLite guard walks each existing path component without following symlinks, rejects group/world writable directories except root-owned sticky directories such as /tmp, canonicalizes the parent, and opens the database with O_NOFOLLOW. This protects cross-user path redirection. Same-UID hostile process races are outside the isolation boundary. Desktop-entry parsing is a bounded subset of the format and records launcher evidence only; it does not establish application provenance or package ownership. Existing checks do not validate Unify lifecycle write flows.
