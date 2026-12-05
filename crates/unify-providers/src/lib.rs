mod appimage;
pub mod appimage_managed;
pub mod apt;
mod desktop_entries;
mod distro;
pub mod dnf;
pub mod flatpak;
mod packages;
pub mod pacman;
pub mod pacman_external;
mod process;
pub mod snap;
pub mod snap_lifecycle;
mod zypper;
pub mod zypper_lifecycle;

pub use appimage::{AppImageDiscoveryLimits, AppImages};
pub use desktop_entries::{DesktopDiscoveryLimits, DesktopEntries};
pub use distro::{
    detect_native_write_compatibility, native_write_compatibility, Distribution,
    NativeWriteCompatibility,
};
pub use packages::{
    native_capabilities, native_capabilities_for_compatibility, parse_packages, NativeQuery,
};
pub use process::QueryError;
pub use snap::{parse_snaps, SnapQuery};
pub use zypper::{parse_zypper, ZypperQuery};
