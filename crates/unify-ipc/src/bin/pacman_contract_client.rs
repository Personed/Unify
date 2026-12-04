use anyhow::{bail, Context, Result};
use unify_core::{
    build_plan, Installation, OperationAction, OperationPlan, PlanConfidence, PlanConfirmation,
    PlanInput, PlanPrecondition, PlannedEffect, ProviderId, Scope,
};
use unify_ipc::{IPC_NAME, IPC_PATH};
use unify_providers::pacman::{
    build_full_system_upgrade_plan, build_package_plan, query_local_package_with_executable,
    query_package_info, sync_database_state, PACMAN_SYSTEM_RESOURCE_KEY,
};

const PACMAN: &str = "/usr/bin/pacman";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn sync_state() -> Result<unify_providers::pacman::SyncDatabaseState> {
    sync_database_state(
        std::path::Path::new("/var/lib/pacman/sync"),
        now(),
        7 * 86_400,
    )
}

fn planned_request(plan: OperationPlan, idempotency_key: &str) -> serde_json::Value {
    let confirmation = PlanConfirmation {
        plan_id: plan.id.clone(),
        effects_fingerprint: plan.effects_fingerprint.clone(),
        confirmed_at: now(),
    };
    serde_json::json!({
        "schema_version": 1,
        "idempotency_key": idempotency_key,
        "plan": plan,
        "confirmation": confirmation,
        "resource_key": PACMAN_SYSTEM_RESOURCE_KEY,
    })
}

fn package_target(
    name: &str,
    version: &str,
    repository: Option<&str>,
    arch: Option<&str>,
) -> Installation {
    let mut target = Installation::new(ProviderId::Pacman, Scope::System, name, name);
    target.version = Some(version.into());
    target.origin = repository.map(str::to_string);
    target.architecture = arch.map(str::to_string);
    target
}

fn make_plan(action: OperationAction, package: Option<&str>) -> Result<OperationPlan> {
    let state = sync_state()?;
    match action {
        OperationAction::Install => {
            let package = package.context("install exige pacote")?;
            let info = query_package_info(package, None)?;
            let target = package_target(
                &info.name,
                &info.version,
                Some(&info.repository),
                Some(&info.architecture),
            );
            build_package_plan(&info, action, target, now(), state)
                .map_err(|error| anyhow::anyhow!("plano install inválido: {error:?}"))
        }
        OperationAction::Update => {
            let Some(package) = package else {
                return build_full_system_upgrade_plan(now(), state)
                    .map_err(|error| anyhow::anyhow!("plano update-system inválido: {error:?}"));
            };
            let local = query_local_package_with_executable(PACMAN, package)
                .map_err(anyhow::Error::msg)?
                .ok_or_else(|| anyhow::anyhow!("pacote {package} não está instalado"))?;
            let info = query_package_info(package, None)?;
            let target = package_target(
                &local.name,
                &local.version,
                Some(&info.repository),
                Some(&info.architecture),
            );
            build_package_plan(&info, action, target, now(), state)
                .map_err(|error| anyhow::anyhow!("plano update inválido: {error:?}"))
        }
        OperationAction::Repair => {
            bail!("repair não faz parte deste cliente de contrato de lifecycle")
        }
        OperationAction::Remove => {
            let package = package.context("remove exige pacote")?;
            let local = query_local_package_with_executable(PACMAN, package)
                .map_err(anyhow::Error::msg)?
                .ok_or_else(|| anyhow::anyhow!("pacote {package} não está instalado"))?;
            let target = package_target(&local.name, &local.version, None, None);
            build_plan(PlanInput {
                action,
                target,
                created_at: now(),
                valid_for_secs: 900,
                to_version: None,
                effects: vec![
                    PlannedEffect {
                        kind: "pacman_package".into(),
                        description: format!("Remove {}", local.name),
                        reversible: false,
                    },
                    PlannedEffect {
                        kind: "pacman_user_data".into(),
                        description:
                            "dados pessoais fora da base de pacotes são preservados por padrão"
                                .into(),
                        reversible: false,
                    },
                ],
                preconditions: vec![PlanPrecondition {
                    kind: "exact_installed_version".into(),
                    description: format!("{} {} permanece instalado", local.name, local.version),
                }],
                confidence: PlanConfidence::ProviderReported,
            })
            .map_err(|error| anyhow::anyhow!("plano remove inválido: {error:?}"))
        }
    }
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
                Some("update-system") => OperationAction::Update,
                other => bail!("ação de plano inválida: {other:?}"),
            };
            let package = if args.get(2).map(String::as_str) == Some("update-system") {
                None
            } else {
                Some(args.get(3).context("pacote ausente")?.as_str())
            };
            let key = args.get(4).map(String::as_str).unwrap_or("manual-key");
            println!(
                "{}",
                serde_json::to_string_pretty(&planned_request(make_plan(action, package)?, key))?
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
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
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
            "uso: pacman_contract_client plan-json <install|update|remove|update-system> [pacote] [idempotency] | submit ARQUIVO | get ID | wait ID | cancel ID"
        ),
    }
    Ok(())
}
