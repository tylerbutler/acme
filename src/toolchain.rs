use crate::render::{SyncError, checked_root};
use std::collections::BTreeMap;
use std::path::Path;

const TRELLIS: &str = "github:tylerbutler/trellis";
pub const ACME: &str = "github:tylerbutler/acme";
pub const GH_AW: &str = "github:github/gh-aw";
pub const ACTIONLINT: &str = "aqua:rhysd/actionlint";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MiseManagement {
    Managed,
    Unmanaged,
}

#[derive(Debug, Default)]
pub struct MisePlan {
    pub path: Option<String>,
    pub pins: BTreeMap<String, semver::Version>,
}

pub fn plan_mise(
    root: &Path,
    mode: MiseManagement,
    requirements: &BTreeMap<String, semver::Version>,
) -> Result<MisePlan, SyncError> {
    plan_mise_with_settings(root, mode, requirements, &BTreeMap::new())
}

fn supported_mise_tool(name: &str, mode: MiseManagement) -> bool {
    matches!(name, "changie" | "trellis" | "cargo-dist" | ACME)
        || (mode == MiseManagement::Managed
            && matches!(name, "actionlint" | "gh-aw" | "cargo-zigbuild" | "zig"))
}

/// Return the mise tool name for a pin. Keep the name that the project already uses.
fn pin_key<'a>(
    path: &str,
    tools: Option<&toml::Table>,
    name: &'a str,
) -> Result<&'a str, SyncError> {
    let (label, qualified, default) = match name {
        "trellis" => ("Trellis", TRELLIS, TRELLIS),
        "actionlint" => ("actionlint", ACTIONLINT, name),
        "gh-aw" => return Ok(GH_AW),
        _ => return Ok(name),
    };
    let pinned = |key| tools.is_some_and(|tools| tools.contains_key(key));
    match (pinned(name), pinned(qualified)) {
        (true, true) => Err(SyncError(format!(
            "{path} must not define both {label} tool identifiers"
        ))),
        (true, false) => Ok(name),
        (false, true) => Ok(qualified),
        (false, false) => Ok(default),
    }
}

