use anyhow::{bail, ensure, Context, Result};
use flate2::read::MultiGzDecoder;
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use unify_core::IdentityIndex;

const MAX_METADATA: u64 = 64 * 1024 * 1024;
const DIRECTORIES: &[&str] = &[
    "/usr/share/metainfo",
    "/usr/share/appdata",
    "/usr/share/swcatalog/xml",
    "/usr/share/swcatalog/yaml",
    "/var/lib/swcatalog/xml",
    "/var/lib/swcatalog/yaml",
    "/var/cache/swcatalog/xml",
    "/var/cache/swcatalog/yaml",
    "/usr/share/app-info/xmls",
    "/usr/share/app-info/yaml",
    "/var/lib/app-info/xmls",
    "/var/lib/app-info/yaml",
    "/var/cache/app-info/xmls",
    "/var/cache/app-info/yaml",
];

pub fn load_defaults(index: &mut IdentityIndex) -> Vec<String> {
    let mut warnings = Vec::new();
    for root in DIRECTORIES {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                warnings.push(format!("{root}: {error}"));
                continue;
            }
        };
        let mut files = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) if catalog_format(&entry.path()).is_some() => files.push(entry.path()),
                Ok(_) => {}
                Err(error) => warnings.push(format!("{root}: {error}")),
            }
        }
        files.sort();
        for path in files {
            if let Err(error) = load_catalog(index, &path) {
                warnings.push(format!("{}: {error:#}", path.display()));
            }
        }
    }
    warnings
}

pub fn load_catalog(index: &mut IdentityIndex, path: &Path) -> Result<()> {
    let (format, gzip) = catalog_format(path).context("extensão AppStream desconhecida")?;
    let data = read_text(path, gzip)?;
    match format {
        Format::Xml => load_xml(index, &data),
        Format::Yaml => load_yaml(index, &data),
    }
}

pub fn load_manifest(index: &mut IdentityIndex, path: &Path) -> Result<()> {
    index.load_manifest(&read_text(path, false)?)
}

