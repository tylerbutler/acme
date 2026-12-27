use crate::config::{FactoryConfig, ReleaseIntentImplementation};
use crate::presets::read_with_settings;
use crate::render::read_regular;
use std::collections::BTreeMap;
use std::path::Path;

const CHANGIE_CONFIG: &str = ".changie.yaml";
pub const MISE_CONFIGS: [&str; 2] = [".mise.toml", "mise.toml"];

#[derive(Debug, serde::Deserialize)]
pub(crate) struct NativeChangieConfig {
    #[serde(default)]
    replacements: Vec<NativeChangieReplacement>,
    #[serde(default)]
    projects: Vec<serde_yaml_ng::Value>,
}

#[derive(Debug, serde::Deserialize)]
struct NativeChangieReplacement {
    path: String,
    find: String,
    replace: String,
}

impl NativeChangieConfig {
    pub(crate) fn replaces_cargo(&self) -> bool {
        self.replacements
            .iter()
            .any(|replacement| replacement.path == "Cargo.toml")
    }
}

pub(crate) fn load_native_changie(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<NativeChangieConfig, String> {
    let bytes = read_with_settings(root, CHANGIE_CONFIG, settings)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("missing required regular file {CHANGIE_CONFIG}"))?;
    let native: NativeChangieConfig = serde_yaml_ng::from_slice(&bytes)
        .map_err(|_| format!("{CHANGIE_CONFIG} must contain a native Changie YAML mapping"))?;
    if !native.projects.is_empty() {
        return Err(
            "Acme release preparation does not support project-scoped Changie replacements".into(),
        );
    }
    for replacement in &native.replacements {
        let path = &replacement.path;
        if path.is_empty()
            || path.contains(['\\', ':', '*', '?', '[', ']'])
            || path.chars().any(char::is_control)
            || path.split('/').any(|part| {
                part.is_empty() || matches!(part, "." | "..") || part.eq_ignore_ascii_case(".git")
            })
            || path.starts_with(".github/")
            || matches!(
                path.as_str(),
                ".changie.yaml"
                    | "factory/factory.toml"
                    | "factory/managed-files.json"
                    | "factory/external-files.json"
            )
        {
            return Err(
                "Acme release preparation requires safe literal relative replacement paths, outside protected factory files".into(),
            );
        }
        if replacement.find.is_empty() || replacement.replace.is_empty() {
            return Err(
                "native Changie replacements require nonempty find and replace strings".into(),
            );
        }
        let bytes = read_regular(&root.join(path))
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("missing native replacement file {path}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = std::fs::metadata(root.join(path)).map_err(|error| error.to_string())?;
            if metadata.nlink() != 1 {
                return Err(format!(
                    "native replacement file {path} has hardlink aliases"
                ));
            }
        }
        if std::str::from_utf8(&bytes).is_err() {
            return Err(format!("native replacement file {path} must contain UTF-8"));
        }
    }
    Ok(native)
}

pub fn preflight(config: &FactoryConfig, root: &Path) -> Result<(), String> {
    preflight_with_settings(config, root, &BTreeMap::new())
}

pub fn preflight_with_settings(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let Some(module) = config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
    else {
        return Ok(());
    };

    match module.implementation() {
        ReleaseIntentImplementation::Changie => preflight_changie(module, root, settings),
        ReleaseIntentImplementation::Trellis => preflight_trellis(module, root, settings),
    }
}

fn preflight_changie(
    module: &crate::config::ReleaseIntentModuleConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let changie = module
        .changie()
        .ok_or_else(|| "Changie release intent requires a changie table".to_owned())?;
    require_text_file(root, CHANGIE_CONFIG, true)?;
    for version_file in &changie.version_files {
        let path = version_file
            .split_once(':')
            .map(|(path, _)| path)
            .ok_or_else(|| format!("invalid Changie version file {version_file:?}"))?;
        require_text_file(root, path, false)?;
    }
    if changie.update_cargo_lock {
        require_text_file(root, "Cargo.toml", false)?;
        let rust_toolchain = read_toml(root, "rust-toolchain.toml", settings)?;
        let channel = rust_toolchain
            .get("toolchain")
            .and_then(toml::Value::as_table)
            .and_then(|toolchain| toolchain.get("channel"))
            .and_then(toml::Value::as_str)
            .ok_or_else(|| {
                "rust-toolchain.toml must contain a pinned [toolchain].channel".to_owned()
            })?;
        if !is_pinned_rust_channel(channel) {
            return Err(
                "rust-toolchain.toml [toolchain].channel must be an exact pinned version"
                    .to_owned(),
            );
        }
    }
    let (_, mise) = read_mise(root, settings)?;
    exact_tool_version(&mise, "changie")?;
    Ok(())
}

