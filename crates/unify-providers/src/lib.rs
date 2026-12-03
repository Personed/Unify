mod appimage;
mod distro;
mod packages;
mod zypper;

pub use appimage::AppImages;
pub use distro::Distribution;
pub use packages::{parse_packages, NativeQuery};
pub use zypper::{parse_zypper, ZypperQuery};
