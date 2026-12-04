# Validation

> Registro histórico das validações do inventário. As referências a "working
> tree" abaixo descrevem as execuções originais; a baseline consolidada está em
> [BASELINE.md](BASELINE.md). O run remoto da revisão `661f3eb` é
> [47041897502](https://github.com/Personed/Unify/actions/runs/47041897502).
> A validação da automação de desenvolvimento está em
> [DEVELOPMENT_VALIDATION.md](DEVELOPMENT_VALIDATION.md). Nenhum resultado
> histórico deste arquivo comprova operações de escrita, serviço ou GUI.

## Inspected revision
The Debian 13 CI matrix extension in `d17a3ad` passed on Ubuntu, Debian 13, Fedora, Arch, and openSUSE in GitHub Actions run [47041486954](https://github.com/Personed/Unify/actions/runs/47041486954). The working revision adds exact unique AppStream package-name matching for Snap installations, with ambiguity and near-match tests.

## Existing reproducible evidence
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace --all-features --locked
- cargo build --workspace --release --locked
- cargo run --release --locked -p unify-inventory --example profile_inventory -- 10000
- cargo run --release --locked -p unify-inventory --example profile_scan_contention -- 10000 200
- Real RPM, dpkg, Pacman inventory smoke in Fedora 44, Ubuntu 24.04, and Arch Linux base containers.
- Local Debian 13 container execution of `ci/container.sh debian`; APT inventory recorded 169 installed packages and the Bash detail/AppStream mapping smoke passed.
- Real Flatpak local fixture build/export/install followed by Unify scan/info on Ubuntu 24.04.
- Passive discovery of official appimagetool AppImage.

At revision `8b4768f`, fmt, all-target/all-feature clippy, all-feature locked tests (30 passed), and the locked release build passed after adding full capability output, SQLite concurrency/process-termination tests, diagnostics, and Zypper AppStream mapping. The interrupted-writer integration test kills a child process while it has an uncommitted snapshot, then reopens SQLite and confirms the previous committed source remains. `unify doctor --json` reports SQLite integrity, schema, page, source, and installation counts. The release-mode profiling example ran 10,000 synthetic installations with the command above: 4,907,008 SQLite bytes, 490 bytes per row, 60 ms elapsed, and RSS from 1,576 KiB to 10,028 KiB (8,452 KiB delta). The measurement includes construction and insertion while the synthetic rows remain in memory; it is a single run in this environment, not a performance guarantee. The example compiles under all-target clippy. Shell syntax checks pass. CI run `8b4768f` passed Ubuntu, Fedora, Arch, and openSUSE. The local search integration test confirms case-insensitive name lookup against a scanned AppImage. A Snap parser fixture and named distro-variant fixtures pass. The real Snap daemon query and derivative distro scans remain unverified in native environments. A provider-capability test confirms every unimplemented action is explicitly Unsupported, and the CLI integration test confirms the JSON status output reports those capabilities. The new symlink-parent regression test was first run against the old implementation and failed because it created the database through the symlink. It passed after the fix.

The openSUSE Leap 16.0 base container ran the native Zypper query. Scan returned 115 installed packages and info successfully returned the Bash package record. With the current AppStream mapping fix, a real Leap 16.0 container also resolved the installed `bash` RPM to a local test catalog ID with `app_stream_package` evidence. Zypper exited with status 106 because blocked repository metadata was skipped, while still emitting its complete installed-only result.

The earlier GitHub runs exposed Flatpak/D-Bus container limitations and missing Zypper AppStream resolution. CI now runs the real Flatpak install fixture only on Ubuntu, uses native inventory smoke on Fedora, Arch, and openSUSE, and the latest four-matrix run passed.

## Current discovery and identity milestones

With desktop-entry discovery, persisted identity trust classes, exact AppStream launchable matching, and unique Snap package-name mapping in the working tree, `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features --locked` (38 tests), and `cargo build --workspace --release --locked` passed. The desktop-entry fixtures cover valid and escaped names, hidden and `NoDisplay` launchers, malformed and oversized files, nested directories, and symlink files and directories. The CLI integration test scanned user and system fixtures, resolved a user launcher through an exact AppStream XML launchable, left the unmatched system launcher unverified, and confirmed an `Exec` marker command was not run. Metadata unit tests cover exact XML and DEP-11 `desktop-id` associations; identity tests confirm ambiguous and merely similar IDs remain local and that Snap only maps through a unique exact catalog `pkgname`.

On the current Debian host, the release CLI scanned temporary inventory and user directories with system roots `/usr/local/share:/usr/share`. It found 53 system desktop entries and 0 user entries; 11 were associated with AppStream components through exact `desktop-id` launchables. The other 42 remain path-local. These matches establish identity correspondence only, not package ownership or permission to remove anything. A fresh release-mode profile of 10,000 synthetic installations recorded 4,907,008 SQLite bytes (490 bytes per installation), 63 ms elapsed, and RSS from 1,568 KiB to 10,264 KiB (8,696 KiB delta). That single measurement includes construction and insertion while the synthetic rows remain in memory; it is not a performance guarantee.

The host scan command was `HOME="$tmp/home" XDG_DATA_HOME="$tmp/xdg-data" XDG_DATA_DIRS="/usr/local/share:/usr/share" target/release/unify --db "$tmp/inventory.sqlite3" --json scan --appimage-dir "$tmp/images"`; `list --json` with the same environment showed each mapped ID and evidence.

Identity trust classes are stored with each application observation. Migration 0002 backfills prior records by mapping persisted `IdentityEvidence` to the corresponding trust class; the migration test opens a schema-version-1 fixture and confirms both the JSON record and CLI model report `catalog_matched`. Class labels describe evidence channels and do not prove signatures, publisher authenticity, or package ownership. CI run `f4d26da` passed Ubuntu, Fedora, Arch, and openSUSE with exact AppStream launchable matching. The expanded five-distribution matrix passed in GitHub Actions run `47041486954`. Snap's exact unique AppStream package-name mapping currently has fixture evidence only; the daemon query has not been exercised on a host with Snap installed.

## Immutable deployment refusal — UNI-012

Unit fixtures cover declared rpm-ostree/bootc variants, `/run/ostree-booted`, openSUSE MicroOS, positive Fedora Workstation/Server evidence, derivative ambiguity, and the Fedora bootc image's os-release shape. Fixture assertions are in `crates/unify-providers/tests/providers.rs`; the versioned safe-refusal CLI example is `contracts/examples/providers-immutable-ambiguous.json`.

A real-image probe used `quay.io/fedora/fedora-bootc@sha256:044ce78a23043bbfbd2ca29a55a40c5e2cb26b65be848d0f0ef8276661e1f856`. The host-built debug `unify` binary was mounted read-only and executed as uid/gid 1000 with `XDG_STATE_HOME=/tmp/unify-state` using `unify providers --json`. The command returned `status=ok`. In that container `/run/ostree-booted` was absent and os-release did not declare a bootc variant, so the provider native to the Fedora image (`dnf`) reported install/update/remove as `unsupported` plus `write_operations_note`: "modelo de deployment não comprovado; o Unify não assume que a base aceita transações tradicionais". The unrelated Zypper capability had no Fedora deployment note. This proves conservative refusal in the real image's ambiguous container runtime; it is not evidence of execution in a booted rpm-ostree system and does not qualify any lifecycle operation.

## Operation journal — UNI-014

The `unify-operations` journal tests cover idempotent retry, active target/resource conflicts, external native-lock preservation, four concurrent enqueue attempts, controlled crash/reopen recovery to `unknown`, reconciliation to partial failure/confirmed success, and phase-dependent cancellation. These are local SQLite simulations; no provider mutation was executed and no native lock was removed.

## Pacman catalog planning — UNI-019

Fixtures cover real `pacman -Si bash` shape, dependency metadata, `[installed]` search markers, missing/current/stale sync databases, package plans and the full-system-upgrade effect. A disposable `archlinux:base` container (digest `sha256:2c5ac1ad1892a11f26b77c0de62d15556ab4b11e97c166db9706f13e35ab77a7`) refreshed package metadata only into temporary `--dbpath /tmp/pdb`; the probe then ran real `pacman -Si/-Ss` through Unify and parsed bash `5.3.20-1` from `core` with 22 search rows and dependencies including `libreadline.so=8-64`. No package transaction or system database mutation occurred.

## D-Bus IPC — UNI-015

Contract tests cover malformed JSON, wrong schema versions, oversized messages and control characters. A real `dbus-run-session` execution on the agent Ubuntu VM ran the session-bus integration test: `Ping` negotiated version 1, `SubmitOperation` returned a persistent operation ID, the caller was the bus unique name (`:1.x`), retrying the same idempotency key returned the same ID with `duplicate=true`, and `GetOperation` returned `Queued`. This validates the session bus contract only; it is not Polkit, system-bus or lifecycle evidence.

## Limits
Flatpak was validated end to end on Ubuntu. This environment's proxy blocked Fedora and Arch mirror metadata with HTTP 403. The native inventory smoke used installed databases without refreshing them. The SQLite guard walks each existing path component without following symlinks, rejects group/world writable directories except root-owned sticky directories such as /tmp, canonicalizes the parent, and opens the database with O_NOFOLLOW. This protects cross-user path redirection. Same-UID hostile process races are outside the isolation boundary. Desktop-entry parsing is a bounded subset of the format and records launcher evidence only; it does not establish application provenance or package ownership. Existing checks do not validate Unify lifecycle write flows.

## Scan contention measurement — UNI-008

The release-mode `profile_scan_contention` example ran once in the agent Ubuntu environment with 10,000 synthetic installations and a 200 ms simulated provider-discovery window. The scan sequence reservation completed in 0 ms, the discovery window elapsed outside SQLite in 200 ms, and the per-source publication took 43 ms of a 244 ms total scan. This is a single synthetic measurement, not a performance guarantee; its purpose is to show that provider time is outside the SQLite writer transaction while replacement remains atomic per source.

## Pacman lifecycle — UNI-020

Local fixture tests cover exact command construction, revalidation of stale install/remove/update state, verification outcomes, migration of a v1 journal without `plan_json`, D-Bus submission/cancellation and systemd hardening boundaries. A disposable QEMU/KVM Arch cloud VM was configured with real Pacman, D-Bus, Polkit and a local test repository. Real operations were submitted through `SubmitPlannedOperation` by the contract helper: install `unify-e2e-test` 1.0-1, update to 1.0-2 through a full `pacman -Syu` transaction, remove 1.0-2, and run the `arch-base-system` full-upgrade target. Native `pacman -Q` and installed file contents were compared after each operation.

The VM failure evidence covered external `/var/lib/pacman/db.lck` preservation with queued-then-cancelled and queued-then-resumed operations, stale remove rejection after manual state change, Polkit `authorization_denied` without journal insertion, network interruption classified before mutation, disk-full failure classified before mutation, file-conflict rejection preserving a pre-existing unmanaged file, and kill -9 of `unifyd` during a 200 MiB package transaction. The service restart did not kill the Pacman child; the journal recovered and the operation became `success_confirmed` only after the native package query observed 1.0-4. These are evidence records for one disposable Arch x86_64 environment, not support claims for derivatives, Link-OS or other providers.
