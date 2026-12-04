use anyhow::{ensure, Context, Result};
use rustix::{
    fd::OwnedFd,
    fs::{open, openat, statat, AtFlags, Dir, FileType, Mode, OFlags},
    io::Errno,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    os::unix::ffi::OsStringExt,
    path::{Component, Path, PathBuf},
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Source};

const MAX_ENTRY_BYTES: u64 = 1024 * 1024;
const MAX_DIRECTORY_COUNT: usize = 4096;
const MAX_TREE_ENTRIES: usize = 100_000;
const MAX_DESKTOP_ENTRIES: usize = 20_000;
const MAX_TOTAL_DESKTOP_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct DesktopDiscoveryLimits {
    pub max_roots: usize,
    pub max_depth: usize,
    pub max_entry_bytes: u64,
    pub max_directory_count: usize,
    pub max_tree_entries: usize,
    pub max_desktop_entries: usize,
    pub max_total_desktop_bytes: u64,
}

impl Default for DesktopDiscoveryLimits {
    fn default() -> Self {
        Self {
            max_roots: 64,
            max_depth: 16,
            max_entry_bytes: MAX_ENTRY_BYTES,
            max_directory_count: MAX_DIRECTORY_COUNT,
            max_tree_entries: MAX_TREE_ENTRIES,
            max_desktop_entries: MAX_DESKTOP_ENTRIES,
            max_total_desktop_bytes: MAX_TOTAL_DESKTOP_BYTES,
        }
    }
}

pub struct DesktopEntries {
    source: Source,
    directories: Vec<PathBuf>,
    limits: DesktopDiscoveryLimits,
}

impl DesktopEntries {
    pub fn new(source: Source, directories: Vec<PathBuf>) -> Self {
        Self::with_limits(source, directories, DesktopDiscoveryLimits::default())
    }

    pub fn with_limits(
        source: Source,
        directories: Vec<PathBuf>,
        limits: DesktopDiscoveryLimits,
    ) -> Self {
        Self {
            source,
            directories,
            limits,
        }
    }
}

impl Provider for DesktopEntries {
    fn source(&self) -> Source {
        self.source
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::READ_ONLY
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        ensure!(
            self.source.provider == ProviderId::DesktopEntry,
            "fonte incompatível com provider de entradas desktop"
        );

        ensure!(
            self.directories.len() <= self.limits.max_roots,
            "a descoberta de entradas desktop excedeu o limite de raízes"
        );
        let mut installations = BTreeMap::new();
        for directory in &self.directories {
            let root = absolute_path(directory)?;
            match fs::symlink_metadata(&root) {
                Ok(metadata) => ensure!(
                    metadata.file_type().is_dir(),
                    "raiz de entradas desktop não é um diretório real: {}",
                    root.display()
                ),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("diretório desktop {}", root.display()))
                }
            }

            let root = fs::canonicalize(&root)?;
            let directory_fd = open(
                &root,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)
            .with_context(|| format!("diretório desktop {}", root.display()))?;
            discover_tree(
                root,
                directory_fd,
                self.source,
                self.limits,
                &mut installations,
            )?;
        }

        Ok(installations.into_values().collect())
    }
}

