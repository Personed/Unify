use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Stdio},
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub struct SnapQuery;

impl SnapQuery {
    pub fn available(&self) -> bool {
        Path::new("/usr/bin/snap").is_file()
    }
}

impl Provider for SnapQuery {
    fn source(&self) -> Source {
        Source::new(ProviderId::Snap, Scope::System)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::READ_ONLY
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        let output = Command::new("/usr/bin/snap")
            .args(["list", "--unicode=never", "--format=json"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .context("/usr/bin/snap")?;
        ensure!(
            output.status.success(),
            "/usr/bin/snap saiu com {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        let stdout = std::str::from_utf8(&output.stdout).context("saída snap não está em UTF-8")?;
        parse_snaps(stdout)
    }
}

pub fn parse_snaps(input: &str) -> Result<Vec<Installation>> {
    let entries: Value = serde_json::from_str(input).context("JSON snap inválido")?;
    let entries = entries
        .as_array()
        .context("a saída JSON do snap deve ser uma lista")?;
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let entry = entry
                .as_object()
                .with_context(|| format!("snap {} não é objeto", index + 1))?;
            let name = required_string(entry.get("name"), "name", index)?;
            let version = required_string(entry.get("version"), "version", index)?;
            let revision = match entry.get("rev") {
                Some(Value::String(value)) if !value.is_empty() => value.clone(),
                Some(Value::Number(value)) => value.to_string(),
                _ => bail!("snap {} sem revisão válida", index + 1),
            };
            let tracking = required_string(entry.get("tracking"), "tracking", index)?;
            ensure!(
                !name.chars().any(char::is_control)
                    && !version.chars().any(char::is_control)
                    && !revision.chars().any(char::is_control)
                    && !tracking.chars().any(char::is_control),
                "snap {} contém caracteres de controle",
                index + 1
            );
            let mut install = Installation::new(
                ProviderId::Snap,
                Scope::System,
                &name,
                &format!("{name}@{revision}"),
            );
            install.version = Some(version);
            install.origin = Some(tracking);
            Ok(install)
        })
        .collect()
}

fn required_string(value: Option<&Value>, field: &str, index: usize) -> Result<String> {
    match value {
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        _ => bail!("snap {} sem campo válido {field}", index + 1),
    }
}
