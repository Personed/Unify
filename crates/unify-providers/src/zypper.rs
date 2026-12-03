use anyhow::{bail, ensure, Context, Result};
use std::{
    path::Path,
    process::{Command, Stdio},
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub struct ZypperQuery;

impl ZypperQuery {
    pub fn available(&self) -> bool {
        Path::new("/usr/bin/zypper").is_file()
    }
}

impl Provider for ZypperQuery {
    fn source(&self) -> Source {
        Source::new(ProviderId::Zypper, Scope::System)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::READ_ONLY
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        let output = Command::new("/usr/bin/zypper")
            .args([
                "--no-color",
                "--no-abbrev",
                "--non-interactive",
                "--no-cd",
                "--no-refresh",
                "--xmlout",
                "search",
                "--details",
                "--type",
                "package",
                "--installed-only",
            ])
            .env("LC_ALL", "C")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output()
            .context("/usr/bin/zypper")?;
        let status = output.status.code();
        ensure!(
            output.status.success() || status == Some(106),
            "/usr/bin/zypper saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        let stdout =
            std::str::from_utf8(&output.stdout).context("saída zypper não está em UTF-8")?;
        parse_zypper(stdout)
    }
}

pub fn parse_zypper(input: &str) -> Result<Vec<Installation>> {
    let document = roxmltree::Document::parse(input).context("XML zypper inválido")?;
    let result = document
        .descendants()
        .find(|node| node.has_tag_name("search-result"))
        .context("XML zypper sem search-result")?;
    let mut packages = Vec::new();

    for node in result
        .descendants()
        .filter(|node| node.has_tag_name("solvable"))
    {
        if node.attribute("status") != Some("installed") {
            continue;
        }
        if attribute(node, "kind")? != "package" {
            continue;
        }
        let name = attribute(node, "name")?;
        let edition = attribute(node, "edition")?;
        let architecture = attribute(node, "arch")?;
        let repository = attribute(node, "repository")?;
        let locator = format!("{name}-{edition}.{architecture}");
        let mut installation = Installation::new(ProviderId::Zypper, Scope::System, name, &locator);
        installation.version = Some(edition.to_owned());
        installation.architecture = Some(architecture.to_owned());
        installation.origin = Some(repository.to_owned());
        packages.push(installation);
    }
    Ok(packages)
}

fn attribute<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Result<&'a str> {
    match node.attribute(name) {
        Some(value) if !value.is_empty() && !value.chars().any(char::is_control) => Ok(value),
        _ => bail!("registro zypper sem atributo válido {name}"),
    }
}
