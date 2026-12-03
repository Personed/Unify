use crate::{
    Application, IdentityEvidence, IdentityTrust, Installation, ProviderId, Scope, Source,
};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub fn appstream_id(id: &str) -> Option<String> {
    let valid = !id.is_empty()
        && id.len() <= 255
        && id.split('.').all(|part| !part.is_empty())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    valid.then(|| format!("appstream:{id}"))
}

pub fn fallback_id(installation: &Installation) -> String {
    format!("native:{}", installation.key())
}

#[derive(Default)]
pub struct IdentityIndex {
    names: BTreeMap<String, String>,
    packages: BTreeMap<String, BTreeSet<String>>,
    desktop_launchables: BTreeMap<String, BTreeSet<String>>,
    manifest: BTreeMap<(Source, String), String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    mapping: Vec<Mapping>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    provider: ProviderId,
    scope: Scope,
    native_id: String,
    appstream_id: String,
}

impl IdentityIndex {
    pub fn add_component(&mut self, id: &str, name: Option<&str>) {
        if let (Some(id), Some(name)) = (appstream_id(id), name.filter(|name| !name.is_empty())) {
            self.names.entry(id).or_insert_with(|| name.into());
        }
    }

    pub fn add_package(&mut self, package: &str, id: &str, name: Option<&str>) {
        self.add_component(id, name);
        if let Some(id) = appstream_id(id) {
            self.packages.entry(package.into()).or_default().insert(id);
        }
    }

    pub fn add_desktop_launchable(
        &mut self,
        desktop_id: &str,
        component_id: &str,
        name: Option<&str>,
    ) {
        if !valid_desktop_id(desktop_id) {
            return;
        }
        let Some(identity) = appstream_id(component_id) else {
            return;
        };
        self.add_component(component_id, name);
        self.desktop_launchables
            .entry(desktop_id.to_owned())
            .or_default()
            .insert(identity);
    }

    pub fn load_manifest(&mut self, input: &str) -> Result<()> {
        let manifest: Manifest = toml::from_str(input).context("manifesto TOML inválido")?;
        let mut entries = BTreeMap::new();
        for mapping in manifest.mapping {
            ensure!(!mapping.native_id.trim().is_empty(), "native_id vazio");
            let id = appstream_id(&mapping.appstream_id).context("appstream_id inválido")?;
            let key = (
                Source::new(mapping.provider, mapping.scope),
                mapping.native_id,
            );
            if self
                .manifest
                .get(&key)
                .or_else(|| entries.get(&key))
                .is_some_and(|value| value != &id)
            {
                bail!("identidades conflitantes no manifesto para {}", key.1);
            }
            entries.insert(key, id);
        }
        self.manifest.extend(entries);
        Ok(())
    }

    pub fn resolve(&self, install: &Installation) -> Application {
        let mapped = self
            .manifest
            .get(&(install.source, install.native_id.clone()));
        let (id, evidence, identity_trust) = if let Some(id) = mapped {
            (
                id.clone(),
                IdentityEvidence::Manifest,
                IdentityTrust::ExplicitMapping,
            )
        } else if install.source.provider == ProviderId::Flatpak {
            match appstream_id(&install.native_id) {
                Some(id) => (
                    id,
                    IdentityEvidence::FlatpakApplicationRef,
                    IdentityTrust::ProviderReported,
                ),
                None => (
                    fallback_id(install),
                    IdentityEvidence::NativeInstallation,
                    IdentityTrust::Unverified,
                ),
            }
        } else if install.source.provider == ProviderId::DesktopEntry {
            match install
                .desktop_entry_id
                .as_deref()
                .and_then(|desktop_id| self.desktop_launchables.get(desktop_id))
            {
                Some(ids) if ids.len() == 1 => (
                    ids.first().expect("conjunto com uma entrada").clone(),
                    IdentityEvidence::AppStreamLaunchable,
                    IdentityTrust::CatalogMatched,
                ),
                _ => (
                    fallback_id(install),
                    IdentityEvidence::DesktopEntry,
                    IdentityTrust::Unverified,
                ),
            }
        } else if matches!(
            install.source.provider,
            ProviderId::Apt
                | ProviderId::Dnf
                | ProviderId::Pacman
                | ProviderId::Zypper
                | ProviderId::Snap
        ) {
            // AppStream pkgname is only a catalog identity hint. Even a unique
            // match does not establish filesystem ownership or authorize writes.
            match self.packages.get(&install.native_id) {
                Some(ids) if ids.len() == 1 => (
                    ids.first().expect("conjunto com uma entrada").clone(),
                    IdentityEvidence::AppStreamPackage,
                    IdentityTrust::CatalogMatched,
                ),
                _ => (
                    fallback_id(install),
                    IdentityEvidence::NativeInstallation,
                    IdentityTrust::Unverified,
                ),
            }
        } else {
            (
                fallback_id(install),
                IdentityEvidence::NativeInstallation,
                IdentityTrust::Unverified,
            )
        };

        let default_name = install
            .display_name
            .as_deref()
            .or_else(|| {
                install
                    .path
                    .as_deref()
                    .and_then(|path| path.file_stem())
                    .and_then(|name| name.to_str())
            })
            .unwrap_or(&install.native_id);
        Application {
            name: self
                .names
                .get(&id)
                .map_or_else(|| default_name.into(), String::clone),
            id,
            evidence,
            identity_trust,
        }
    }
}

fn valid_desktop_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 4096
        && id.ends_with(".desktop")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.chars().any(char::is_control)
}
