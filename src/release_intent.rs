use crate::config::{FactoryConfig, ReleaseIntentImplementation};
use crate::presets::read_with_settings;
use crate::render::read_regular;
use std::collections::BTreeMap;
use std::path::Path;

const CHANGIE_CONFIG: &str = ".changie.yaml";
pub const MISE_CONFIGS: [&str; 2] = [".mise.toml", "mise.toml"];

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

    match module.implementation {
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
        .changie
        .as_ref()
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
        .trellis
        .as_ref()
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
    value
        .and_then(|value| match value {
            toml::Value::String(version) => Some(version.as_str()),
            toml::Value::Table(fields) => fields.get("version").and_then(toml::Value::as_str),
            _ => None,
        })
        .filter(|version| is_exact_tool_version(version))
        .ok_or_else(|| format!("mise [tools].{name} must have an exact pinned version"))?;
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
    if version.is_empty() || version.trim() != version {
        return false;
    }
    let (version, build) = version
        .split_once('+')
        .map_or((version, None), |(version, build)| (version, Some(build)));
    let (core, prerelease) = version
        .split_once('-')
        .map_or((version, None), |(core, prerelease)| {
            (core, Some(prerelease))
        });
    let components: Vec<_> = core.split('.').collect();
    if components.len() != 3
        || components.iter().any(|component| {
            component.is_empty()
                || !component.bytes().all(|byte| byte.is_ascii_digit())
                || (component.len() > 1 && component.starts_with('0'))
        })
    {
        return false;
    }
    [prerelease, build].into_iter().flatten().all(|suffix| {
        !suffix.is_empty()
            && suffix.split('.').all(|identifier| {
                !identifier.is_empty()
                    && identifier
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
    })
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
             [acme.modules.release_intent.settings]\nchangie = \"1.27.0\"\n\
             [acme.modules.release_intent.changie]\n\
             version_files = [\"Cargo.toml:package.version\"]\n\
             update_cargo_lock = true\n"
        ))
        .unwrap();

        assert!(preflight(&config, &project.0).is_ok());
    }
}