pub fn plan_mise_with_settings(
    root: &Path,
    mode: MiseManagement,
    requirements: &BTreeMap<String, semver::Version>,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<MisePlan, SyncError> {
    let preparation = requirements.contains_key(ACME);
    let supported: BTreeMap<_, _> = requirements
        .iter()
        .filter(|(name, _)| supported_mise_tool(name, mode))
        .collect();
    if supported.is_empty() {
        return Ok(MisePlan::default());
    }
    let requirements: BTreeMap<_, _> = supported
        .into_iter()
        .filter(|(name, _)| {
            mode == MiseManagement::Managed
                || name.as_str() == "trellis"
                || preparation && matches!(name.as_str(), "cargo-dist" | ACME)
        })
        .collect();
    let root = checked_root(root, "toolchain")?;
    let native = crate::release_intent::read_optional_mise(&root, settings).map_err(SyncError)?;
    let (path, document) = match native {
        Some((path, document)) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if crate::render::read_regular(&root.join(path))?.is_some()
                    && root
                        .join(path)
                        .metadata()
                        .map_err(|error| SyncError(format!("{path}: {error}")))?
                        .nlink()
                        > 1
                {
                    return Err(SyncError(format!(
                        "alternate names for setting file {path}"
                    )));
                }
            }
            (path, document)
        }
        None if mode == MiseManagement::Managed => {
            ("mise.toml", toml::Value::Table(toml::Table::new()))
        }
        None if requirements.is_empty() => return Ok(MisePlan::default()),
        None => {
            return Err(SyncError(
                "selected modules require one regular root mise.toml or .mise.toml".into(),
            ));
        }
    };
    if requirements.is_empty() {
        return Ok(MisePlan::default());
    }
    let tools = document
        .get("tools")
        .map(|value| {
            value
                .as_table()
                .ok_or_else(|| SyncError(format!("{path} tools must be a table")))
        })
        .transpose()?;
    let mut pins = BTreeMap::new();
    for (name, required) in requirements {
        let key = pin_key(path, tools, name)?;
        let value = tools.and_then(|tools| tools.get(key));
        if value.is_some_and(|value| !value.is_str() && !value.is_table()) {
            return Err(SyncError(format!(
                "{path} tools.{key} must be one string or table pin"
            )));
        }
        let version = value
            .and_then(|value| value.as_str().or_else(|| value.get("version")?.as_str()))
            .and_then(|value| {
                semver::Version::parse(value.strip_prefix('v').unwrap_or(value)).ok()
            });
        if mode == MiseManagement::Unmanaged {
            if version.as_ref() != Some(required) {
                return Err(SyncError(format!(
                    "{path} tools.{key} must match the selected module requirement {required}"
                )));
            }
        } else {
            // `acme compile` accepts later stable actionlint versions.
            let newer = version.filter(|version| {
                name == "actionlint"
                    && version.pre.is_empty()
                    && version.build.is_empty()
                    && version > required
            });
            pins.insert(key.to_owned(), newer.unwrap_or_else(|| required.clone()));
        }
    }
    Ok(MisePlan {
        path: (mode == MiseManagement::Managed).then(|| path.to_owned()),
        pins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "acme-mise-planning-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn requirements(tool: &str, version: &str) -> BTreeMap<String, semver::Version> {
        BTreeMap::from([(tool.into(), semver::Version::parse(version).unwrap())])
    }

    #[test]
    fn mise_creates_only_selected_supported_pins() {
        let root = Root::new();
        let versions = requirements("changie", "1.27.0");
        let plan = plan_mise(&root.0, MiseManagement::Managed, &versions).unwrap();
        assert_eq!(plan.path.as_deref(), Some("mise.toml"));
        assert_eq!(plan.pins, versions);
        assert!(!root.0.join("mise.toml").exists());
        let versions = requirements("actionlint", "1.7.12");
        let plan = plan_mise(&root.0, MiseManagement::Managed, &versions).unwrap();
        assert_eq!(plan.path.as_deref(), Some("mise.toml"));
        assert_eq!(plan.pins, versions);
        let plan = plan_mise(&root.0, MiseManagement::Unmanaged, &versions).unwrap();
        assert!(plan.path.is_none());
        assert!(plan.pins.is_empty());
        let plan = plan_mise(
            &root.0,
            MiseManagement::Managed,
            &requirements("unsupported-tool", "1.0.0"),
        )
        .unwrap();
        assert!(plan.path.is_none());
        assert!(plan.pins.is_empty());
    }

    #[test]
    fn mise_preserves_qualified_trellis_and_native_bytes() {
        let root = Root::new();
        let original = "# Native tools\n[tools]\n\"github:tylerbutler/trellis\" = \
                        { version = \"v1.9.0\", asset_pattern = \"native\" }\njust = \"1.0.0\"\n";
        fs::write(root.0.join(".mise.toml"), original).unwrap();
        let plan = plan_mise(
            &root.0,
            MiseManagement::Managed,
            &requirements("trellis", "1.9.0"),
        )
        .unwrap();
        assert_eq!(plan.path.as_deref(), Some(".mise.toml"));
        assert_eq!(
            plan.pins.keys().collect::<Vec<_>>(),
            ["github:tylerbutler/trellis"]
        );
        assert_eq!(
            fs::read_to_string(root.0.join(".mise.toml")).unwrap(),
            original
        );
    }

    #[test]
    fn unmanaged_toolchain_checks_only_consumed_pins() {
        let root = Root::new();
        let versions = requirements("changie", "1.27.0");
        assert!(plan_mise(&root.0, MiseManagement::Unmanaged, &versions).is_ok());
        let file = root.0.join("mise.toml");
        fs::write(&file, "[tools]\nchangie = \"1.26.0\"\n").unwrap();
        assert!(plan_mise(&root.0, MiseManagement::Unmanaged, &versions).is_ok());
        let mut with_compiler = versions.clone();
        with_compiler.extend(requirements("gh-aw", "1.4.8"));
        assert!(plan_mise(&root.0, MiseManagement::Unmanaged, &with_compiler).is_ok());
        let source = "[tools]\nchangie = { version = \"v1.27.0\", extra = true }\n";
        fs::write(&file, source).unwrap();
        let plan = plan_mise(&root.0, MiseManagement::Unmanaged, &versions).unwrap();
        assert!(plan.pins.is_empty());
        assert_eq!(fs::read_to_string(file).unwrap(), source);
    }

    #[test]
    fn mise_manages_the_macos_builder_pins_only_when_selected() {
        let root = Root::new();
        let mut versions = requirements("cargo-zigbuild", "0.25.1");
        versions.extend(requirements("zig", "0.17.1"));
        let plan = plan_mise(&root.0, MiseManagement::Managed, &versions).unwrap();
        assert_eq!(plan.pins, versions);
        // The generated workflow names both versions, so project pins do not matter.
        fs::write(
            root.0.join("mise.toml"),
            "[tools]\ncargo-zigbuild = \"0.20.0\"\nzig = \"0.13.0\"\n",
        )
        .unwrap();
        let plan = plan_mise(&root.0, MiseManagement::Unmanaged, &versions).unwrap();
        assert!(plan.pins.is_empty());
    }

    #[test]
    fn mise_manages_compiler_and_macos_builder_pins_together() {
        let root = Root::new();
        let mut versions = requirements("gh-aw", "1.4.8");
        versions.extend(requirements("cargo-zigbuild", "0.25.1"));
        versions.extend(requirements("zig", "0.17.1"));
        let plan = plan_mise(&root.0, MiseManagement::Managed, &versions).unwrap();
        assert_eq!(plan.pins[GH_AW], versions["gh-aw"]);
        assert_eq!(plan.pins["cargo-zigbuild"], versions["cargo-zigbuild"]);
        assert_eq!(plan.pins["zig"], versions["zig"]);
        let plan = plan_mise(&root.0, MiseManagement::Unmanaged, &versions).unwrap();
        assert!(plan.pins.is_empty());
    }

    #[test]
    fn mise_rejects_competing_root_files_and_duplicate_aliases() {
        let root = Root::new();
        let versions = requirements("trellis", "1.9.0");
        fs::write(root.0.join("mise.toml"), "[tools]\n").unwrap();
        fs::write(root.0.join(".mise.toml"), "[tools]\n").unwrap();
        assert!(plan_mise(&root.0, MiseManagement::Managed, &versions).is_err());
        fs::remove_file(root.0.join(".mise.toml")).unwrap();
        let original = "[tools]\ntrellis = \"1.9.0\"\n\
                        \"github:tylerbutler/trellis\" = \"1.9.0\"\n";
        fs::write(root.0.join("mise.toml"), original).unwrap();
        assert!(plan_mise(&root.0, MiseManagement::Managed, &versions).is_err());
        assert_eq!(
            fs::read_to_string(root.0.join("mise.toml")).unwrap(),
            original
        );
    }

    #[cfg(unix)]
    #[test]
    fn mise_rejects_symlinks_and_hardlink_aliases() {
        let root = Root::new();
        let versions = requirements("changie", "1.27.0");
        let original = "[tools]\nchangie = \"1.27.0\"\n";
        fs::write(root.0.join("native.toml"), original).unwrap();
        std::os::unix::fs::symlink("native.toml", root.0.join("mise.toml")).unwrap();
        assert!(plan_mise(&root.0, MiseManagement::Managed, &versions).is_err());
        fs::remove_file(root.0.join("mise.toml")).unwrap();
        fs::hard_link(root.0.join("native.toml"), root.0.join("mise.toml")).unwrap();
        assert!(plan_mise(&root.0, MiseManagement::Managed, &versions).is_err());
        assert_eq!(
            fs::read_to_string(root.0.join("native.toml")).unwrap(),
            original
        );
    }

    #[test]
    fn mise_rejects_invalid_documents_and_multiple_versions() {
        let root = Root::new();
        let versions = requirements("changie", "1.27.0");
        for original in ["[", "[tools]\nchangie = [\"1.27.0\", \"1.26.0\"]\n"] {
            fs::write(root.0.join("mise.toml"), original).unwrap();
            assert!(plan_mise(&root.0, MiseManagement::Managed, &versions).is_err());
            assert_eq!(
                fs::read_to_string(root.0.join("mise.toml")).unwrap(),
                original
            );
        }
    }
}
