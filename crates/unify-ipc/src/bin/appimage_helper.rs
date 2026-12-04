use anyhow::{bail, Context, Result};
use unify_providers::appimage_managed::{
    decode_path_hex, import_appimage, remove_appimage, update_appimage, validate_digest,
};
use unify_providers::flatpak::lookup_host_user_account;

fn real_uid() -> Result<u32> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .context("Uid real ausente")?
        .parse()
        .context("Uid inválido")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let uid = real_uid()?;
    if uid == 0 {
        bail!("helper de AppImage user não pode executar como root");
    }
    let account = lookup_host_user_account(uid).map_err(anyhow::Error::msg)?;
    match args.get(1).map(String::as_str) {
        Some("import") if args.len() == 5 => {
            let digest = args.get(2).context("digest ausente")?;
            let origin_hex = args.get(3).context("origem ausente")?;
            let architecture = args.get(4).context("arquitetura ausente")?;
            validate_digest(digest)?;
            let origin = decode_path_hex(origin_hex)?;
            import_appimage(&account.home, &origin, digest, architecture, uid, now())?;
            println!("imported:{digest}");
        }
        Some("remove") if args.len() == 3 => {
            let digest = args.get(2).context("digest ausente")?;
            validate_digest(digest)?;
            remove_appimage(&account.home, digest, uid)?;
            println!("removed:{digest}");
        }
        Some("update") if args.len() == 5 => {
            let current_digest = args.get(2).context("digest atual ausente")?;
            let new_digest = args.get(3).context("digest novo ausente")?;
            let encoded_source = args.get(4).context("origem ausente")?;
            validate_digest(current_digest)?;
            validate_digest(new_digest)?;
            update_appimage(
                &account.home,
                current_digest,
                new_digest,
                encoded_source,
                uid,
                now(),
            )?;
            println!("updated:{current_digest}:{new_digest}");
        }
        _ => bail!("uso: unify-appimage-helper import DIGEST ORIGEM_HEX ARCH | remove DIGEST | update DIGEST_ATUAL DIGEST_NOVO ORIGEM"),
    }
    Ok(())
}
