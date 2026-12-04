use anyhow::{bail, Context, Result};
use unify_core::{
    Installation, OperationAction, OperationPlan, PlanConfirmation, ProviderId, Scope,
};
use unify_ipc::{IPC_NAME, IPC_PATH};
use unify_providers::flatpak::{
    build_flatpak_plan, flatpak_user_resource_key, query_installed_info_direct,
    query_remote_info_direct, query_remote_refs_direct, FlatpakReference,
    FLATPAK_SYSTEM_RESOURCE_KEY,
};

const FLATPAK: &str = "/usr/bin/flatpak";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn caller_uid() -> Result<u32> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let line = status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .context("Uid ausente em /proc/self/status")?;
    line.split_ascii_whitespace()
        .nth(1)
        .context("Uid real ausente")?
        .parse()
        .context("Uid inválido")
}

fn parse_scope(value: Option<&String>) -> Result<Scope> {
    match value.map(String::as_str) {
        Some("--user") => Ok(Scope::User),
        Some("--system") => Ok(Scope::System),
        other => bail!("escopo inválido: {other:?}; use --user ou --system"),
    }
}

fn target(scope: Scope, reference: &str, remote: &str) -> Result<Installation> {
    let parsed = FlatpakReference::app(reference).map_err(anyhow::Error::msg)?;
    let mut target = Installation::new(ProviderId::Flatpak, scope, &parsed.id, &parsed.full());
    target.origin = Some(remote.into());
    target.architecture = Some(parsed.arch);
    if scope == Scope::User {
        target.owner_uid = Some(caller_uid()?);
    }
    Ok(target)
}

fn make_plan(
    action: OperationAction,
    scope: Scope,
    remote: &str,
    reference: &str,
) -> Result<OperationPlan> {
    let target = target(scope, reference, remote)?;
    let remote_info =
        query_remote_info_direct(FLATPAK, scope, remote, reference).map_err(anyhow::Error::msg)?;
    let installed =
        query_installed_info_direct(FLATPAK, scope, reference).map_err(anyhow::Error::msg)?;
    build_flatpak_plan(action, target, &remote_info, installed.as_ref(), now())
        .map_err(anyhow::Error::msg)
}

fn planned_request(plan: OperationPlan, idempotency_key: &str) -> serde_json::Value {
    let confirmation = PlanConfirmation {
        plan_id: plan.id.clone(),
        effects_fingerprint: plan.effects_fingerprint.clone(),
        confirmed_at: now(),
    };
    let resource_key = match plan.target.source.scope {
        Scope::System => FLATPAK_SYSTEM_RESOURCE_KEY.to_string(),
        Scope::User => flatpak_user_resource_key(plan.target.owner_uid.unwrap_or(0)),
    };
    serde_json::json!({
        "schema_version": 1,
        "idempotency_key": idempotency_key,
        "plan": plan,
        "confirmation": confirmation,
        "resource_key": resource_key,
    })
}

async fn call(method: &str, argument: &str) -> Result<String> {
    let connection = zbus::Connection::system().await?;
    let proxy = zbus::Proxy::new(&connection, IPC_NAME, IPC_PATH, IPC_NAME).await?;
    Ok(proxy.call(method, &(argument,)).await?)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("plan-json") => {
            let action = match args.get(2).map(String::as_str) {
                Some("install") => OperationAction::Install,
                Some("update") => OperationAction::Update,
                Some("remove") => OperationAction::Remove,
                other => bail!("ação de plano inválida: {other:?}"),
            };
            let scope = parse_scope(args.get(3))?;
            let remote = args.get(4).context("remote ausente")?;
            let reference = args.get(5).context("ref ausente")?;
            let key = args.get(6).map(String::as_str).unwrap_or("manual-key");
            println!(
                "{}",
                serde_json::to_string_pretty(&planned_request(
                    make_plan(action, scope, remote, reference)?,
                    key
                ))?
            );
        }
        Some("search") => {
            let scope = parse_scope(args.get(2))?;
            let remote = args.get(3).context("remote ausente")?;
            let term = args.get(4).context("termo ausente")?.to_ascii_lowercase();
            let refs = query_remote_refs_direct(FLATPAK, scope, remote).map_err(anyhow::Error::msg)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &refs.into_iter()
                        .filter(|reference| reference.to_ascii_lowercase().contains(&term))
                        .collect::<Vec<_>>()
                )?
            );
        }
        Some("submit") => {
            let path = args.get(2).context("arquivo de pedido ausente")?;
            let request = std::fs::read_to_string(path)?;
            println!("{}", call("SubmitPlannedOperation", request.trim()).await?);
        }
        Some("get") => {
            println!("{}", call("GetOperation", args.get(2).context("id ausente")?).await?);
        }
        Some("cancel") => {
            println!("{}", call("CancelOperation", args.get(2).context("id ausente")?).await?);
        }
        Some("wait") => {
            let id = args.get(2).context("id ausente")?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
            loop {
                let text = call("GetOperation", id).await?;
                let value: serde_json::Value = serde_json::from_str(&text)?;
                let status = value["status"].as_str().unwrap_or_default();
                if matches!(
                    status,
                    "SuccessConfirmed" | "Failed" | "Cancelled" | "PartialFailure"
                ) {
                    println!("{text}");
                    return Ok(());
                }
                if std::time::Instant::now() > deadline {
                    bail!("timeout aguardando operação; último estado {text}");
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
        _ => bail!(
            "uso: flatpak_contract_client plan-json <install|update|remove> <--user|--system> REMOTE REF [idempotency] | search <--user|--system> REMOTE TERMO | submit ARQUIVO | get ID | wait ID | cancel ID"
        ),
    }
    Ok(())
}