fn preflight_trellis(
    module: &crate::config::ReleaseIntentModuleConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let trellis = module
        .trellis()
        .ok_or_else(|| "Trellis release intent requires a trellis table".to_owned())?;
    let gleam = read_toml(root, "gleam.toml", settings)?;
    if !gleam
        .get("tools")
        .and_then(toml::Value::as_table)
        .and_then(|tools| tools.get("trellis"))
        .is_some_and(toml::Value::is_table)
    {
        return Err("gleam.toml must contain a [tools.trellis] table".to_owned());
    }
    let (_, mise) = read_mise(root, settings)?;
    let tools = mise
        .get("tools")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "mise config must contain a [tools] table".to_owned())?;
    let short = tools.get("trellis");
    let qualified = tools.get("github:tylerbutler/trellis");
    if short.is_some() && qualified.is_some() {
        return Err("mise config must not define both trellis tool identifiers".to_owned());
    }
    let key = if qualified.is_some() {
        "github:tylerbutler/trellis"
    } else {
        "trellis"
    };
    exact_tool_version_from(tools.get(key), key)?;
    let _ = trellis;
    Ok(())
}

pub fn read_mise(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(&'static str, toml::Value), String> {
    read_optional_mise(root, settings)?
        .ok_or_else(|| "expected exactly one root mise.toml or .mise.toml".to_owned())
}

pub fn read_optional_mise(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<(&'static str, toml::Value)>, String> {
    let mut existing = Vec::new();
    for path in MISE_CONFIGS {
        if let Some(bytes) =
            read_with_settings(root, path, settings).map_err(|error| error.to_string())?
        {
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| format!("{path} must contain valid UTF-8 TOML"))?;
            let value: toml::Value = toml::from_str(text)
                .map_err(|_| format!("{path} must contain valid UTF-8 TOML"))?;
            existing.push((path, value));
        }
    }
    if existing.len() > 1 {
        return Err("both root mise.toml and .mise.toml are present".to_owned());
    }
    Ok(existing.pop())
}

fn read_toml(
    root: &Path,
    path: &str,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<toml::Value, String> {
    let bytes = read_with_settings(root, path, settings)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("missing required regular file {path}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path} must be valid UTF-8"))?;
    toml::from_str(text).map_err(|_| format!("{path} must be valid UTF-8 TOML"))
}

fn require_text_file(root: &Path, path: &str, nonempty: bool) -> Result<(), String> {
    let bytes = read_regular(&root.join(path))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| {
            let mut message = format!("missing required regular file {path}");
            if path == CHANGIE_CONFIG {
                message.push_str(
                    ". Back up any existing CHANGELOG.md first: Changie may overwrite it even \
                     without --force. Then run `changie init` at the project root and retry.",
                );
            }
            message
        })?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path} must be valid UTF-8"))?;
    if nonempty && text.trim().is_empty() {
        return Err(format!("{path} must not be empty"));
    }
    Ok(())
}

fn exact_tool_version(document: &toml::Value, name: &str) -> Result<(), String> {
    let tools = document
        .get("tools")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "mise config must contain a [tools] table".to_owned())?;
    exact_tool_version_from(tools.get(name), name)
}

fn exact_tool_version_from(value: Option<&toml::Value>, name: &str) -> Result<(), String> {
    let version = value
        .and_then(|value| match value {
            toml::Value::String(version) => Some(version.as_str()),
            toml::Value::Table(fields) => fields.get("version").and_then(toml::Value::as_str),
            _ => None,
        })
        .filter(|version| is_exact_tool_version(version))
        .ok_or_else(|| format!("mise [tools].{name} must have an exact pinned version"))?;
    let tool = if name == "github:tylerbutler/trellis" {
        "trellis"
    } else {
        name
    };
    let expected = crate::manifest::builtin_version("release_intent", tool);
    if version.strip_prefix('v').unwrap_or(version) != expected {
        return Err(format!(
            "mise [tools].{name} must match the {tool} release-intent integration version {expected}"
        ));
    }
    Ok(())
}

fn is_pinned_rust_channel(channel: &str) -> bool {
    let components: Vec<_> = channel.split('.').collect();
    (2..=3).contains(&components.len())
        && components.iter().all(|component| {
            !component.is_empty()
                && component.bytes().all(|byte| byte.is_ascii_digit())
                && (component == &"0" || component.len() == 1 || !component.starts_with('0'))
        })
}

