use crate::snap::{snapd_api_request, SNAPD_SOCKET};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanInput,
    PlanPrecondition, PlannedEffect, ProviderId, Scope,
};

pub const SNAP_SYSTEM_RESOURCE_KEY: &str = "snap/system";

#[derive(Debug, Clone)]
pub struct SnapLifecycleConfig {
    pub socket: PathBuf,
    pub transaction_log_dir: PathBuf,
    pub supported_host: bool,
}

impl Default for SnapLifecycleConfig {
    fn default() -> Self {
        Self {
            socket: SNAPD_SOCKET.into(),
            transaction_log_dir: "/var/lib/unify/transactions".into(),
            supported_host: host_supports_snap_lifecycle(),
        }
    }
}

pub fn host_supports_snap_lifecycle() -> bool {
    Path::new(SNAPD_SOCKET).exists()
        && crate::Distribution::detect().ok() == Some(crate::Distribution::Ubuntu)
        && crate::detect_native_write_compatibility()
            == crate::NativeWriteCompatibility::Traditional
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SnapPackageSpec {
    pub name: String,
    pub channel: String,
}

pub fn valid_snap_name(name: &str) -> bool {
    name.len() >= 2
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && !name.contains("--")
}

fn valid_channel_part(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
}

pub fn canonical_channel(input: &str) -> Result<String, String> {
    let input = input.trim();
    let parts: Vec<_> = input.split('/').collect();
    let canonical = match parts.as_slice() {
        [risk] if valid_channel_part(risk) => format!("latest/{risk}"),
        [track, risk] if valid_channel_part(track) && valid_channel_part(risk) => {
            format!("{track}/{risk}")
        }
        _ => return Err("canal Snap inválido; use risco ou trilha/risco, sem branch".into()),
    };
    let risk = canonical.rsplit('/').next().unwrap_or_default();
    if !matches!(risk, "stable" | "candidate" | "beta" | "edge") {
        return Err("risco de canal Snap deve ser stable, candidate, beta ou edge".into());
    }
    Ok(canonical)
}

pub fn parse_snap_spec(input: &str) -> Result<SnapPackageSpec, String> {
    let Some((name, channel)) = input.split_once('@') else {
        return Err("alvo Snap exige canal explícito no formato nome@trilha/risco".into());
    };
    if name.contains('@') || channel.contains('@') || !valid_snap_name(name) {
        return Err("nome Snap inválido ou inseguro".into());
    }
    Ok(SnapPackageSpec {
        name: name.into(),
        channel: canonical_channel(channel)?,
    })
}

fn percent_encode(input: &str) -> String {
    let mut output = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

fn response_text(body: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(body).map_err(|_| "resposta snapd não UTF-8".into())
}

fn snapd_error(value: &Value, fallback: &str) -> String {
    let result = value.get("result");
    let message = result
        .and_then(|result| result.get("message"))
        .and_then(Value::as_str)
        .unwrap_or(fallback);
    let kind = result
        .and_then(|result| result.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("snapd-error");
    format!("{kind}: {message}")
}

fn snapd_json(
    socket: &Path,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<Value, String> {
    let response = snapd_api_request(socket, method, path, body)
        .map_err(|error| format!("snapd indisponível: {error}"))?;
    let text = response_text(&response.body)?;
    let value: Value = serde_json::from_str(text).map_err(|_| "JSON snapd inválido".to_string())?;
    if response.status_code >= 400 || value.get("type").and_then(Value::as_str) == Some("error") {
        return Err(snapd_error(
            &value,
            &format!("snapd respondeu HTTP {}", response.status_code),
        ));
    }
    Ok(value)
}

fn string_field<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
        .ok_or_else(|| format!("campo snapd {field} ausente ou inválido"))
}

fn revision_field(value: &Value) -> Result<String, String> {
    match value.get("revision") {
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        Some(Value::Number(value)) => Ok(value.to_string()),
        _ => Err("revisão snapd ausente ou inválida".into()),
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SnapInstalled {
    pub revision: String,
    pub version: String,
    pub channel: String,
    pub snap_type: String,
    pub confinement: String,
    pub publisher: String,
}

pub fn query_installed_snap_with_socket(
    socket: &Path,
    name: &str,
) -> Result<Option<SnapInstalled>, String> {
    if !valid_snap_name(name) {
        return Err("nome Snap inválido ou inseguro".into());
    }
    let path = format!("/v2/snaps/{name}");
    let response = snapd_api_request(socket, "GET", &path, None)
        .map_err(|error| format!("snapd indisponível: {error}"))?;
    let text = response_text(&response.body)?;
    let value: Value = serde_json::from_str(text).map_err(|_| "JSON snapd inválido".to_string())?;
    if response.status_code == 404 {
        let kind = value
            .get("result")
            .and_then(|result| result.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if kind == "snap-not-found" {
            return Ok(None);
        }
    }
    if response.status_code >= 400 || value.get("type").and_then(Value::as_str) == Some("error") {
        return Err(snapd_error(
            &value,
            &format!("snapd respondeu HTTP {}", response.status_code),
        ));
    }
    let result = value
        .get("result")
        .ok_or_else(|| "consulta snapd sem result".to_string())?;
    let channel = result
        .get("tracking-channel")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .or_else(|| result.get("channel").and_then(Value::as_str))
        .unwrap_or("local");
    let publisher = result
        .get("publisher")
        .and_then(|publisher| {
            publisher
                .get("username")
                .and_then(Value::as_str)
                .or_else(|| publisher.get("display-name").and_then(Value::as_str))
        })
        .or_else(|| result.get("developer").and_then(Value::as_str))
        .unwrap_or("unknown")
        .to_string();
    Ok(Some(SnapInstalled {
        revision: revision_field(result)?,
        version: string_field(result, "version")?.into(),
        channel: canonical_channel(channel).unwrap_or_else(|_| channel.into()),
        snap_type: result
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("app")
            .into(),
        confinement: result
            .get("confinement")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        publisher,
    }))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SnapStoreCandidate {
    pub name: String,
    pub channel: String,
    pub revision: String,
    pub version: String,
    pub publisher: String,
    pub confinement: String,
    pub snap_type: String,
    pub size: u64,
}

fn parse_store_entry(entry: &Value, channel: &str) -> Result<SnapStoreCandidate, String> {
    let channels = entry
        .get("channels")
        .and_then(Value::as_object)
        .ok_or_else(|| "resposta da loja Snap sem canais".to_string())?;
    let selected = channels.get(channel).ok_or_else(|| {
        format!("canal {channel} não publicado para este Snap na arquitetura/loja consultada")
    })?;
    if entry.get("type").and_then(Value::as_str) != Some("app") {
        return Err("somente Snaps do tipo app são suportados nesta fatia".into());
    }
    if entry.get("devmode").and_then(Value::as_bool) == Some(true)
        || entry.get("jailmode").and_then(Value::as_bool) == Some(true)
    {
        return Err("snap exige modo devmode/jailmode não suportado".into());
    }
    let confinement = selected
        .get("confinement")
        .and_then(Value::as_str)
        .or_else(|| entry.get("confinement").and_then(Value::as_str))
        .unwrap_or_default();
    if confinement != "strict" {
        return Err(format!(
            "confinement {confinement:?} não suportado; somente strict é executável"
        ));
    }
    let publisher = entry
        .get("publisher")
        .and_then(|publisher| {
            publisher
                .get("username")
                .and_then(Value::as_str)
                .or_else(|| publisher.get("display-name").and_then(Value::as_str))
        })
        .or_else(|| entry.get("developer").and_then(Value::as_str))
        .unwrap_or("unknown")
        .to_string();
    Ok(SnapStoreCandidate {
        name: string_field(entry, "name")?.into(),
        channel: channel.into(),
        revision: revision_field(selected)?,
        version: string_field(selected, "version")?.into(),
        publisher,
        confinement: confinement.into(),
        snap_type: "app".into(),
        size: selected
            .get("size")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
    })
}

pub fn query_store_candidate_with_socket(
    socket: &Path,
    spec: &SnapPackageSpec,
) -> Result<SnapStoreCandidate, String> {
    let path = format!("/v2/find?name={}", percent_encode(&spec.name));
    let value = snapd_json(socket, "GET", &path, None)?;
    let entries = value
        .get("result")
        .and_then(Value::as_array)
        .ok_or_else(|| "busca snapd sem lista result".to_string())?;
    let entry = entries
        .iter()
        .find(|entry| entry.get("name").and_then(Value::as_str) == Some(spec.name.as_str()))
        .ok_or_else(|| format!("snap {} não encontrado na loja", spec.name))?;
    parse_store_entry(entry, &spec.channel)
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct SnapSearchResult {
    pub name: String,
    pub version: String,
    pub channel: String,
    pub publisher: String,
    pub summary: String,
}

pub fn query_snap_search_with_socket(
    socket: &Path,
    term: &str,
) -> Result<Vec<SnapSearchResult>, String> {
    if term.trim().is_empty() || term.len() > 128 || term.chars().any(char::is_control) {
        return Err("termo de busca Snap inválido".into());
    }
    let path = format!("/v2/find?q={}", percent_encode(term.trim()));
    let value = snapd_json(socket, "GET", &path, None)?;
    let entries = value
        .get("result")
        .and_then(Value::as_array)
        .ok_or_else(|| "busca snapd sem lista result".to_string())?;
    entries
        .iter()
        .take(50)
        .map(|entry| {
            let publisher = entry
                .get("publisher")
                .and_then(|publisher| {
                    publisher
                        .get("username")
                        .and_then(Value::as_str)
                        .or_else(|| publisher.get("display-name").and_then(Value::as_str))
                })
                .unwrap_or("unknown")
                .to_string();
            Ok(SnapSearchResult {
                name: string_field(entry, "name")?.into(),
                version: entry
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                channel: entry
                    .get("channel")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                publisher,
                summary: entry
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            })
        })
        .collect()
}

pub fn query_snap_search(term: &str) -> Result<Vec<SnapSearchResult>, String> {
    query_snap_search_with_socket(Path::new(SNAPD_SOCKET), term)
}

fn query_system_architecture(socket: &Path) -> Result<String, String> {
    let value = snapd_json(socket, "GET", "/v2/system-info", None)?;
    string_field(&value["result"], "architecture").map(str::to_string)
}

fn ensure_supported_installed(installed: &SnapInstalled) -> Result<(), String> {
    if installed.snap_type != "app" {
        return Err(format!(
            "snap tipo {} não é suportado; somente apps strict são gerenciados",
            installed.snap_type
        ));
    }
    if installed.confinement != "strict" {
        return Err(format!(
            "snap instalado com confinement {:?} não é suportado",
            installed.confinement
        ));
    }
    Ok(())
}

fn fingerprint_state(
    action: OperationAction,
    spec: &SnapPackageSpec,
    architecture: &str,
    candidate: Option<&SnapStoreCandidate>,
    installed: Option<&SnapInstalled>,
) -> String {
    let canonical = serde_json::json!({
        "action": action,
        "name": spec.name,
        "channel": spec.channel,
        "architecture": architecture,
        "candidate": candidate.map(|candidate| serde_json::json!({
            "revision": candidate.revision,
            "version": candidate.version,
            "publisher": candidate.publisher,
            "confinement": candidate.confinement,
            "size": candidate.size,
        })),
        "installed": installed.map(|installed| serde_json::json!({
            "revision": installed.revision,
            "version": installed.version,
            "channel": installed.channel,
            "publisher": installed.publisher,
            "type": installed.snap_type,
            "confinement": installed.confinement,
        })),
    });
    let encoded = serde_json::to_string(&canonical).expect("fingerprint snap serializável");
    let digest = Sha256::digest(encoded.as_bytes());
    use std::fmt::Write as _;
    digest.iter().fold(String::new(), |mut output, byte| {
        let _ = write!(output, "{byte:02x}");
        output
    })
}

pub fn build_snap_plan_with_socket(
    action: OperationAction,
    input: &str,
    now: u64,
    socket: &Path,
) -> Result<OperationPlan, String> {
    if action == OperationAction::Repair {
        return Err("reparo Snap não é suportado nesta fatia".into());
    }
    let spec = parse_snap_spec(input)?;
    let architecture = query_system_architecture(socket)?;
    let installed = query_installed_snap_with_socket(socket, &spec.name)?;
    if let Some(installed) = &installed {
        ensure_supported_installed(installed)?;
    }
    let candidate = if action == OperationAction::Remove {
        if installed.is_none() {
            return Err("remoção exige snap instalado".into());
        }
        let installed = installed.as_ref().expect("checked");
        if canonical_channel(&installed.channel).unwrap_or_else(|_| installed.channel.clone())
            != spec.channel
        {
            return Err(format!(
                "canal instalado {} diverge do canal explícito {}",
                installed.channel, spec.channel
            ));
        }
        None
    } else {
        Some(query_store_candidate_with_socket(socket, &spec)?)
    };
    if action == OperationAction::Install && installed.is_some() {
        return Err("snap já está instalado".into());
    }
    if action == OperationAction::Update {
        let installed = installed
            .as_ref()
            .ok_or_else(|| "atualização exige snap instalado".to_string())?;
        let candidate = candidate.as_ref().expect("update consulta loja");
        if installed.revision == candidate.revision && installed.channel == spec.channel {
            return Err("snap já está na revisão/canal candidatos".into());
        }
    }
    let fingerprint = fingerprint_state(
        action,
        &spec,
        &architecture,
        candidate.as_ref(),
        installed.as_ref(),
    );
    let desired_revision = candidate
        .as_ref()
        .map(|candidate| candidate.revision.as_str())
        .unwrap_or_else(|| {
            installed
                .as_ref()
                .expect("remove/install state")
                .revision
                .as_str()
        });
    let locator = format!("{}@{}/{}", spec.name, desired_revision, spec.channel);
    let mut target = Installation::new(ProviderId::Snap, Scope::System, &spec.name, &locator);
    target.architecture = Some(architecture);
    target.version = installed
        .as_ref()
        .map(|installed| installed.version.clone());
    target.revision = Some(fingerprint);
    target.origin = Some(spec.channel.clone());

    let target_effect = match action {
        OperationAction::Install => "snap_target_install",
        OperationAction::Update => "snap_target_refresh",
        OperationAction::Remove => "snap_target_remove",
        OperationAction::Repair => unreachable!(),
    };
    let mut effects = vec![PlannedEffect {
        kind: target_effect.into(),
        description: match action {
            OperationAction::Install => format!(
                "instalar {} revisão {} versão {} do canal {} via snapd",
                spec.name,
                desired_revision,
                candidate.as_ref().map(|c| c.version.as_str()).unwrap_or(""),
                spec.channel
            ),
            OperationAction::Update => format!(
                "refresh de {} para revisão {} versão {} no canal {} via snapd",
                spec.name,
                desired_revision,
                candidate.as_ref().map(|c| c.version.as_str()).unwrap_or(""),
                spec.channel
            ),
            OperationAction::Remove => format!(
                "remover {} revisão {} do canal {} via snapd sem purge",
                spec.name, desired_revision, spec.channel
            ),
            OperationAction::Repair => unreachable!(),
        },
        reversible: false,
    }];
    if action != OperationAction::Remove {
        effects.push(PlannedEffect {
            kind: "snapd_prerequisites".into(),
            description: "snapd pode baixar/instalar ou acionar bases e pré-requisitos exigidos pela revisão; essas tarefas aparecem na change assíncrona".into(),
            reversible: false,
        });
    }
    if action == OperationAction::Remove {
        effects.push(PlannedEffect {
            kind: "snap_data_snapshot_native".into(),
            description: "a remoção não usa purge; snapshots/dados gerenciados pelo snapd seguem a política nativa e não são apagados pelo Unify".into(),
            reversible: false,
        });
    }
    effects.push(PlannedEffect {
        kind: "rollback_not_guaranteed".into(),
        description: "não há rollback automático nem atomicidade com outros providers; snapd executa uma change assíncrona nativa".into(),
        reversible: false,
    });
    let mut plan = build_plan(PlanInput {
        action,
        target,
        created_at: now,
        valid_for_secs: 600,
        to_version: candidate.as_ref().map(|candidate| candidate.version.clone()),
        effects,
        preconditions: vec![
            PlanPrecondition {
                kind: "snapd_resolution_fingerprint".into(),
                description: "revisão, versão, canal, confinement e estado instalado permanecem idênticos antes do despacho".into(),
            },
            PlanPrecondition {
                kind: "snapd_change_queue_available".into(),
                description: "não há outra change snapd em progresso no momento do despacho".into(),
            },
        ],
        confidence: PlanConfidence::ProviderReported,
    })
    .map_err(|error| format!("plano Snap inválido: {error:?}"))?;
    plan.from_version = installed
        .as_ref()
        .map(|installed| installed.version.clone());
    Ok(plan)
}

pub fn build_snap_plan(
    action: OperationAction,
    input: &str,
    now: u64,
) -> Result<OperationPlan, String> {
    build_snap_plan_with_socket(action, input, now, Path::new(SNAPD_SOCKET))
}

fn plan_spec(plan: &OperationPlan) -> Result<SnapPackageSpec, String> {
    let channel = plan
        .target
        .origin
        .as_deref()
        .ok_or_else(|| "plano Snap sem canal explícito".to_string())?;
    parse_snap_spec(&format!("{}@{channel}", plan.target.native_id))
}

fn current_fingerprint(
    plan: &OperationPlan,
    socket: &Path,
) -> Result<(String, Option<SnapInstalled>), String> {
    let spec = plan_spec(plan)?;
    let architecture = query_system_architecture(socket)?;
    let installed = query_installed_snap_with_socket(socket, &spec.name)?;
    if let Some(installed) = &installed {
        ensure_supported_installed(installed)?;
    }
    let candidate = if plan.action == OperationAction::Remove {
        None
    } else {
        Some(query_store_candidate_with_socket(socket, &spec)?)
    };
    Ok((
        fingerprint_state(
            plan.action,
            &spec,
            &architecture,
            candidate.as_ref(),
            installed.as_ref(),
        ),
        installed,
    ))
}

pub fn snap_changes_busy_with_socket(socket: &Path) -> Result<bool, String> {
    let value = snapd_json(socket, "GET", "/v2/changes?select=in-progress", None)?;
    let count = value
        .get("result")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    Ok(count > 0)
}

pub fn validate_lifecycle_plan(
    plan: &OperationPlan,
    now: u64,
    config: &SnapLifecycleConfig,
) -> Result<(), String> {
    if !config.supported_host {
        return Err("host não é Ubuntu tradicional com snapd suportado nesta fatia".into());
    }
    if plan.schema_version != unify_core::PLAN_SCHEMA_VERSION {
        return Err("schema de plano incompatível".into());
    }
    if now >= plan.expires_at {
        return Err("plano expirado; replaneje contra o estado atual".into());
    }
    unify_core::validate_target(&plan.target)
        .map_err(|error| format!("alvo inseguro: {error:?}"))?;
    if plan.target.source.provider != ProviderId::Snap
        || plan.target.source.scope != Scope::System
        || plan.target.owner_uid.is_some()
    {
        return Err("somente alvos snap/system são executáveis nesta fatia".into());
    }
    if plan.action == OperationAction::Repair {
        return Err("reparo Snap não é suportado".into());
    }
    if !valid_snap_name(&plan.target.native_id) || plan.target.architecture.is_none() {
        return Err("alvo Snap deve usar nome nativo, arquitetura e canal explícitos".into());
    }
    if !plan
        .effects
        .iter()
        .any(|effect| effect.kind.starts_with("snap_target_"))
    {
        return Err("plano Snap exige efeito explícito do alvo".into());
    }
    let (fingerprint, installed) = current_fingerprint(plan, &config.socket)?;
    if Some(&fingerprint) != plan.target.revision.as_ref() {
        return Err("plano obsoleto: estado snapd/loja mudou após o planejamento".into());
    }
    match plan.action {
        OperationAction::Install if installed.is_some() => {
            Err("plano obsoleto: snap já está instalado".into())
        }
        OperationAction::Update | OperationAction::Remove if installed.is_none() => {
            Err("plano obsoleto: snap não está instalado".into())
        }
        _ => Ok(()),
    }
}

fn action_name(action: OperationAction) -> &'static str {
    match action {
        OperationAction::Install => "install",
        OperationAction::Update => "refresh",
        OperationAction::Remove => "remove",
        OperationAction::Repair => unreachable!(),
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SnapExecutionOutput {
    pub success: bool,
    pub change_id: String,
    pub status: String,
    pub detail: String,
    pub log_path: PathBuf,
}

pub fn snap_log_path(config: &SnapLifecycleConfig, operation_id: &str) -> PathBuf {
    config
        .transaction_log_dir
        .join(format!("{operation_id}.snap.log"))
}

fn task_progress(task: &Value) -> String {
    let summary = task
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("tarefa")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let status = task
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("desconhecido");
    let progress = task.get("progress");
    let done = progress
        .and_then(|progress| progress.get("done"))
        .and_then(Value::as_u64);
    let total = progress
        .and_then(|progress| progress.get("total"))
        .and_then(Value::as_u64);
    match (done, total) {
        (Some(done), Some(total)) if total > 0 => format!("{summary} [{status} {done}/{total}]"),
        _ => format!("{summary} [{status}]"),
    }
}

pub fn summarize_change(change: &Value) -> String {
    let result = change.get("result").unwrap_or(change);
    let id = result
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("desconhecida");
    let status = result
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("desconhecido");
    let kind = result
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("snapd-change");
    let tasks = result
        .get("tasks")
        .and_then(Value::as_array)
        .map(|tasks| {
            tasks
                .iter()
                .take(3)
                .map(task_progress)
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();
    let mut detail = format!("snapd change {id} {kind}: {status}");
    if !tasks.is_empty() {
        detail.push_str(&format!(" — {tasks}"));
    }
    detail.chars().take(700).collect()
}

fn parse_change_id(value: &Value) -> Result<String, String> {
    let change = value.get("change").or_else(|| {
        value
            .get("result")
            .and_then(|result| result.get("change"))
            .or_else(|| value.get("result").and_then(|result| result.get("id")))
    });
    let id = match change {
        Some(Value::String(value)) if !value.is_empty() => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        _ => return Err("resposta snapd sem change id".into()),
    };
    if id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("change id snapd inválido".into());
    }
    Ok(id)
}

pub fn execute_lifecycle_transaction(
    plan: &OperationPlan,
    operation_id: &str,
    config: &SnapLifecycleConfig,
    on_provider_started: impl FnOnce(),
    mut on_change_update: impl FnMut(&str),
) -> Result<SnapExecutionOutput, String> {
    if operation_id.len() > 128
        || !operation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("operation_id inválido para log de transação".into());
    }
    let spec = plan_spec(plan)?;
    if let Some(parent) = config.transaction_log_dir.parent() {
        let _ = parent;
    }
    std::fs::create_dir_all(&config.transaction_log_dir)
        .map_err(|error| format!("não foi possível criar diretório de log: {error}"))?;
    let log_path = snap_log_path(config, operation_id);
    let mut log = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&log_path)
        .map_err(|error| format!("não foi possível criar log snapd: {error}"))?;
    let mut request = serde_json::json!({
        "action": action_name(plan.action),
    });
    if plan.action != OperationAction::Remove {
        request["channel"] = Value::String(spec.channel.clone());
    }
    let body = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
    writeln!(
        log,
        "request POST /v2/snaps/{} {}",
        spec.name,
        String::from_utf8_lossy(&body)
    )
    .map_err(|error| error.to_string())?;
    let path = format!("/v2/snaps/{}", spec.name);
    let response = snapd_json(&config.socket, "POST", &path, Some(&body))?;
    writeln!(log, "response {}", response).map_err(|error| error.to_string())?;
    let change_id = parse_change_id(&response)?;
    writeln!(log, "snapd-change: {change_id}").map_err(|error| error.to_string())?;
    on_provider_started();

    let mut last_detail = String::new();
    loop {
        let change_path = format!("/v2/changes/{change_id}");
        let change = snapd_json(&config.socket, "GET", &change_path, None)
            .map_err(|error| format!("falha ao aguardar change snapd {change_id}: {error}"))?;
        let result = change
            .get("result")
            .ok_or_else(|| "change snapd sem result".to_string())?;
        let detail = summarize_change(&change);
        if detail != last_detail {
            writeln!(log, "change {detail}").map_err(|error| error.to_string())?;
            on_change_update(&detail);
            last_detail = detail.clone();
        }
        let ready = result
            .get("ready")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if ready {
            let status = result
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("desconhecido")
                .to_string();
            let error = result
                .get("err")
                .and_then(Value::as_str)
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let detail = if error.is_empty() {
                detail
            } else {
                format!("{detail}; erro: {error}")
            };
            writeln!(log, "ready status={status} detail={detail}")
                .map_err(|error| error.to_string())?;
            return Ok(SnapExecutionOutput {
                success: status == "Done",
                change_id,
                status,
                detail,
                log_path,
            });
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum SnapStateVerification {
    DesiredState,
    Unchanged,
    UnexpectedState(String),
    Inconclusive(String),
}

pub fn verify_lifecycle_state(
    plan: &OperationPlan,
    config: &SnapLifecycleConfig,
) -> SnapStateVerification {
    match verify_lifecycle_state_result(plan, config) {
        Ok(value) => value,
        Err(error) => SnapStateVerification::Inconclusive(error),
    }
}

fn verify_lifecycle_state_result(
    plan: &OperationPlan,
    config: &SnapLifecycleConfig,
) -> Result<SnapStateVerification, String> {
    let spec = plan_spec(plan)?;
    let installed = query_installed_snap_with_socket(&config.socket, &spec.name)?;
    if let Some(installed) = &installed {
        ensure_supported_installed(installed)?;
    }
    let locator_parts: Vec<_> = plan.target.locator.split('@').collect();
    let desired_revision_channel = locator_parts.get(1).copied().unwrap_or_default();
    let desired_revision = desired_revision_channel
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    match plan.action {
        OperationAction::Install | OperationAction::Update => {
            let Some(installed) = installed else {
                return Ok(SnapStateVerification::Unchanged);
            };
            if installed.revision == desired_revision && installed.channel == spec.channel {
                return Ok(SnapStateVerification::DesiredState);
            }
            let from_version = plan.from_version.as_ref().or(plan.target.version.as_ref());
            if plan.action == OperationAction::Update
                && from_version.is_some_and(|version| version == &installed.version)
            {
                return Ok(SnapStateVerification::Unchanged);
            }
            Ok(SnapStateVerification::UnexpectedState(format!(
                "instalado revisão {} canal {}; esperado revisão {} canal {}",
                installed.revision, installed.channel, desired_revision, spec.channel
            )))
        }
        OperationAction::Remove => {
            if installed.is_none() {
                Ok(SnapStateVerification::DesiredState)
            } else {
                let installed = installed.expect("checked");
                Ok(SnapStateVerification::UnexpectedState(format!(
                    "snap permanece instalado revisão {} canal {}",
                    installed.revision, installed.channel
                )))
            }
        }
        OperationAction::Repair => Err("reparo Snap não é suportado".into()),
    }
}

pub fn extract_change_id_from_log(log_path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(log_path).ok()?;
    text.lines().find_map(|line| {
        line.strip_prefix("snapd-change: ")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

pub fn query_change_with_socket(socket: &Path, change_id: &str) -> Result<Value, String> {
    if change_id.is_empty()
        || change_id.len() > 64
        || !change_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("change id inválido".into());
    }
    snapd_json(socket, "GET", &format!("/v2/changes/{change_id}"), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_specs_validate_names_and_channels() {
        let spec = parse_snap_spec("hello-world@latest/stable").unwrap();
        assert_eq!(spec.name, "hello-world");
        assert_eq!(spec.channel, "latest/stable");
        assert_eq!(canonical_channel("beta").unwrap(), "latest/beta");
        assert!(parse_snap_spec("hello-world").is_err());
        assert!(parse_snap_spec("Hello@stable").is_err());
        assert!(parse_snap_spec("hello-world@latest/stable/branch").is_err());
        assert!(parse_snap_spec("hello--bad@stable").is_err());
    }

    #[test]
    fn parses_store_channel_candidate() {
        let entry = serde_json::json!({
            "name":"hello-world",
            "type":"app",
            "devmode":false,
            "jailmode":false,
            "confinement":"strict",
            "publisher":{"username":"canonical"},
            "channels":{"latest/stable":{"revision":"29","version":"6.4","confinement":"strict","size":20480}}
        });
        let candidate = parse_store_entry(&entry, "latest/stable").unwrap();
        assert_eq!(candidate.revision, "29");
        assert_eq!(candidate.publisher, "canonical");
        assert_eq!(candidate.size, 20480);
        let classic = serde_json::json!({
            "name":"x1","type":"app","channels":{"latest/stable":{"revision":"1","version":"1","confinement":"classic"}}
        });
        assert!(parse_store_entry(&classic, "latest/stable").is_err());
    }

    #[test]
    fn summarizes_async_change_tasks() {
        let change = serde_json::json!({"result":{
            "id":"7","kind":"install-snap","status":"Doing",
            "tasks":[{"summary":"Download snap","status":"Doing","progress":{"done":1,"total":2}}]
        }});
        let detail = summarize_change(&change);
        assert!(detail.contains("change 7"));
        assert!(detail.contains("Doing"));
        assert!(detail.contains("1/2"));
    }
}
