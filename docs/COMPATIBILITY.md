# Observed Compatibility

| System | Native provider | Container inventory scan | Unify writes | Flatpak end to end |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04 | APT/dpkg, optional Snap | APT verified, Snap parser fixture only | Unavailable | Verified |
| Fedora 44 | DNF/RPM | Verified in base image | Unavailable | Not verified |
| Arch Linux base | Pacman | Verified in base image | Unavailable | Not verified |
| Debian | APT/dpkg, no independent CI job yet | Partial | Unavailable | Not verified |
| Linux Mint, Zorin OS | APT selected from named os-release ID | Detection fixture only | Unavailable | Not verified |
| Linux Mint, Zorin OS | Detection depends on os-release ID/ID_LIKE | Not verified | Unavailable | Not verified |
| CachyOS, Manjaro | Pacman selected from named os-release ID | Detection fixture only | Unavailable | Not verified |
| openSUSE | Zypper XML inventory reader implemented | Fixture tests and native Leap 16.0 container scan verified (115 installed package records and Bash detail query) | Unavailable | Not verified |
| Fedora Atomic, rpm-ostree, bootc | Read/write model unevaluated | Unsupported | Unavailable | Not verified |

Verification applies only to the operation listed. It does not imply complete lifecycle support.

Snap is detected whenever /usr/bin/snap exists. This checkout has only parser-fixture evidence for Snap. The daemon query is not yet validated against a host installation.
