use crate::{distro::detect_native_write_compatibility, process::run_inventory_query};
use anyhow::{bail, ensure, Context, Result};
use std::path::Path;
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub struct NativeQuery {
    source: Source,
}

impl NativeQuery {
    pub const fn new(provider: ProviderId, scope: Scope) -> Self {
        Self {
            source: Source::new(provider, scope),
        }
    }

    fn executable(&self) -> &'static str {
        match self.source.provider {
            ProviderId::Apt => "/usr/bin/dpkg-query",
            ProviderId::Dnf => "/usr/bin/rpm",
            ProviderId::Pacman => "/usr/bin/pacman",
            ProviderId::Zypper => "/usr/bin/zypper",
            ProviderId::Snap => "/usr/bin/snap",
            ProviderId::Flatpak => "/usr/bin/flatpak",
            ProviderId::AppImage => "",
            ProviderId::DesktopEntry => "",
        }
    }

    pub fn available(&self) -> bool {
        Path::new(self.executable()).is_file()
    }

    fn args(&self) -> Result<&'static [&'static str]> {
        use ProviderId::*;
        use Scope::*;
        match (self.source.provider, self.source.scope) {
            (Apt, System) => Ok(&[
                "--show",
                "--showformat=${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n",
            ]),
            (Dnf, System) => Ok(&[
                "--query",
                "--all",
                "--queryformat",
                "%{NAME}\t%{ARCH}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\n",
            ]),
            (Pacman, System) => Ok(&["--query", "--color", "never"]),
            (Snap, System) => bail!("use SnapQuery para decodificar JSON do Snap"),
            (Flatpak, User) => Ok(&["list", "--user", "--app", "--columns=ref,version,origin"]),
            (Flatpak, System) => Ok(&["list", "--system", "--app", "--columns=ref,version,origin"]),
            _ => bail!("fonte inválida para consulta nativa"),
        }
    }
}

pub fn native_capabilities_for_compatibility(
    provider: ProviderId,
    compatibility: crate::NativeWriteCompatibility,
) -> Capabilities {
    let mut capabilities = Capabilities::READ_ONLY;
    if provider == ProviderId::AppImage {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        return capabilities.with_write_operations_note(
            "importação/atualização/remoção user cobrem somente arquivos com posse verificável; atualização exige digest fixo, retém uma versão anterior e não anuncia rollback automático nem atomicidade com outros providers",
        );
    }
    if provider == ProviderId::Flatpak {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        return capabilities.with_write_operations_note(
            "transações pertencem ao Flatpak; escopos user/system têm autorização distinta, não há rollback automático nem atomicidade entre refs ou providers",
        );
    }
    if provider == ProviderId::Pacman
        && compatibility == crate::NativeWriteCompatibility::Traditional
    {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        capabilities.repair = unify_core::Operation::RequiresAuthorization;
        return capabilities.with_write_operations_note(
            "transações pertencem ao Pacman; importação externa cobre somente .pkg.tar.zst assinado por chaveiro nativo com staging digest-fixado; reparo validado cobre somente refresh da base sync, não altera pacotes instalados e não há rollback automático nem atomicidade com outros providers",
        );
    }
    if provider == ProviderId::Apt && compatibility == crate::NativeWriteCompatibility::Traditional
    {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        return capabilities.with_write_operations_note(
            "transações pertencem ao APT/dpkg; remoção não usa purge, configurações existentes são preservadas por padrão e não há rollback automático nem atomicidade com outros providers",
        );
    }
    if provider == ProviderId::Dnf && compatibility == crate::NativeWriteCompatibility::Traditional
    {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        return capabilities.with_write_operations_note(
            "transações pertencem ao DNF/RPM; NEVRA/origem/efeitos do resolvedor são registrados, não há rollback automático nem atomicidade com outros providers",
        );
    }
    if provider == ProviderId::Zypper
        && compatibility == crate::NativeWriteCompatibility::Traditional
    {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        return capabilities.with_write_operations_note(
            "transações pertencem ao Zypper/RPM; edição/arquitetura/repositório e efeitos do resolvedor são registrados, não há rollback automático nem atomicidade com outros providers",
        );
    }
    if provider == ProviderId::Snap && compatibility == crate::NativeWriteCompatibility::Traditional
    {
        capabilities.install = unify_core::Operation::RequiresAuthorization;
        capabilities.update = unify_core::Operation::RequiresAuthorization;
        capabilities.remove = unify_core::Operation::RequiresAuthorization;
        capabilities.search = unify_core::Operation::Unprivileged;
        capabilities.information = unify_core::Operation::Unprivileged;
        capabilities.update_semantics = unify_core::UpdateSemantics::Transactional;
        capabilities.diagnose = unify_core::Operation::Unprivileged;
        return capabilities.with_write_operations_note(
            "transações pertencem ao snapd como changes assíncronas; somente apps strict com canal explícito, remoção não usa purge e não há rollback automático nem atomicidade com outros providers",
        );
    }
    if !matches!(
        provider,
        ProviderId::Dnf | ProviderId::Zypper | ProviderId::Snap
    ) {
        return capabilities;
    }
    match compatibility.write_note() {
        Some(note) => capabilities.with_write_operations_note(note),
        None => capabilities,
    }
}

