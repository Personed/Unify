# Blockers and Dependencies

## Project license
No license was present in the checkout. The user requested that existing decisions be checked and prohibited unilateral license selection. Public artifact distribution depends on maintainer decision. Local implementation and testing continue.

## Fedora and Arch validation
Fedora and Arch mirrors returned HTTP 403 from this environment's proxy during dependency installation. Native inventory queries worked in base images. Remote CI or runners with mirror access must verify dependency provisioning and Flatpak on these systems.

## Privileged services
Real systemd, D-Bus, and Polkit testing requires containers or VMs with those services enabled. That service architecture is not implemented yet.