pub fn is_exact_tool_version(version: &str) -> bool {
    let version = version.strip_prefix('v').unwrap_or(version);
    semver::Version::parse(version).is_ok()
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "acme-native-changie-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::write(path.join("Cargo.toml"), "[package]\nversion = \"0.1.0\"\n").unwrap();
            Self(path)
        }

        fn replacement(&self, path: &str) {
            fs::write(
                self.0.join(".changie.yaml"),
                format!(
                    "changesDir: .changes\nunreleasedDir: unreleased\nchangelogPath: CHANGELOG.md\nversionExt: md\nreplacements:\n  - path: {path}\n\
                     \x20   find: '^version = \".*\"$'\n\
                     \x20   replace: 'version = \"{{{{.VersionNoPrefix}}}}\"'\n"
                ),
            )
            .unwrap();
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn native_changie_replacements_need_no_acme_version_files() {
        let root = Root::new();
        root.replacement("Cargo.toml");
        let before = fs::read(root.0.join(".changie.yaml")).unwrap();
        let native = load_native_changie(&root.0, &BTreeMap::new()).unwrap();
        assert!(native.replaces_cargo());
        assert_eq!(fs::read(root.0.join(".changie.yaml")).unwrap(), before);
    }

    #[test]
    fn native_changie_requires_safe_regular_replacement_inputs() {
        let root = Root::new();
        for path in [
            "../Cargo.toml",
            "/tmp/Cargo.toml",
            "missing.toml",
            "Cargo*.toml",
        ] {
            root.replacement(path);
            assert!(
                load_native_changie(&root.0, &BTreeMap::new()).is_err(),
                "{path}"
            );
        }
        fs::write(root.0.join(".changie.yaml"), "replacements: [").unwrap();
        assert!(load_native_changie(&root.0, &BTreeMap::new()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn native_changie_rejects_symlink_targets() {
        let root = Root::new();
        root.replacement("Cargo.toml");
        fs::rename(root.0.join("Cargo.toml"), root.0.join("native.toml")).unwrap();
        std::os::unix::fs::symlink("native.toml", root.0.join("Cargo.toml")).unwrap();
        assert!(load_native_changie(&root.0, &BTreeMap::new()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn native_changie_rejects_hardlink_targets() {
        let root = Root::new();
        root.replacement("Cargo.toml");
        fs::hard_link(root.0.join("Cargo.toml"), root.0.join("other.toml")).unwrap();
        assert!(load_native_changie(&root.0, &BTreeMap::new()).is_err());
    }

    #[test]
    #[ignore = "requires the exact manifest-pinned Changie executable"]
    fn native_merge_updates_cargo_without_acme_version_files() {
        use std::process::Command;
        let root = Root::new();
        let version = Command::new("changie").arg("--version").output().unwrap();
        assert!(version.status.success());
        assert_eq!(
            String::from_utf8(version.stdout).unwrap().trim(),
            format!(
                "changie version v{}",
                crate::manifest::builtin_version("release_intent", "changie")
            )
        );
        let init = Command::new("changie")
            .arg("init")
            .current_dir(&root.0)
            .output()
            .unwrap();
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        root.replacement("Cargo.toml");
        fs::write(
            root.0.join(".changes/v0.2.0.md"),
            "## v0.2.0\n\nNative release.\n",
        )
        .unwrap();
        load_native_changie(&root.0, &BTreeMap::new()).unwrap();
        let merge = Command::new("changie")
            .arg("merge")
            .current_dir(&root.0)
            .output()
            .unwrap();
        assert!(
            merge.status.success(),
            "{}",
            String::from_utf8_lossy(&merge.stderr)
        );
        assert_eq!(
            fs::read_to_string(root.0.join("Cargo.toml")).unwrap(),
            "[package]\nversion = \"0.2.0\"\n"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::preflight;
    use crate::FactoryConfig;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    const FACTORY: &str = include_str!("../tests/fixtures/factory-no-release.toml");
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Project(PathBuf);

    impl Project {
        fn new() -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "acme-release-rust-channel-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, path: &str, contents: &str) {
            fs::write(self.0.join(path), contents).unwrap();
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn changie_lock_refresh_accepts_two_component_rust_toolchain_pin() {
        let project = Project::new();
        project.write(".changie.yaml", "changesDir: .changes\n");
        project.write("Cargo.toml", "[package]\nversion = \"1.0.0\"\n");
        project.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.85\"\n");
        project.write("mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
        let config = FactoryConfig::from_toml(&format!(
            "{FACTORY}\n\
             [acme.modules.release_intent]\n\
             enabled = true\n\
             implementation = \"changie\"\n\
             [acme.modules.release_intent.changie]\n\
             version_files = [\"Cargo.toml:package.version\"]\n\
             update_cargo_lock = true\n"
        ))
        .unwrap();

        assert!(preflight(&config, &project.0).is_ok());
    }
}
