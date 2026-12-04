use anyhow::{ensure, Context, Result};
use rustix::fs::{open, Mode, OFlags};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub const APPIMAGE_HEADER_BYTES: u64 = 11;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct AppImageDiscoveryLimits {
    pub max_roots: usize,
    pub max_entries: usize,
    pub max_candidates: usize,
    pub max_probe_bytes: u64,
}

impl Default for AppImageDiscoveryLimits {
    fn default() -> Self {
        let max_candidates = 10_000;
        Self {
            max_roots: 64,
            max_entries: 100_000,
            max_candidates,
            max_probe_bytes: max_candidates as u64 * APPIMAGE_HEADER_BYTES,
        }
    }
}

pub struct AppImages {
    roots: Vec<PathBuf>,
    require_roots: bool,
    limits: AppImageDiscoveryLimits,
}

impl AppImages {
    pub fn new(roots: Vec<PathBuf>, require_roots: bool) -> Self {
        Self::with_limits(roots, require_roots, AppImageDiscoveryLimits::default())
    }

    pub fn with_limits(
        roots: Vec<PathBuf>,
        require_roots: bool,
        limits: AppImageDiscoveryLimits,
    ) -> Self {
        Self {
            roots,
            require_roots,
            limits,
        }
    }
}

impl Provider for AppImages {
    fn source(&self) -> Source {
        Source::new(ProviderId::AppImage, Scope::User)
    }

    fn capabilities(&self) -> Capabilities {
        crate::native_capabilities(ProviderId::AppImage)
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        ensure!(
            self.roots.len() <= self.limits.max_roots,
            "a descoberta de AppImages excedeu o limite de raízes"
        );
        let mut paths = BTreeSet::new();
        let mut entries_seen = 0_usize;
        let mut candidates = 0_usize;
        let mut probe_bytes = 0_u64;
        for configured_root in &self.roots {
            match fs::symlink_metadata(configured_root) {
                Ok(metadata) => ensure!(
                    metadata.file_type().is_dir(),
                    "raiz de AppImages não é um diretório real: {}",
                    configured_root.display()
                ),
                Err(error) if error.kind() == io::ErrorKind::NotFound && !self.require_roots => {
                    continue
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("diretório {}", configured_root.display()))
                }
            }
            let root = match configured_root.canonicalize() {
                Ok(root) => root,
                Err(error) if error.kind() == io::ErrorKind::NotFound && !self.require_roots => {
                    continue
                }
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("diretório {}", configured_root.display()))
                }
            };
            ensure!(
                root.is_dir(),
                "raiz de AppImages não é um diretório real: {}",
                root.display()
            );
            // A descoberta é deliberadamente não recursiva: profundidade máxima 1.
            for entry in
                fs::read_dir(&root).with_context(|| format!("diretório {}", root.display()))?
            {
                entries_seen += 1;
                ensure!(
                    entries_seen <= self.limits.max_entries,
                    "a descoberta de AppImages excedeu o limite de itens"
                );
                let entry = entry?;
                let path = entry.path();
                let extension_matches = path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("appimage"));
                if !extension_matches || !entry.file_type()?.is_file() {
                    continue;
                }
                candidates += 1;
                ensure!(
                    candidates <= self.limits.max_candidates,
                    "a descoberta de AppImages excedeu o limite de candidatos"
                );
                let (matches, bytes_read) = has_signature(&path)?;
                probe_bytes = probe_bytes.saturating_add(bytes_read);
                ensure!(
                    probe_bytes <= self.limits.max_probe_bytes,
                    "a descoberta de AppImages excedeu o limite de bytes lidos"
                );
                if matches {
                    paths.insert(path);
                }
            }
        }

        Ok(paths
            .into_iter()
            .map(|path| {
                let locator = encode_path(&path);
                let mut install =
                    Installation::new(ProviderId::AppImage, Scope::User, &locator, &locator);
                // JSON paths must be UTF-8. The locator preserves all bytes independently.
                install.path = Some(PathBuf::from(path.to_string_lossy().into_owned()));
                install
            })
            .collect())
    }
}

fn has_signature(path: &Path) -> Result<(bool, u64)> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
    .with_context(|| format!("AppImage {}", path.display()))?;
    let mut file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Ok((false, 0));
    }

    let mut header = [0; APPIMAGE_HEADER_BYTES as usize];
    let mut read = 0_usize;
    while read < header.len() {
        match file.read(&mut header[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("AppImage {}", path.display()))
            }
        }
    }
    let matches = read == header.len()
        && &header[..4] == b"\x7fELF"
        && matches!(header[4], 1 | 2)
        && matches!(header[5], 1 | 2)
        && header[6] == 1
        && &header[8..10] == b"AI"
        && matches!(header[10], 1 | 2);
    Ok((matches, read as u64))
}

fn encode_path(path: &Path) -> String {
    use std::fmt::Write;
    let bytes = path.as_os_str().as_bytes();
    let mut locator = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/._- ".contains(&byte) {
            locator.push(char::from(byte));
        } else {
            write!(&mut locator, "%{byte:02X}").expect("escrita em String");
        }
    }
    locator
}
