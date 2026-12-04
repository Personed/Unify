use unify_ipc::IPC_SCHEMA_VERSION;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let action = std::env::args().nth(1).unwrap_or_else(|| "update".into());
    let target = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "pacman/system/bash".into());
    let scope = std::env::args().nth(3).unwrap_or_else(|| "system".into());
    let connection = zbus::Connection::system().await?;
    let proxy = zbus::Proxy::new(
        &connection,
        unify_ipc::IPC_NAME,
        unify_ipc::IPC_PATH,
        unify_ipc::IPC_NAME,
    )
    .await?;
    let request = serde_json::json!({
        "schema_version": IPC_SCHEMA_VERSION,
        "idempotency_key": format!("ipc-test-{}-{}", action, target.replace('/', "-")),
        "plan_id": format!("plan-{action}"),
        "provider": "pacman",
        "scope": scope,
        "action": action,
        "target_key": target,
        "resource_key": "pacman/system"
    })
    .to_string();
    match proxy
        .call::<_, _, String>("SubmitOperation", &(request,))
        .await
    {
        Ok(reply) => println!("ok {reply}"),
        Err(error) => println!(
            "err {}",
            unify_ipc::actionable_ipc_diagnostic(&error.to_string())
        ),
    }
    Ok(())
}
