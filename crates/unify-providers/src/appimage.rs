use anyhow::{Context, Result};
use rustix::fs::{open, Mode, OFlags};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub struct AppImages {
    roots: Vec<PathBuf>,
    require_roots: bool,
}

impl AppImages {
    pub fn new(roots: Vec<PathBuf>, require_roots: bool) -> Self {
        Self {
            roots,
            require_roots,
        }
    }
}

impl Provider for AppImages {
    fn source(&self) -> Source {
        Source::new(ProviderId::AppImage, Scope::User)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::READ_ONLY
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        let mut paths = BTreeSet::new();
        for root in &self.roots {
            let root = match root.canonicalize() {
                Ok(root) => root,
                Err(error) if error.kind() == io::ErrorKind::NotFound && !self.require_roots => {
                    continue
                }
                Err(error) => {
                    return Err(error).with_context(|| format!("diretório {}", root.display()))
                }
            };
            for entry in
                fs::read_dir(&root).with_context(|| format!("diretório {}", root.display()))?
            {
                let entry = entry?;
                let path = entry.path();
                let extension_matches = path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("appimage"));
                if extension_matches && entry.file_type()?.is_file() && has_signature(&path)? {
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

fn has_signature(path: &Path) -> Result<bool> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
    .with_context(|| format!("AppImage {}", path.display()))?;
    let mut file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Ok(false);
    }

    let mut header = [0; 11];
    match file.read_exact(&mut header) {
        Ok(()) => Ok(&header[..4] == b"\x7fELF"
            && matches!(header[4], 1 | 2)
            && matches!(header[5], 1 | 2)
            && header[6] == 1
            && &header[8..10] == b"AI"
            && matches!(header[10], 1 | 2)),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error).with_context(|| format!("AppImage {}", path.display())),
    }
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
