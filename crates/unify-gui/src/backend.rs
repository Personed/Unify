use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct PackageRow {
    pub provider: String,
    pub scope: String,
    pub remote: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub summary: Option<String>,
    pub reference: Option<String>,
    pub installed: bool,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct InstalledRow {
    pub app_id: String,
    pub app_name: String,
    pub provider: String,
    pub scope: String,
    pub native_id: String,
    pub locator: String,
    pub version: Option<String>,
    pub origin: Option<String>,
    pub owner_uid: Option<u64>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct OperationRow {
    pub operation_id: String,
    pub provider: String,
    pub scope: String,
    pub action: String,
    pub target_key: String,
    pub status: String,
    pub phase: String,
    pub cancel_requested: bool,
    pub outcome_detail: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlanData {
    pub envelope: Value,
    pub id: String,
    pub action: String,
    pub target: String,
    pub origin: Option<String>,
    pub effects: Vec<String>,
    pub preconditions: Vec<String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum OperationRequest {
    Install,
    Update,
    Remove,
}

pub fn cli_path() -> PathBuf {
    if let Some(path) = std::env::var_os("UNIFY_CLI") {
        return PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        let sibling = exe.with_file_name("unify");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("/usr/bin/unify")
}

pub fn run_cli(cli: &PathBuf, args: &[String]) -> Result<Value, String> {
    let output = Command::new(cli)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("não foi possível executar {}: {error}", cli.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let json: Value =
        serde_json::from_str(stdout.trim()).map_err(|_| format!("saída CLI inválida: {stderr}"))?;
    let status = json["status"].as_str().unwrap_or("failed");
    if !output.status.success() || status != "ok" {
        let message = json["errors"]
            .as_array()
            .and_then(|errors| errors.first())
            .and_then(|error| error["message"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                let detail = stderr.trim();
                if detail.is_empty() {
                    format!("CLI saiu com {}", output.status)
                } else {
                    detail.to_string()
                }
            });
        return Err(message);
    }
    Ok(json)
}

fn json_string(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_string)
}

pub fn catalog_args(provider: &str, scope: &str, remote: &str, term: &str) -> Vec<String> {
    let mut args = vec!["--json".into(), "catalog".into(), provider.into()];
    if provider == "flatpak" {
        args.push("--scope".into());
        args.push(scope.into());
        args.push(remote.into());
    }
    args.push(term.into());
    args
}

pub fn parse_catalog(
    json: &Value,
    fallback_provider: &str,
    scope: &str,
    remote: &str,
) -> Vec<PackageRow> {
    json["data"]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let provider =
                json_string(&json["data"], "provider").unwrap_or_else(|| fallback_provider.into());
            let reference = json_string(row, "reference");
            let name = json_string(row, "name").or_else(|| {
                reference
                    .as_deref()
                    .and_then(|value| value.split('/').nth(1))
                    .map(str::to_string)
            });
            PackageRow {
                provider,
                scope: json_string(&json["data"], "scope").unwrap_or_else(|| scope.into()),
                remote: json_string(&json["data"], "remote")
                    .or_else(|| (!remote.is_empty()).then(|| remote.into())),
                name: name
                    .clone()
                    .unwrap_or_else(|| reference.clone().unwrap_or_default()),
                version: json_string(row, "version"),
                summary: json_string(row, "summary"),
                reference,
                installed: row["installed"].as_bool().unwrap_or(false),
            }
        })
        .filter(|row| !row.name.is_empty())
        .collect()
}

pub fn parse_installed(json: &Value) -> Vec<InstalledRow> {
    let mut rows = Vec::new();
    for app in json["data"]["applications"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let app_id = json_string(&app["application"], "id").unwrap_or_default();
        let app_name = json_string(&app["application"], "name").unwrap_or_else(|| app_id.clone());
        for installation in app["installations"].as_array().into_iter().flatten() {
            let target = &installation["installation"];
            rows.push(InstalledRow {
                app_id: app_id.clone(),
                app_name: app_name.clone(),
                provider: json_string(&target["source"], "provider").unwrap_or_default(),
                scope: json_string(&target["source"], "scope").unwrap_or_default(),
                native_id: json_string(target, "native_id").unwrap_or_default(),
                locator: json_string(target, "locator").unwrap_or_default(),
                version: json_string(target, "version"),
                origin: json_string(target, "origin"),
                owner_uid: target["owner_uid"].as_u64(),
            });
        }
    }
    rows
}

pub fn parse_operations(json: &Value) -> Vec<OperationRow> {
    json["data"]["operations"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| OperationRow {
            operation_id: json_string(row, "operation_id").unwrap_or_default(),
            provider: json_string(row, "provider").unwrap_or_default(),
            scope: json_string(row, "scope").unwrap_or_default(),
            action: json_string(row, "action").unwrap_or_default(),
            target_key: json_string(row, "target_key").unwrap_or_default(),
            status: json_string(row, "status").unwrap_or_default(),
            phase: json_string(row, "phase").unwrap_or_default(),
            cancel_requested: row["cancel_requested"].as_bool().unwrap_or(false),
            outcome_detail: json_string(row, "outcome_detail"),
        })
        .collect()
}

pub fn parse_operation_view(json: &Value) -> Option<OperationRow> {
    let row = &json["data"]["operation"];
    if !row.is_object() {
        return None;
    }
    Some(OperationRow {
        operation_id: json_string(row, "operation_id")?,
        provider: String::new(),
        scope: String::new(),
        action: String::new(),
        target_key: String::new(),
        status: json_string(row, "status").unwrap_or_default(),
        phase: json_string(row, "phase").unwrap_or_default(),
        cancel_requested: row["cancel_requested"].as_bool().unwrap_or(false),
        outcome_detail: json_string(row, "outcome_detail"),
    })
}

pub fn plan_args_for_package(
    row: &PackageRow,
    request: &OperationRequest,
) -> Result<Vec<String>, String> {
    let action = match request {
        OperationRequest::Install => "install",
        OperationRequest::Update => "update",
        OperationRequest::Remove => "remove",
    };
    let mut args = vec!["--json".into(), "plan".into(), row.provider.clone()];
    if row.provider == "flatpak" {
        args.push("--scope".into());
        args.push(row.scope.clone());
        args.push(action.into());
        args.push(row.remote.clone().ok_or("remote Flatpak ausente")?);
        args.push(row.reference.clone().ok_or("ref Flatpak ausente")?);
    } else if row.provider == "snap" {
        args.push(action.into());
        args.push(format!("{}@latest/stable", row.name));
    } else {
        args.push(action.into());
        args.push(row.name.clone());
    }
    Ok(args)
}

pub fn plan_args_for_installed(
    row: &InstalledRow,
    request: &OperationRequest,
) -> Result<Vec<String>, String> {
    let action = match request {
        OperationRequest::Install => "install",
        OperationRequest::Update => "update",
        OperationRequest::Remove => "remove",
    };
    let provider = row.provider.as_str();
    let mut args = vec!["--json".into(), "plan".into(), provider.into()];
    match provider {
        "flatpak" => {
            let remote = row
                .origin
                .clone()
                .ok_or("remote Flatpak ausente no inventário")?;
            args.push("--scope".into());
            args.push(row.scope.clone());
            args.push(action.into());
            args.push(remote);
            args.push(row.locator.clone());
        }
        "snap" => {
            args.push(action.into());
            args.push(format!("{}@latest/stable", row.native_id));
        }
        "appimage" => {
            if matches!(request, OperationRequest::Update) {
                return Err("atualização AppImage exige novo arquivo/digest explícito; use a área de importação".into());
            }
            args.push(action.into());
            args.push(row.native_id.clone());
        }
        "pacman" | "apt" | "dnf" | "zypper" => {
            args.push(action.into());
            args.push(row.native_id.clone());
        }
        other => return Err(format!("provider {other} sem ação GUI validada")),
    }
    Ok(args)
}

pub fn pacman_update_system_args() -> Vec<String> {
    vec![
        "--json".into(),
        "plan".into(),
        "pacman".into(),
        "update-system".into(),
    ]
}

pub fn appimage_install_args(path: &str) -> Vec<String> {
    vec![
        "--json".into(),
        "plan".into(),
        "appimage".into(),
        "install".into(),
        path.into(),
    ]
}

pub fn parse_plan(json: Value) -> Result<PlanData, String> {
    let plan = json["data"]["plan"].clone();
    if !plan.is_object() {
        return Err("resposta não contém data.plan".into());
    }
    let target = plan["target"].clone();
    let effects = plan["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|effect| {
            format!(
                "{}: {}{}",
                effect["kind"].as_str().unwrap_or("efeito"),
                effect["description"].as_str().unwrap_or(""),
                if effect["reversible"].as_bool().unwrap_or(false) {
                    " (reversível)"
                } else {
                    ""
                }
            )
        })
        .collect();
    let preconditions = plan["preconditions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|precondition| {
            format!(
                "{}: {}",
                precondition["kind"].as_str().unwrap_or("precondição"),
                precondition["description"].as_str().unwrap_or("")
            )
        })
        .collect();
    Ok(PlanData {
        envelope: json,
        id: json_string(&plan, "id").ok_or("plano sem id")?,
        action: json_string(&plan, "action").unwrap_or_default(),
        target: format!(
            "{}:{}:{}",
            target["source"]["provider"].as_str().unwrap_or("?"),
            target["source"]["scope"].as_str().unwrap_or("?"),
            target["locator"].as_str().unwrap_or("?")
        ),
        origin: json_string(&target, "origin"),
        effects,
        preconditions,
    })
}

pub fn terminal_status(status: &str) -> bool {
    matches!(
        status,
        "SuccessConfirmed" | "Failed" | "Cancelled" | "PartialFailure"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_pacman_catalog_rows() {
        let input = json!({"data":{"provider":"pacman","scope":"system","results":[{"repository":"extra","name":"pkg","version":"1","installed":true}]}});
        let rows = parse_catalog(&input, "pacman", "system", "");
        assert_eq!(rows[0].name, "pkg");
        assert_eq!(rows[0].version.as_deref(), Some("1"));
        assert!(rows[0].installed);
    }

    #[test]
    fn parses_installed_rows() {
        let input = json!({"data":{"applications":[{"application":{"id":"app","name":"App"},"installations":[{"installation":{"source":{"provider":"pacman","scope":"system"},"native_id":"pkg","locator":"pkg","version":"1"}}]}]}});
        let rows = parse_installed(&input);
        assert_eq!(rows[0].provider, "pacman");
        assert_eq!(rows[0].native_id, "pkg");
    }

    #[test]
    fn terminal_statuses_are_explicit() {
        assert!(terminal_status("SuccessConfirmed"));
        assert!(terminal_status("PartialFailure"));
        assert!(!terminal_status("ProviderStarted"));
    }
}
