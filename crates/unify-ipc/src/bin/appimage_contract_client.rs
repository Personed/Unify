use anyhow::{bail, Context, Result};
use std::{ffi::OsString, path::PathBuf};
use unify_core::{OperationAction, PlanConfirmation};
use unify_ipc::{IPC_NAME, IPC_PATH};
use unify_providers::appimage_managed::{
    appimage_user_resource_key, build_import_plan, build_remove_plan, build_update_plan,
    AppImageUpdateSource,
};
use unify_providers::flatpak::lookup_host_user_account;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn caller_uid() -> Result<u32> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .context("Uid real ausente")?
        .parse()
        .context("Uid inválido")
}

fn planned_request(plan: unify_core::OperationPlan, key: &str) -> serde_json::Value {
    let confirmation = PlanConfirmation {
        plan_id: plan.id.clone(),
        effects_fingerprint: plan.effects_fingerprint.clone(),
        confirmed_at: now(),
    };
    serde_json::json!({
        "schema_version": 1,
        "idempotency_key": key,
        "plan": plan,
        "confirmation": confirmation,
        "resource_key": appimage_user_resource_key(plan.target.owner_uid.unwrap_or(0)),
    })
}

async fn call(method: &str, argument: &str) -> Result<String> {
    let connection = zbus::Connection::system().await?;
    let proxy = zbus::Proxy::new(&connection, IPC_NAME, IPC_PATH, IPC_NAME).await?;
    Ok(proxy.call(method, &(argument,)).await?)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<OsString> = std::env::args_os().collect();
    match args.get(1).and_then(|value| value.to_str()) {
        Some("plan-json") => {
            let uid = caller_uid()?;
            let account = lookup_host_user_account(uid).map_err(anyhow::Error::msg)?;
            let plan = match args.get(2).and_then(|value| value.to_str()) {
                Some("install") => build_import_plan(
                    &PathBuf::from(args.get(3).context("caminho ausente")?.clone()),
                    uid,
                    now(),
                )?,
                Some("remove") => build_remove_plan(
                    &account.home,
                    args.get(3).and_then(|value| value.to_str()).context("digest ausente")?,
                    uid,
                    now(),
                )?,
                Some("update") => {
                    let digest = args.get(3).and_then(|value| value.to_str()).context("digest atual ausente")?;
                    let source = match args.get(4).and_then(|value| value.to_str()) {
                        Some("file") => AppImageUpdateSource::File(PathBuf::from(
                            args.get(5).context("caminho da atualização ausente")?.clone(),
                        )),
                        Some("url") => AppImageUpdateSource::Url(
                            args.get(5).and_then(|value| value.to_str()).context("URL ausente")?.into(),
                        ),
                        other => bail!("origem inválida: {other:?}; use file ou url"),
                    };
                    let new_digest = args.get(6).and_then(|value| value.to_str()).context("digest novo ausente")?;
                    build_update_plan(&account.home, digest, &source, new_digest, uid, now())?
                }
                other => bail!("ação inválida: {other:?}; use install, remove ou update"),
            };
            if !matches!(plan.action, OperationAction::Install | OperationAction::Remove | OperationAction::Update) {
                bail!("ação não suportada");
            }
            let key_position = if args.get(2).and_then(|value| value.to_str()) == Some("update") { 7 } else { 4 };
            let key = args.get(key_position).and_then(|value| value.to_str()).unwrap_or("manual-key");
            println!("{}", serde_json::to_string_pretty(&planned_request(plan, key))?);
        }
        Some("submit") => {
            let path = args.get(2).context("arquivo de pedido ausente")?;
            let request = std::fs::read_to_string(path)?;
            println!("{}", call("SubmitPlannedOperation", request.trim()).await?);
        }
        Some("get") => println!("{}", call("GetOperation", args.get(2).and_then(|value| value.to_str()).context("id ausente")?).await?),
        Some("cancel") => println!("{}", call("CancelOperation", args.get(2).and_then(|value| value.to_str()).context("id ausente")?).await?),
        Some("wait") => {
            let id = args.get(2).and_then(|value| value.to_str()).context("id ausente")?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
            loop {
                let text = call("GetOperation", id).await?;
                let value: serde_json::Value = serde_json::from_str(&text)?;
                let status = value["status"].as_str().unwrap_or_default();
                if matches!(status, "SuccessConfirmed" | "Failed" | "Cancelled" | "PartialFailure") {
                    println!("{text}");
                    return Ok(());
                }
                if std::time::Instant::now() > deadline {
                    bail!("timeout aguardando operação; último estado {text}");
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
        }
        _ => bail!(
            "uso: appimage_contract_client plan-json install CAMINHO [idempotency] | plan-json remove DIGEST [idempotency] | plan-json update DIGEST file CAMINHO DIGEST_NOVO [idempotency] | plan-json update DIGEST url URL DIGEST_NOVO [idempotency] | submit ARQUIVO | get ID | wait ID | cancel ID"
        ),
    }
    Ok(())
}
