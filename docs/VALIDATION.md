# Validation

## Inspected revision
Validation includes the inventory hardening and provider changes through c10a8c8, plus the current diagnostics, Zypper identity, and CI-failure investigation changes.

## Existing reproducible evidence
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace --all-features --locked
- cargo build --workspace --release --locked
- Real RPM, dpkg, Pacman inventory smoke in Fedora 44, Ubuntu 24.04, and Arch Linux base containers.
- Real Flatpak local fixture build/export/install followed by Unify scan/info on Ubuntu 24.04.
- Passive discovery of official appimagetool AppImage.

On 2026-12-03, fmt, all-target/all-feature clippy, all-feature locked tests (30 passed), and the locked release build passed after adding full capability output, SQLite concurrency/process-termination tests, diagnostics, and Zypper AppStream mapping. The interrupted-writer integration test kills a child process while it has an uncommitted snapshot, then reopens SQLite and confirms the previous committed source remains. `unify doctor --json` reports SQLite integrity, schema, page, source, and installation counts. Shell syntax checks pass. Actionlint passed on the preceding CI version. The local search integration test confirms case-insensitive name lookup against a scanned AppImage. A Snap parser fixture and named distro-variant fixtures pass. The real Snap daemon query and derivative distro scans remain unverified in native environments. A provider-capability test confirms every unimplemented action is explicitly Unsupported, and the CLI integration test confirms the JSON status output reports those capabilities. The new symlink-parent regression test was first run against the old implementation and failed because it created the database through the symlink. It passed after the fix.

The openSUSE Leap 16.0 base container ran the native Zypper query. Scan returned 115 installed packages and info successfully returned the Bash package record. With the current AppStream mapping fix, a real Leap 16.0 container also resolved the installed `bash` RPM to a local test catalog ID with `app_stream_package` evidence. Zypper exited with status 106 because blocked repository metadata was skipped, while still emitting its complete installed-only result.

The GitHub Actions run for `70d6a5d` passed Ubuntu and Fedora but failed Arch's Flatpak fixture because Accounts D-Bus could not launch and failed openSUSE because `dbus-daemon` was unavailable. Run `c10a8c8` passed Arch and Fedora after limiting Flatpak end-to-end work to Ubuntu, but Ubuntu's CLI AppStream integration test failed during scan and openSUSE did not resolve the catalog package through Zypper. Current working-tree changes add scan JSON to the failing assertion and enable Zypper AppStream identity resolution; remote verification is pending.

## Limits
Flatpak was validated end to end on Ubuntu. This environment's proxy blocked Fedora and Arch mirror metadata with HTTP 403. The native inventory smoke used installed databases without refreshing them. The SQLite guard walks each existing path component without following symlinks, rejects group/world writable directories except root-owned sticky directories such as /tmp, canonicalizes the parent, and opens the database with O_NOFOLLOW. This protects cross-user path redirection. Same-UID hostile process races are outside the isolation boundary. Existing checks do not validate Unify lifecycle write flows.