fn read_text(path: &Path, gzip: bool) -> Result<String> {
    // Nonblocking open and a post-open file-type check avoid waiting on FIFOs.
    use rustix::fs::{open, Mode, OFlags};
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    ensure!(
        file.metadata()?.is_file(),
        "metadados devem ser um arquivo regular"
    );
    let mut reader: Box<dyn Read> = if gzip {
        Box::new(MultiGzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let mut text = String::new();
    reader
        .by_ref()
        .take(MAX_METADATA + 1)
        .read_to_string(&mut text)?;
    ensure!(
        text.len() as u64 <= MAX_METADATA,
        "metadados excedem 64 MiB"
    );
    Ok(text)
}

#[derive(Clone, Copy)]
enum Format {
    Xml,
    Yaml,
}

fn catalog_format(path: &Path) -> Option<(Format, bool)> {
    let name = path.file_name()?.to_str()?;
    let (base, gzip) = name
        .strip_suffix(".gz")
        .map_or((name, false), |base| (base, true));
    if base.ends_with(".xml") {
        Some((Format::Xml, gzip))
    } else if base.ends_with(".yml") || base.ends_with(".yaml") {
        Some((Format::Yaml, gzip))
    } else {
        None
    }
}

fn load_xml(index: &mut IdentityIndex, text: &str) -> Result<()> {
    // roxmltree desabilita DTD por padrão.
    let document = roxmltree::Document::parse(text)?;
    let root = document.root_element();
    let components: Vec<_> = match root.tag_name().name() {
        "component" => vec![root],
        "components" => root
            .children()
            .filter(|node| node.has_tag_name("component"))
            .collect(),
        _ => bail!("raiz AppStream XML inválida"),
    };
    for component in components {
        let fields = |tag| {
            component
                .children()
                .filter(move |node| node.has_tag_name(tag))
        };
        let Some(id) = fields("id").find_map(|node| node.text()) else {
            continue;
        };
        let name = fields("name")
            .filter(|node| {
                node.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                    .is_none()
            })
            .find_map(|node| node.text())
            .map(str::trim);
        index.add_component(id.trim(), name);
        for package in fields("pkgname").filter_map(|node| node.text()) {
            index.add_package(package.trim(), id.trim(), name);
        }
        for launchable in fields("launchable") {
            if launchable.attribute("type") == Some("desktop-id") {
                if let Some(desktop_id) = launchable.text() {
                    index.add_desktop_launchable(desktop_id.trim(), id.trim(), name);
                }
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Dep11 {
    #[serde(rename = "ID")]
    id: Option<String>,
    #[serde(rename = "Package")]
    package: Option<String>,
    #[serde(default, rename = "Name")]
    names: std::collections::BTreeMap<String, String>,
    #[serde(default, rename = "Launchable")]
    launchables: std::collections::BTreeMap<String, Vec<String>>,
}

fn load_yaml(index: &mut IdentityIndex, text: &str) -> Result<()> {
    let entries: Vec<_> = yaml_serde::Deserializer::from_str(text)
        .map(Dep11::deserialize)
        .collect::<Result<_, _>>()?;
    for entry in entries {
        if let Some(id) = entry.id {
            let name = entry.names.get("C").map(String::as_str);
            index.add_component(&id, name);
            if let Some(package) = entry.package {
                index.add_package(&package, &id, name);
            }
            if let Some(desktop_ids) = entry.launchables.get("desktop-id") {
                for desktop_id in desktop_ids {
                    index.add_desktop_launchable(desktop_id, &id, name);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{load_catalog, load_xml, load_yaml};
    use flate2::{write::GzEncoder, Compression};
    use std::{fs, io::Write};
    use unify_core::{IdentityIndex, Installation, ProviderId, Scope};

    #[test]
    fn loads_gzipped_dep11_package_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.yml.gz");
        let mut gzip = GzEncoder::new(fs::File::create(&path).unwrap(), Compression::default());
        writeln!(
            gzip,
            "File: DEP-11\n---\nID: org.example.Editor\nPackage: editor\nName:\n  C: Editor"
        )
        .unwrap();
        gzip.finish().unwrap();
        let mut index = IdentityIndex::default();
        load_catalog(&mut index, &path).unwrap();
        let app = index.resolve(&Installation::new(
            ProviderId::Apt,
            Scope::System,
            "editor",
            "editor:amd64",
        ));
        assert_eq!(app.id, "appstream:org.example.Editor");
        assert_eq!(app.name, "Editor");
    }

    #[test]
    fn rejects_xml_dtd() {
        let mut index = IdentityIndex::default();
        assert!(load_xml(
            &mut index,
            "<!DOCTYPE component [<!ENTITY test 'Editor'>]><component><id>&test;</id></component>"
        )
        .is_err());
    }

    #[test]
    fn resolves_desktop_entries_only_from_exact_appstream_launchable_metadata() {
        let mut index = IdentityIndex::default();
        load_xml(
            &mut index,
            "<components><component type='desktop-application'><id>org.example.XmlEditor</id><name>XML Editor</name><launchable type='desktop-id'>nested-Editor.desktop</launchable></component></components>",
        )
        .unwrap();
        load_yaml(
            &mut index,
            "File: DEP-11\n---\nID: org.example.YamlEditor\nName:\n  C: YAML Editor\nLaunchable:\n  desktop-id:\n    - org.example.YamlEditor.desktop\n",
        )
        .unwrap();

        let mut xml_install = Installation::new(
            ProviderId::DesktopEntry,
            Scope::System,
            "/usr/share/applications/nested/Editor.desktop",
            "/usr/share/applications/nested/Editor.desktop",
        );
        xml_install.desktop_entry_id = Some("nested-Editor.desktop".into());
        let xml_app = index.resolve(&xml_install);
        assert_eq!(xml_app.id, "appstream:org.example.XmlEditor");
        assert_eq!(xml_app.name, "XML Editor");
        assert_eq!(
            xml_app.evidence,
            unify_core::IdentityEvidence::AppStreamLaunchable
        );
        assert_eq!(
            xml_app.identity_trust,
            unify_core::IdentityTrust::CatalogMatched
        );

        let mut yaml_install = Installation::new(
            ProviderId::DesktopEntry,
            Scope::User,
            "/home/test/.local/share/applications/org.example.YamlEditor.desktop",
            "/home/test/.local/share/applications/org.example.YamlEditor.desktop",
        );
        yaml_install.desktop_entry_id = Some("org.example.YamlEditor.desktop".into());
        let yaml_app = index.resolve(&yaml_install);
        assert_eq!(yaml_app.id, "appstream:org.example.YamlEditor");
        assert_eq!(yaml_app.name, "YAML Editor");
    }
}
