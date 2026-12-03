mod appimage;
mod distro;
mod packages;

pub use appimage::AppImages;
pub use distro::Distribution;
pub use packages::{parse_packages, NativeQuery};
