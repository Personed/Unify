# Observed Compatibility

| System | Native provider | Container inventory scan | Unify writes | Flatpak end to end |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04 | APT/dpkg, optional Snap | APT verified, Snap parser fixture only | Unavailable | Verified |
| Fedora 44 | DNF/RPM | Verified in base image | Unavailable | Not verified |
| Arch Linux base | Pacman | Verified in base image | Unavailable | Not verified |
| Linux Mint, Zorin OS | APT selected from named os-release ID | Detection fixture only | Unavailable | Not verified |
| Debian 13 | APT/dpkg | Local `debian:13-slim` CI-script run verified 169 packages and Bash detail; native Debian host scan found 1,441 APT packages | Unavailable | Not verified |
| CachyOS, Manjaro | Pacman selected from named os-release ID | Detection fixture only | Unavailable | Not verified |
| openSUSE | Zypper XML inventory reader implemented | Native Leap 16.0 container scan verified (115 installed packages); Bash detail query and local AppStream mapping verified | Unavailable | Not verified |
| Fedora Atomic, rpm-ostree, bootc | Read/write model unevaluated | Unsupported | Unavailable | Not verified |

Verification applies only to the operation listed. It does not imply complete lifecycle support.

Desktop-entry discovery was exercised on the current Debian host and recorded 53 system launchers, no user-scope launchers, and 11 exact AppStream launchable matches. This confirms read-only XDG scanning and local catalog matching on that host; it does not verify APT package ownership or lifecycle operations. The five-distro CI matrix includes Debian 13; its GitHub run is pending.

Snap is detected whenever /usr/bin/snap exists. This checkout has only parser-fixture evidence for Snap. The daemon query is not yet validated against a host installation.
