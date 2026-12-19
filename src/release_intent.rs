use crate::config::{FactoryConfig, ReleaseIntentImplementation};
use crate::render::read_regular;
use std::path::Path;

const CHANGIE_CONFIG: &str = ".changie.yaml";

pub fn preflight(config: &FactoryConfig, root: &Path) -> Result<(), String> {
    let Some(module) = config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
    else {
        return Ok(());
    };

    match module.implementation {
        ReleaseIntentImplementation::Changie => preflight_changie(module, root, None),
        ReleaseIntentImplementation::Trellis => preflight_trellis(module, root),
    }
}

pub fn preflight_with_mise(
    config: &FactoryConfig,
    root: &Path,
    mise_contents: &[u8],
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
        ReleaseIntentImplementation::Changie => {
            preflight_changie(module, root, Some(mise_contents))
        }
        ReleaseIntentImplementation::Trellis => preflight_trellis(module, root),
    }
}

pub fn preflight_authored_inputs(config: &FactoryConfig, root: &Path) -> Result<(), String> {
    let Some(module) = config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
    else {
        return Ok(());
    };
    match module.implementation {
        ReleaseIntentImplementation::Changie => preflight_changie_inputs(module, root),
        ReleaseIntentImplementation::Trellis => preflight_trellis(module, root),
    }
}

fn preflight_changie(
    module: &crate::config::ReleaseIntentModuleConfig,
    root: &Path,
    mise_contents: Option<&[u8]>,
) -> Result<(), String> {
    preflight_changie_inputs(module, root)?;
    let mise = match mise_contents {
        Some(contents) => parse_mise(contents, "planned root mise config")?,
        None => read_mise(root)?,
    };
    exact_tool_version(&mise, "changie")?;
    Ok(())
}

fn preflight_changie_inputs(
    module: &crate::config::ReleaseIntentModuleConfig,
    root: &Path,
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
        let rust_toolchain = read_toml(root, "rust-toolchain.toml")?;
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
    Ok(())
}

fn preflight_trellis(
    module: &crate::config::ReleaseIntentModuleConfig,
    root: &Path,
) -> Result<(), String> {
    let trellis = module
        .trellis
        .as_ref()
        .ok_or_else(|| "Trellis release intent requires a trellis table".to_owned())?;
    let gleam = read_toml(root, "gleam.toml")?;
    if !gleam
        .get("tools")
        .and_then(toml::Value::as_table)
        .and_then(|tools| tools.get("trellis"))
        .is_some_and(toml::Value::is_table)
    {
        return Err("gleam.toml must contain a [tools.trellis] table".to_owned());
    }
    let mise = read_mise(root)?;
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

fn read_mise(root: &Path) -> Result<toml::Value, String> {
    let (path, bytes) = crate::mise_pin::read_root(root)?;
    parse_mise(&bytes, &path)
}

fn parse_mise(contents: &[u8], path: &str) -> Result<toml::Value, String> {
    let text = std::str::from_utf8(contents)
        .map_err(|_| format!("{path} must contain valid UTF-8 TOML"))?;
    toml::from_str(text).map_err(|_| format!("{path} must contain valid UTF-8 TOML"))
}

fn read_toml(root: &Path, path: &str) -> Result<toml::Value, String> {
    let bytes = read_regular(&root.join(path))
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
             [acme.modules.release_intent.changie]\n\
             version_files = [\"Cargo.toml:package.version\"]\n\
             update_cargo_lock = true\n"
        ))
        .unwrap();

        assert!(preflight(&config, &project.0).is_ok());
    }
}
