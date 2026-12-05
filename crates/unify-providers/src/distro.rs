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

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeWriteCompatibility {
    Traditional,
    BlockedImmutable,
    Unknown,
}

impl NativeWriteCompatibility {
    pub const fn write_note(self) -> Option<&'static str> {
        match self {
            Self::Traditional => None,
            Self::BlockedImmutable => Some(
                "sistema baseado em imagem/imutável; transações tradicionais do provider nativo não são oferecidas sem implementação dedicada",
            ),
            Self::Unknown => Some(
                "modelo de deployment não comprovado; o Unify não assume que a base aceita transações tradicionais",
            ),
        }
    }
}

fn os_release_fields(data: &str) -> (&str, &str, &str) {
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
    (id, like, variant)
}

fn fedora_like(id: &str, like: &str) -> bool {
    id == "fedora" || like.split_ascii_whitespace().any(|value| value == "fedora")
}

fn image_based_fedora_variant(variant: &str) -> bool {
    matches!(
        variant,
        "silverblue" | "kinoite" | "sericea" | "onyx" | "coreos" | "bootc" | "iot"
    )
}

pub fn native_write_compatibility(data: &str, ostree_booted: bool) -> NativeWriteCompatibility {
    let (id, like, variant) = os_release_fields(data);
    let distribution = Distribution::parse(data);
    if distribution == Distribution::FedoraAtomic
        || (ostree_booted && fedora_like(id, like))
        || (fedora_like(id, like) && image_based_fedora_variant(variant))
        || id.contains("microos")
    {
        return NativeWriteCompatibility::BlockedImmutable;
    }

    match distribution {
        Distribution::Fedora => {
            if matches!(variant, "workstation" | "server" | "cloud") {
                NativeWriteCompatibility::Traditional
            } else {
                NativeWriteCompatibility::Unknown
            }
        }
        Distribution::Ubuntu
        | Distribution::Debian
        | Distribution::Arch
        | Distribution::OpenSuse => NativeWriteCompatibility::Traditional,
        Distribution::FedoraAtomic => NativeWriteCompatibility::BlockedImmutable,
        Distribution::LinuxMint
        | Distribution::Zorin
        | Distribution::CachyOs
        | Distribution::Manjaro
        | Distribution::Other => NativeWriteCompatibility::Unknown,
    }
}

pub fn detect_native_write_compatibility() -> NativeWriteCompatibility {
    let data = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"));
    let Ok(data) = data else {
        return NativeWriteCompatibility::Unknown;
    };
    native_write_compatibility(&data, Path::new("/run/ostree-booted").exists())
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
        let (id, like, variant) = os_release_fields(data);

        match id {
            "linuxmint" | "mint" => return Self::LinuxMint,
            "zorin" => return Self::Zorin,
            "cachyos" => return Self::CachyOs,
            "manjaro" => return Self::Manjaro,
            "fedora" if image_based_fedora_variant(variant) => return Self::FedoraAtomic,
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