pub fn native_capabilities(provider: ProviderId) -> Capabilities {
    let host_provider = crate::Distribution::detect()
        .ok()
        .and_then(crate::Distribution::provider);
    if host_provider != Some(provider)
        && !matches!(
            provider,
            ProviderId::Flatpak | ProviderId::AppImage | ProviderId::Snap
        )
    {
        return Capabilities::READ_ONLY;
    }
    if provider == ProviderId::Snap && !crate::snap_lifecycle::host_supports_snap_lifecycle() {
        return Capabilities::READ_ONLY.with_write_operations_note(
            "snapd lifecycle está validado somente em Ubuntu tradicional com socket snapd disponível",
        );
    }
    native_capabilities_for_compatibility(provider, detect_native_write_compatibility())
}

impl Provider for NativeQuery {
    fn source(&self) -> Source {
        self.source
    }

    fn capabilities(&self) -> Capabilities {
        native_capabilities(self.source.provider)
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        let output = run_inventory_query(self.executable(), self.args()?)
            .with_context(|| self.executable())?;
        ensure!(
            output.status.success(),
            "{} saiu com {}: {}",
            self.executable(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        let stdout = std::str::from_utf8(&output.stdout).context("saída não está em UTF-8")?;
        parse_packages(self.source.provider, self.source.scope, stdout)
    }
}

pub fn parse_packages(
    provider: ProviderId,
    scope: Scope,
    input: &str,
) -> Result<Vec<Installation>> {
    input
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .filter_map(|(number, line)| {
            parse_row(provider, scope, line)
                .with_context(|| format!("{}: linha {}", provider.as_str(), number + 1))
                .transpose()
        })
        .collect()
}

fn parse_row(provider: ProviderId, scope: Scope, line: &str) -> Result<Option<Installation>> {
    let fields: Vec<_> = line.split('\t').collect();
    let mut install = match (provider, fields.as_slice()) {
        (ProviderId::Apt, [name, arch, version, "installed"]) => {
            let mut install = Installation::new(provider, scope, name, &format!("{name}:{arch}"));
            install.architecture = Some(required(arch)?);
            install.version = Some(required(version)?);
            install
        }
        (
            ProviderId::Apt,
            [_, _, _, "not-installed" | "config-files" | "half-installed" | "unpacked" | "half-configured"
            | "triggers-awaited" | "triggers-pending"],
        ) => return Ok(None),
        (ProviderId::Dnf, [name, arch, epoch, version, release]) => {
            let epoch: u64 = epoch.parse().context("epoch RPM inválido")?;
            let mut install = Installation::new(
                provider,
                scope,
                name,
                &format!("{name}-{epoch}:{version}-{release}.{arch}"),
            );
            install.architecture = Some(required(arch)?);
            let version_release = format!("{}-{}", required(version)?, required(release)?);
            install.version = Some(if epoch == 0 {
                version_release
            } else {
                format!("{epoch}:{version_release}")
            });
            install
        }
        (ProviderId::Pacman, _) => {
            let parts: Vec<_> = line.split_ascii_whitespace().collect();
            let [name, version] = parts.as_slice() else {
                bail!("registro Pacman inválido")
            };
            let mut install = Installation::new(provider, scope, name, name);
            install.version = Some(required(version)?);
            install
        }
        (ProviderId::Flatpak, [reference, version, origin]) => {
            let reference = reference.strip_prefix("app/").unwrap_or(reference);
            let parts: Vec<_> = reference.split('/').collect();
            let [name, arch, branch] = parts.as_slice() else {
                bail!("ref Flatpak inválida")
            };
            required(branch)?;
            let mut install = Installation::new(provider, scope, name, &format!("app/{reference}"));
            install.architecture = Some(required(arch)?);
            install.version = optional(version);
            install.origin = optional(origin);
            install
        }
        _ => bail!("registro inesperado"),
    };
    install.native_id = required(&install.native_id)?;
    Ok(Some(install))
}

fn required(text: &str) -> Result<String> {
    ensure!(
        !text.is_empty() && !text.chars().any(char::is_whitespace),
        "campo obrigatório inválido"
    );
    Ok(text.into())
}

fn optional(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text != "-").then(|| text.into())
}