fn discover_tree(
    root: PathBuf,
    root_fd: OwnedFd,
    source: Source,
    limits: DesktopDiscoveryLimits,
    installations: &mut BTreeMap<String, Installation>,
) -> Result<()> {
    let desktop_root = root.clone();
    let mut pending = vec![(root, root_fd, 0_usize)];
    let mut visited = BTreeSet::new();
    let mut tree_entries = 0;
    let mut desktop_entries = 0;
    let mut total_desktop_bytes = 0_u64;

    while let Some((directory, directory_fd, depth)) = pending.pop() {
        let mut entries = Dir::new(directory_fd)
            .map_err(io::Error::from)
            .with_context(|| format!("lendo diretório desktop {}", directory.display()))?;
        let directory_stat = entries.stat().map_err(io::Error::from)?;
        if !visited.insert((directory_stat.st_dev, directory_stat.st_ino)) {
            continue;
        }
        ensure!(
            visited.len() <= limits.max_directory_count,
            "a árvore de entradas desktop excedeu o limite de diretórios"
        );

        while let Some(entry) = entries.read() {
            let entry = entry
                .map_err(io::Error::from)
                .with_context(|| format!("enumerando diretório {}", directory.display()))?;
            tree_entries += 1;
            ensure!(
                tree_entries <= limits.max_tree_entries,
                "a árvore de entradas desktop excedeu o limite de itens"
            );
            let name = entry.file_name();
            let name_bytes = name.to_bytes();
            if name_bytes == b"." || name_bytes == b".." {
                continue;
            }
            let child_path = directory.join(std::ffi::OsString::from_vec(name_bytes.to_vec()));
            let parent_fd = entries.fd().map_err(io::Error::from)?;
            let metadata = match statat(parent_fd, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(metadata) => metadata,
                Err(Errno::NOENT) => continue,
                Err(error) => {
                    return Err(io::Error::from(error))
                        .with_context(|| format!("validando entrada em {}", child_path.display()))
                }
            };

            match FileType::from_raw_mode(metadata.st_mode) {
                FileType::Directory => {
                    let child_fd = match openat(
                        parent_fd,
                        name,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::empty(),
                    ) {
                        Ok(fd) => fd,
                        Err(Errno::NOENT | Errno::LOOP) => continue,
                        Err(error) => {
                            return Err(io::Error::from(error)).with_context(|| {
                                format!("abrindo diretório {}", child_path.display())
                            })
                        }
                    };
                    let child_depth = depth + 1;
                    ensure!(
                        child_depth <= limits.max_depth,
                        "a árvore de entradas desktop excedeu o limite de profundidade"
                    );
                    pending.push((child_path, child_fd, child_depth));
                }
                FileType::RegularFile if name_bytes.ends_with(b".desktop") => {
                    desktop_entries += 1;
                    ensure!(
                        desktop_entries <= limits.max_desktop_entries,
                        "a árvore de entradas desktop excedeu o limite de arquivos .desktop"
                    );
                    if metadata.st_size < 0 || metadata.st_size as u64 > limits.max_entry_bytes {
                        continue;
                    }
                    total_desktop_bytes =
                        total_desktop_bytes.saturating_add(metadata.st_size as u64);
                    ensure!(
                        total_desktop_bytes <= limits.max_total_desktop_bytes,
                        "a árvore de entradas desktop excedeu o limite total de bytes"
                    );
                    let file = match openat(
                        parent_fd,
                        name,
                        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                        Mode::empty(),
                    ) {
                        Ok(fd) => File::from(fd),
                        Err(Errno::NOENT | Errno::LOOP) => continue,
                        Err(error) => {
                            return Err(io::Error::from(error)).with_context(|| {
                                format!("abrindo entrada desktop em {}", child_path.display())
                            })
                        }
                    };
                    let file_metadata = file.metadata()?;
                    if !file_metadata.is_file() || file_metadata.len() > limits.max_entry_bytes {
                        continue;
                    }
                    let Some(display_name) = read_display_name(file, limits.max_entry_bytes)?
                    else {
                        continue;
                    };
                    let Some(native_id) = child_path.to_str().map(str::to_owned) else {
                        continue;
                    };
                    let mut installation = Installation::new(
                        ProviderId::DesktopEntry,
                        source.scope,
                        &native_id,
                        &native_id,
                    );
                    let desktop_entry_id = desktop_file_id(&desktop_root, &child_path);
                    installation.path = Some(child_path);
                    installation.display_name = Some(display_name);
                    installation.desktop_entry_id = desktop_entry_id;
                    installations.insert(native_id, installation);
                }
                _ => {}
            }
        }
    }

    Ok(())
}

fn desktop_file_id(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts = relative
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    if parts.is_empty() {
        return None;
    }
    let desktop_id = parts.join("-");
    (!desktop_id.is_empty() && desktop_id.len() <= 4096).then_some(desktop_id)
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn read_display_name(mut file: File, max_entry_bytes: u64) -> Result<Option<String>> {
    let capacity = file.metadata()?.len().min(max_entry_bytes) as usize;
    let mut bytes = Vec::with_capacity(capacity);
    let bytes_read = file
        .by_ref()
        .take(max_entry_bytes + 1)
        .read_to_end(&mut bytes)?;
    if bytes_read as u64 > max_entry_bytes {
        return Ok(None);
    }
    let Ok(input) = std::str::from_utf8(&bytes) else {
        return Ok(None);
    };
    Ok(parse_desktop_entry(input))
}

fn parse_desktop_entry(input: &str) -> Option<String> {
    let mut in_desktop_entry = false;
    let mut saw_desktop_entry = false;
    let mut desktop_type = None;
    let mut name = None;
    let mut exec = None;
    let mut hidden = None;
    let mut no_display = None;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_desktop_entry {
                break;
            }
            if line == "[Desktop Entry]" {
                in_desktop_entry = true;
                saw_desktop_entry = true;
            }
            continue;
        }
        if !in_desktop_entry {
            continue;
        }

        let (key, value) = line.split_once('=')?;
        let key = key.trim();
        let value = value.trim().to_owned();
        let field = match key {
            "Type" => &mut desktop_type,
            "Name" => &mut name,
            "Exec" => &mut exec,
            "Hidden" => &mut hidden,
            "NoDisplay" => &mut no_display,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return None;
        }
    }

    if !saw_desktop_entry || desktop_type.as_deref() != Some("Application") {
        return None;
    }
    if hidden.as_deref().and_then(parse_boolean) == Some(true)
        || no_display.as_deref().and_then(parse_boolean) == Some(true)
    {
        return None;
    }
    if hidden
        .as_deref()
        .is_some_and(|value| parse_boolean(value).is_none())
        || no_display
            .as_deref()
            .is_some_and(|value| parse_boolean(value).is_none())
    {
        return None;
    }
    if exec.as_deref().is_none_or(str::is_empty) {
        return None;
    }

    let name = decode_value(name.as_deref()?)?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn parse_boolean(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn decode_value(value: &str) -> Option<String> {
    let mut decoded = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        decoded.push(match characters.next()? {
            's' => ' ',
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '\\' => '\\',
            _ => return None,
        });
    }
    Some(decoded)
}
