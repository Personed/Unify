# Validation

## Inspected revision
Validation includes the inventory hardening and provider changes through 70d6a5d, plus the current capability-output, SQLite recovery, and CI adjustments.

## Existing reproducible evidence
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace --all-features --locked
- cargo build --workspace --release --locked
- Real RPM, dpkg, Pacman inventory smoke in Fedora 44, Ubuntu 24.04, and Arch Linux base containers.
- Real Flatpak local fixture build/export/install followed by Unify scan/info on Ubuntu 24.04.
- Passive discovery of official appimagetool AppImage.

On 2026-12-03, fmt, all-target/all-feature clippy, all-feature locked tests (26 passed), and the locked release build passed after adding full text/JSON capability output and SQLite concurrency/process-termination tests. The interrupted-writer integration test kills a child process while it has an uncommitted snapshot, then reopens SQLite and confirms the previous committed source remains. Shell syntax checks pass. Actionlint passed on the preceding CI version. The local search integration test confirms case-insensitive name lookup against a scanned AppImage. A Snap parser fixture and named distro-variant fixtures pass. The real Snap daemon query and derivative distro scans remain unverified in native environments. A provider-capability test confirms every unimplemented action is explicitly Unsupported, and the CLI integration test confirms the JSON status output reports those capabilities. The new symlink-parent regression test was first run against the old implementation and failed because it created the database through the symlink. It passed after the fix.

The openSUSE Leap 16.0 base container ran the native Zypper query. Scan returned 115 installed packages and info successfully returned the Bash package record. Zypper exited with status 106 because blocked repository metadata was skipped, while still emitting its complete installed-only result.

The GitHub Actions run for `70d6a5d` passed Ubuntu and Fedora. Arch reached the Flatpak fixture but could not launch the Accounts D-Bus service in the container; openSUSE could not start a system bus because the selected image did not provide `dbus-daemon`. The CI script now limits the real Flatpak install fixture and system-bus startup to Ubuntu, and uses native inventory smoke in the other matrix entries. Remote verification of that adjustment is pending.

## Limits
Flatpak was validated end to end on Ubuntu. This environment's proxy blocked Fedora and Arch mirror metadata with HTTP 403. The native inventory smoke used installed databases without refreshing them. The SQLite guard walks each existing path component without following symlinks, rejects group/world writable directories except root-owned sticky directories such as /tmp, canonicalizes the parent, and opens the database with O_NOFOLLOW. This protects cross-user path redirection. Same-UID hostile process races are outside the isolation boundary. Existing checks do not validate Unify lifecycle write flows.
