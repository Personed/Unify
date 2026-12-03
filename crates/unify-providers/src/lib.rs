mod appimage;
mod distro;
mod packages;
mod snap;
mod zypper;

pub use appimage::AppImages;
pub use distro::Distribution;
pub use packages::{parse_packages, NativeQuery};
pub use snap::{parse_snaps, SnapQuery};
pub use zypper::{parse_zypper, ZypperQuery};
