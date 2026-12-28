use crate::config::TrellisReleaseConfig;
use crate::render::SyncError;
use std::collections::BTreeMap;
use toml::Value;

pub const INPUTS: [&str; 4] = [".mise.toml", "gleam.toml", "manifest.toml", "mise.toml"];

#[derive(Debug, Eq, PartialEq)]
pub struct Inputs {
    pub version: String,
    pub files: BTreeMap<String, Option<Vec<u8>>>,
}

pub fn error(message: impl std::fmt::Display) -> SyncError {
    SyncError(format!(
        "release.trellis native inputs: {message}; review project-owned gleam.toml and the exact root mise pins; static validation does not qualify native tooling or runtime compatibility"
    ))
}

pub fn capture(
    config: &TrellisReleaseConfig,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Inputs, SyncError> {
    let files = INPUTS
        .into_iter()
        .map(|path| Ok((path.to_owned(), read(path)?)))
        .collect::<Result<BTreeMap<_, _>, SyncError>>()?;
    let mut documents = BTreeMap::new();
    for (path, bytes) in &files {
        if let Some(bytes) = bytes {
            if bytes.windows(2).any(|pair| pair == b"\r\n") {
                return Err(error(format!("{path} requires LF line endings")));
            }
            let text = std::str::from_utf8(bytes)
                .map_err(|_| error(format!("{path} must be UTF-8 TOML")))?;
            let document: Value =
                toml::from_str(text).map_err(|_| error(format!("{path} must be valid TOML")))?;
            documents.insert(path.as_str(), document);
        }
    }
    let gleam = documents
        .get("gleam.toml")
        .ok_or_else(|| error("missing required gleam.toml"))?;
    if gleam
        .get("tools")
        .and_then(|tools| tools.get("trellis"))
        .and_then(Value::as_table)
        .is_none()
    {
        return Err(error("gleam.toml requires native [tools.trellis]"));
    }
    let ((Some(mise), None) | (None, Some(mise))) =
        (documents.get("mise.toml"), documents.get(".mise.toml"))
    else {
        return Err(error("requires exactly one root mise.toml or .mise.toml"));
    };
    let tools = mise
        .get("tools")
        .and_then(Value::as_table)
        .ok_or_else(|| error("root mise file requires [tools]"))?;
    let version = pin(tools, "trellis", Some("github:tylerbutler/trellis"))?.to_owned();
    for tool in ["gleam", "erlang"] {
        if config.sbom_package.is_some() || tools.contains_key(tool) {
            pin(tools, tool, None)?;
        }
    }
    if config.sbom_package.is_some() {
        pin(
            tools,
            "licence_audit",
            Some("github:tylerbutler/licence_audit"),
        )?;
        if !documents.contains_key("manifest.toml") {
            return Err(error("sbom_package requires native root manifest.toml"));
        }
    }
    Ok(Inputs { version, files })
}

fn pin<'a>(
    tools: &'a toml::Table,
    short: &str,
    qualified: Option<&str>,
) -> Result<&'a str, SyncError> {
    let short_value = tools.get(short);
    let qualified_value = qualified.and_then(|key| tools.get(key));
    let ((Some(value), None) | (None, Some(value))) = (short_value, qualified_value) else {
        return Err(error(format!(
            "requires exactly one {short} tool identifier"
        )));
    };
    let version = match value {
        Value::String(version) => Some(version.as_str()),
        Value::Table(table) if table.len() == 1 => {
            table.get("version").and_then(Value::as_str)
        }
        _ => None,
    }
    .filter(|version| semver::Version::parse(version).is_ok())
    .ok_or_else(|| {
        error(format!(
            "{short} requires one exact SemVer string or a table containing only a literal version; ranges, paths and expressions are unsupported"
        ))
    })?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TrellisReleaseConfig;
    use std::collections::BTreeMap;

    pub(super) fn config() -> TrellisReleaseConfig {
        toml::from_str("").unwrap()
    }

    pub(super) fn files() -> BTreeMap<String, Option<Vec<u8>>> {
        BTreeMap::from([
            (".mise.toml".into(), None),
            (
                "gleam.toml".into(),
                Some(b"name = \"demo\"\nversion = \"1.2.3\"\n[tools.trellis.publish.lifecycle]\ndefault = \"git_only\"\n".to_vec()),
            ),
            ("manifest.toml".into(), None),
            (
                "mise.toml".into(),
                Some(b"[tools]\n\"github:tylerbutler/trellis\" = \"1.9.1\"\n".to_vec()),
            ),
        ])
    }

    #[test]
    fn git_only_capture_preserves_native_settings_and_optional_absence() {
        let files = files();
        let inputs = capture(&config(), |path| Ok(files[path].clone())).unwrap();
        assert_eq!(inputs.version, "1.9.1");
        assert_eq!(inputs.files, files);
    }

    #[test]
    fn exact_short_and_qualified_table_pins_are_supported() {
        for pin in [
            "trellis = \"1.9.0\"",
            "\"github:tylerbutler/trellis\" = { version = \"1.9.1\" }",
        ] {
            let mut files = files();
            files.insert(
                "mise.toml".into(),
                Some(format!("[tools]\n{pin}\n").into_bytes()),
            );
            capture(&config(), |path| Ok(files[path].clone())).unwrap();
        }
    }

    #[test]
    fn capture_rejects_missing_dual_and_ambiguous_mise_pins() {
        for pin in [
            "",
            "trellis = \"latest\"",
            "trellis = \"1.9\"",
            "trellis = \"^1.9.0\"",
            "trellis = \"${VERSION}\"",
            "trellis = { path = \"./trellis\" }",
            "trellis = [\"1.9.0\", \"1.9.1\"]",
            "trellis = \"1.9.1\"\n\"github:tylerbutler/trellis\" = \"1.9.1\"",
        ] {
            let mut files = files();
            files.insert(
                "mise.toml".into(),
                Some(format!("[tools]\n{pin}\n").into_bytes()),
            );
            assert!(
                capture(&config(), |path| Ok(files[path].clone())).is_err(),
                "{pin}"
            );
        }
        for alternate in [None, Some(b"[tools]\ntrellis = \"1.9.1\"\n".to_vec())] {
            let mut files = files();
            if alternate.is_none() {
                files.insert("mise.toml".into(), None);
            } else {
                files.insert(".mise.toml".into(), alternate);
            }
            assert!(capture(&config(), |path| Ok(files[path].clone())).is_err());
        }
    }

    #[test]
    fn native_capture_rejects_invalid_toml_utf8_crlf_and_missing_config() {
        for bytes in [
            None,
            Some(b"name = \"demo\"\n".to_vec()),
            Some(b"[tools.trellis\n".to_vec()),
            Some(vec![255]),
            Some(b"[tools.trellis]\r\n".to_vec()),
        ] {
            let mut files = files();
            files.insert("gleam.toml".into(), bytes);
            assert!(capture(&config(), |path| Ok(files[path].clone())).is_err());
        }
    }

    #[test]
    fn static_capture_defers_native_lifecycle_requirements_but_checks_supplied_pins() {
        let mut files = files();
        files.insert(
            "gleam.toml".into(),
            Some(b"[tools.trellis.publish.lifecycle]\ndefault = \"hex\"\n".to_vec()),
        );
        capture(&config(), |path| Ok(files[path].clone())).unwrap();
        for pin in ["gleam = \"latest\"", "erlang = \"^28.0.2\""] {
            files.insert(
                "mise.toml".into(),
                Some(format!("[tools]\ntrellis = \"1.9.0\"\n{pin}\n").into_bytes()),
            );
            assert!(capture(&config(), |path| Ok(files[path].clone())).is_err());
        }
    }

    #[test]
    fn sbom_selection_requires_all_static_tool_and_lockfile_inputs() {
        let mut files = files();
        let mut sbom = config();
        sbom.hex_api_key_secret = Some("HEX_KEY".into());
        sbom.sbom_package = Some("demo".into());
        assert!(capture(&sbom, |path| Ok(files[path].clone())).is_err());
        files.insert(
            "mise.toml".into(),
            Some(
                b"[tools]\ntrellis = \"1.9.0\"\ngleam = \"1.19.2\"\nerlang = \"28.0.2\"\n".to_vec(),
            ),
        );
        capture(&config(), |path| Ok(files[path].clone())).unwrap();
        assert!(capture(&sbom, |path| Ok(files[path].clone())).is_err());
        files.insert("manifest.toml".into(), Some(b"packages = []\n".to_vec()));
        files.insert("mise.toml".into(), Some(b"[tools]\ntrellis = \"1.9.0\"\ngleam = \"1.19.2\"\nerlang = \"28.0.2\"\nlicence_audit = \"1.0.0-rc.2\"\n".to_vec()));
        capture(&sbom, |path| Ok(files[path].clone())).unwrap();
        let pins = files["mise.toml"].clone().unwrap();
        for missing in ["gleam = \"1.19.2\"\n", "erlang = \"28.0.2\"\n"] {
            files.insert(
                "mise.toml".into(),
                Some(
                    String::from_utf8(pins.clone())
                        .unwrap()
                        .replace(missing, "")
                        .into_bytes(),
                ),
            );
            assert!(capture(&sbom, |path| Ok(files[path].clone())).is_err());
        }
        files.insert("mise.toml".into(), Some(b"[tools]\ntrellis = \"1.9.0\"\ngleam = \"1.19.2\"\nerlang = \"28.0.2\"\nlicence_audit = \"1.0.0-rc.2\"\n\"github:tylerbutler/licence_audit\" = \"1.0.0-rc.2\"\n".to_vec()));
        assert!(capture(&sbom, |path| Ok(files[path].clone())).is_err());
    }
}
