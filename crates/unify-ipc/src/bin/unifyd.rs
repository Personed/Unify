use unify_ipc::executor::{
    spawn_appimage_lifecycle_executor, spawn_apt_lifecycle_executor, spawn_dnf_lifecycle_executor,
    spawn_flatpak_lifecycle_executor, spawn_pacman_lifecycle_executor,
    spawn_snap_lifecycle_executor, spawn_zypper_lifecycle_executor,
};
use unify_ipc::{recover_interrupted_operations, serve_system, Manager};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let journal_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/var/lib/unify/operations.sqlite3".into());
    let recovered = recover_interrupted_operations(std::path::Path::new(&journal_path))?;
    println!("unifyd journal recuperado: operacoes_interrompidas={recovered}");
    let journal_path: std::path::PathBuf = journal_path.into();
    let _pacman_executor = spawn_pacman_lifecycle_executor(journal_path.clone());
    let _apt_executor = spawn_apt_lifecycle_executor(journal_path.clone());
    let _dnf_executor = spawn_dnf_lifecycle_executor(journal_path.clone());
    let _zypper_executor = spawn_zypper_lifecycle_executor(journal_path.clone());
    let _snap_executor = spawn_snap_lifecycle_executor(journal_path.clone());
    let _flatpak_executor = spawn_flatpak_lifecycle_executor(journal_path.clone());
    let _appimage_executor = spawn_appimage_lifecycle_executor(journal_path.clone());
    let _connection = serve_system(Manager::new(journal_path).with_polkit_authorization()).await?;
    println!("unifyd pronto");
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
    }
}
