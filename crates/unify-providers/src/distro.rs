use anyhow::{Context, Result};
use serde::Serialize;
use std::{fs, io::ErrorKind, path::Path};
use unify_core::ProviderId;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Distribution {
    Fedora,
    #[serde(rename = "fedora_atomic")]
    FedoraAtomic,
    Ubuntu,
    LinuxMint,
    Zorin,
    Debian,
    Arch,
    CachyOs,
    Manjaro,
    OpenSuse,
    Other,
}

impl Distribution {
    pub fn detect() -> Result<Self> {
        match fs::read_to_string("/etc/os-release") {
            Ok(data) => Ok(Self::with_deployment_model(&data)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                match fs::read_to_string("/usr/lib/os-release") {
                    Ok(data) => Ok(Self::with_deployment_model(&data)),
                    Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::Other),
                    Err(error) => Err(error).context("/usr/lib/os-release"),
                }
            }
            Err(error) => Err(error).context("/etc/os-release"),
        }
    }

    pub fn parse(data: &str) -> Self {
        let mut id = "";
        let mut like = "";
        let mut variant = "";
        for line in data.lines() {
            if let Some((key, value)) = line.trim().split_once('=') {
                let value = value.trim();
                let value = value
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                    .unwrap_or(value);
                match key {
                    "ID" => id = value,
                    "ID_LIKE" => like = value,
                    "VARIANT_ID" => variant = value,
                    _ => {}
                }
            }
        }

        match id {
            "linuxmint" | "mint" => return Self::LinuxMint,
            "zorin" => return Self::Zorin,
            "cachyos" => return Self::CachyOs,
            "manjaro" => return Self::Manjaro,
            "fedora"
                if matches!(
                    variant,
                    "silverblue" | "kinoite" | "sericea" | "onyx" | "coreos" | "bootc"
                ) =>
            {
                return Self::FedoraAtomic
            }
            _ => {}
        }

        std::iter::once(id)
            .chain(like.split_ascii_whitespace())
            .find_map(|value| match value {
                "fedora" => Some(Self::Fedora),
                "ubuntu" => Some(Self::Ubuntu),
                "debian" => Some(Self::Debian),
                "arch" => Some(Self::Arch),
                "opensuse"
                | "opensuse-leap"
                | "opensuse-tumbleweed"
                | "opensuse-microos"
                | "sles"
                | "sled"
                | "suse" => Some(Self::OpenSuse),
                _ => None,
            })
            .unwrap_or(Self::Other)
    }

    fn with_deployment_model(data: &str) -> Self {
        let distribution = Self::parse(data);
        if distribution == Self::Fedora && Path::new("/run/ostree-booted").exists() {
            Self::FedoraAtomic
        } else {
            distribution
        }
    }

    pub const fn provider(self) -> Option<ProviderId> {
        match self {
            Self::Fedora | Self::FedoraAtomic => Some(ProviderId::Dnf),
            Self::Ubuntu | Self::LinuxMint | Self::Zorin | Self::Debian => Some(ProviderId::Apt),
            Self::Arch | Self::CachyOs | Self::Manjaro => Some(ProviderId::Pacman),
            Self::OpenSuse => Some(ProviderId::Zypper),
            Self::Other => None,
        }
    }
}
