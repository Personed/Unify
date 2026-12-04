mod appimage;
mod desktop_entries;
mod distro;
mod packages;
mod process;
mod snap;
mod zypper;

pub use appimage::AppImages;
pub use desktop_entries::DesktopEntries;
pub use distro::Distribution;
pub use packages::{parse_packages, NativeQuery};
pub use process::QueryError;
pub use snap::{parse_snaps, SnapQuery};
pub use zypper::{parse_zypper, ZypperQuery};
