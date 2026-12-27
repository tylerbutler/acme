use crate::FactoryConfig;
use crate::config::{ReleaseImplementation, ReleaseIntentImplementation};
use crate::external::{self, ExternalToolRunner};
use crate::render::{
    SyncError, checked_root, read_regular, staged_replace, verified_managed_files,
};
use crate::{release, release_intent};
use std::collections::BTreeMap;
use std::path::{Component, Path};
use std::process::{Command, Stdio};

const MANAGED_RECORD: &str = "factory/managed-files.json";
type ProtectedFiles = BTreeMap<String, Option<Vec<u8>>>;

fn error(message: impl std::fmt::Display) -> SyncError {
    SyncError(format!("release preparation: {message}"))
}

fn relative(path: &Path) -> Result<&str, SyncError> {
    let text = path.to_str().ok_or_else(|| error("paths must be UTF-8"))?;
    if text.is_empty()
        || text.contains(['\\', ':'])
        || text.chars().any(char::is_control)
        || text.split('/').any(|part| {
            part.is_empty() || matches!(part, "." | "..") || part.eq_ignore_ascii_case(".git")
        })
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(error(format!("unsafe relative path: {text:?}")));
    }
    Ok(text)
}

pub(crate) fn relative_config_path(root: &Path, path: &Path) -> Result<String, SyncError> {
    let path = crate::render::resolve_os_root_alias(path);
    let path = if path.is_absolute() {
        path.strip_prefix(root)
            .map_err(|_| error("config must be inside the checkout"))?
    } else {
        &path
    };
    relative(path).map(str::to_owned)
}

fn git(root: &Path, arguments: &[&str]) -> Result<Vec<u8>, SyncError> {
    let output = Command::new("git")
        .args(["--no-replace-objects", "--literal-pathspecs"])
        .args(arguments)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| error(format!("cannot run Git: {source}")))?;
    if !output.status.success() {
        return Err(error(format!(
            "Git failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

fn head(root: &Path) -> Result<String, SyncError> {
    let bytes = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let revision = std::str::from_utf8(&bytes).map_err(error)?.trim();
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(error("HEAD must resolve to one commit"));
    }
    Ok(revision.to_owned())
}

fn tracked(root: &Path, revision: &str, path: &str) -> Result<Option<Vec<u8>>, SyncError> {
    relative(Path::new(path))?;
    let listing = git(root, &["ls-tree", "-z", revision, "--", path])?;
    if listing.is_empty() {
        return Ok(None);
    }
    let entry = std::str::from_utf8(&listing).map_err(error)?;
    let (metadata, actual) = entry
        .split_once('\t')
        .ok_or_else(|| error("invalid Git tree entry"))?;
    let fields: Vec<_> = metadata.split_whitespace().collect();
    if actual != format!("{path}\0")
        || fields.len() != 3
        || !matches!(fields[0], "100644" | "100755")
        || fields[1] != "blob"
    {
        return Err(error(format!("trusted {path} must be a regular Git blob")));
    }
    git(root, &["cat-file", "blob", fields[2]]).map(Some)
}

fn required(root: &Path, path: &str) -> Result<Vec<u8>, SyncError> {
    read_regular(&root.join(path))?.ok_or_else(|| error(format!("missing {path}")))
}

fn document(bytes: &[u8], path: &str) -> Result<toml::Value, SyncError> {
    toml::from_str(std::str::from_utf8(bytes).map_err(error)?)
        .map_err(|source| error(format!("invalid {path}: {source}")))
}

fn version_changes(
    before: &[u8],
    after: &[u8],
    fields: &[String],
) -> Result<toml::Value, SyncError> {
    let original = document(before, "Cargo.toml")?;
    let prepared = document(after, "Cargo.toml")?;
    let mut normalized = prepared.clone();
    for field in fields {
        let Some(("Cargo.toml", key)) = field.split_once(':') else {
            continue;
        };
        let mut old = &original;
        let mut new = &mut normalized;
        for component in key.split('.') {
            old = old
                .get(component)
                .ok_or_else(|| error(format!("missing version field {field}")))?;
            new = new
                .get_mut(component)
                .ok_or_else(|| error(format!("missing version field {field}")))?;
        }
        if !old.is_str() || !new.is_str() {
            return Err(error(format!("version field must be a string: {field}")));
        }
        *new = old.clone();
    }
    if original != normalized {
        return Err(error(
            "Cargo.toml changed outside configured version fields",
        ));
    }
    Ok(prepared)
}

fn validate_native_cargo_version_changes(
    before: &[u8],
    after: &[u8],
    native: &release_intent::NativeChangieConfig,
) -> Result<toml::Value, SyncError> {
    let original = document(before, "Cargo.toml")?;
    let prepared = document(after, "Cargo.toml")?;
    let old = original
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| error("Cargo.toml requires a literal package.version"))?;
    let new = prepared
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| error("Cargo.toml requires a literal package.version"))?;
    semver::Version::parse(new)
        .map_err(|_| error("prepared package.version must be exact SemVer"))?;
    if old != new && !native.replaces_cargo() {
        return Err(error(
            "Cargo.toml version changed without a native Changie replacement",
        ));
    }
    let mut normalized = prepared.clone();
    normalized["package"]["version"] = old.into();
    if original != normalized {
        return Err(error(
            "Cargo.toml changed outside its native package version",
        ));
    }
    Ok(prepared)
}

#[cfg(test)]
mod native_version_tests {
    use super::*;

    fn native() -> crate::release_intent::NativeChangieConfig {
        serde_yaml_ng::from_str(
            "replacements:\n  - path: Cargo.toml\n    find: version\n    replace: '{{.VersionNoPrefix}}'\n",
        )
        .unwrap()
    }

    #[test]
    fn native_version_changes_accept_only_the_package_version() {
        let original = b"[package]\nname = \"native\"\nversion = \"0.1.0\"\n";
        let prepared = b"[package]\nname = \"native\"\nversion = \"0.2.0\"\n";
        let cargo = validate_native_cargo_version_changes(original, prepared, &native()).unwrap();
        assert_eq!(cargo["package"]["version"].as_str(), Some("0.2.0"));
    }

    #[test]
    fn native_replacements_cannot_authorize_nonversion_changes() {
        let original = b"[package]\nname = \"native\"\nversion = \"0.1.0\"\n";
        for prepared in [
            b"[package]\nname = \"other\"\nversion = \"0.2.0\"\n".as_slice(),
            b"[package]\nname = \"native\"\nversion = \"0.2.0\"\n[dependencies]\nunapproved = \"1\"\n",
            b"[package]\nname = \"native\"\nversion = \"not-a-version\"\n",
        ] {
            assert!(
                validate_native_cargo_version_changes(original, prepared, &native()).is_err()
            );
        }
    }

    #[test]
    fn native_version_change_requires_the_native_cargo_replacement() {
        let native = serde_yaml_ng::from_str("changesDir: .changes\n").unwrap();
        assert!(
            validate_native_cargo_version_changes(
                b"[package]\nversion = \"0.1.0\"\n",
                b"[package]\nversion = \"0.2.0\"\n",
                &native,
            )
            .is_err()
        );
    }
}

fn lock_root<'a>(lock: &'a mut toml::Value, name: &str) -> Result<&'a mut toml::Value, SyncError> {
    let packages = lock
        .get_mut("package")
        .and_then(toml::Value::as_array_mut)
        .ok_or_else(|| error("Cargo.lock requires package records"))?;
    let mut roots = packages.iter_mut().filter(|package| {
        package.get("name").and_then(toml::Value::as_str) == Some(name)
            && package.get("source").is_none()
    });
    let root = roots
        .next()
        .ok_or_else(|| error("Cargo.lock requires one root package"))?;
    if roots.next().is_some() {
        return Err(error("Cargo.lock requires one root package"));
    }
    Ok(root)
}

fn lock_changes(before: &[u8], after: &[u8], cargo: &toml::Value) -> Result<(), SyncError> {
    let mut original = document(before, "Cargo.lock")?;
    let mut normalized = document(after, "Cargo.lock")?;
    let name = cargo
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| error("missing Cargo package name"))?;
    let approved = lock_root(&mut original, name)?
        .get("version")
        .filter(|value| value.is_str())
        .ok_or_else(|| error("Cargo.lock root version must be a string"))?
        .clone();
    let prepared = lock_root(&mut normalized, name)?
        .get_mut("version")
        .filter(|value| value.is_str())
        .ok_or_else(|| error("Cargo.lock root version must be a string"))?;
    *prepared = approved;
    if original != normalized {
        return Err(error("Cargo.lock changed outside the root package version"));
    }
    Ok(())
}

fn capture_protected(
    root: &Path,
    revision: &str,
    paths: &[&str],
) -> Result<ProtectedFiles, SyncError> {
    paths
        .iter()
        .map(|path| {
            let approved = tracked(root, revision, path)?;
            if read_regular(&root.join(path))? != approved {
                return Err(error(format!(
                    "protected file differs from trusted HEAD: {path}"
                )));
            }
            Ok(((*path).to_owned(), approved))
        })
        .collect()
}

fn check_plan(
    root: &Path,
    tools: &impl ExternalToolRunner,
    cargo: &toml::Value,
    library: bool,
) -> Result<(), SyncError> {
    let version = cargo
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| error("missing Cargo package version"))?;
    let tag = if library {
        release::package_tag(
            cargo["package"]
                .as_table()
                .ok_or_else(|| error("missing package"))?,
            true,
        )?
    } else {
        format!("v{version}")
    };
    let plan = tools
        .run(
            root,
            "dist",
            &["plan", "--tag", &tag, "--output-format=json"],
        )
        .map_err(|source| error(format!("dist plan failed: {source}")))?;
    let plan: serde_json::Value = serde_json::from_slice(&plan)
        .map_err(|source| error(format!("invalid dist plan: {source}")))?;
    if plan
        .get("announcement_tag")
        .and_then(serde_json::Value::as_str)
        != Some(&tag)
    {
        return Err(error("dist plan does not match the prepared release tag"));
    }
    Ok(())
}

fn capture_external_base(
    root: &Path,
    revision: &str,
    protected: &mut ProtectedFiles,
    config: &FactoryConfig,
) -> Result<Vec<u8>, SyncError> {
    let definition = release::external_tool(config, |path| tracked(root, revision, path))?;
    let approved_record = tracked(root, revision, external::RECORD)?.ok_or_else(|| {
        error("missing trusted factory/external-files.json; run ordinary acme sync first")
    })?;
    let approved_snapshot =
        external::snapshot_from(&definition, |path| tracked(root, revision, path))?;
    if external::parse(&approved_record, &definition)? != approved_snapshot {
        return Err(error(
            "factory/external-files.json does not match trusted HEAD inputs",
        ));
    }
    for path in definition.inputs.iter().chain(&definition.outputs) {
        if matches!(path.as_str(), "Cargo.toml" | "Cargo.lock") {
            continue;
        }
        let approved = tracked(root, revision, path)?;
        if read_regular(&root.join(path))? != approved {
            return Err(error(format!(
                "protected external file differs from trusted HEAD: {path}"
            )));
        }
        protected.insert(path.clone(), approved);
    }
    Ok(approved_record)
}

fn verify_unchanged(
    root: &Path,
    revision: &str,
    protected: &ProtectedFiles,
    captured: &external::Record,
    record_before: &[u8],
    definition: &external::ToolDefinition,
) -> Result<(), SyncError> {
    if *captured != external::snapshot(root, definition)? {
        return Err(error("external files changed during release validation"));
    }
    for (path, bytes) in protected {
        if read_regular(&root.join(path))? != *bytes {
            return Err(error(format!(
                "protected file changed during validation: {path}"
            )));
        }
    }
    if head(root)? != revision {
        return Err(error("HEAD changed during validation"));
    }
    if read_regular(&root.join(external::RECORD))?.as_deref() != Some(record_before) {
        return Err(error(
            "factory/external-files.json changed during validation",
        ));
    }
    Ok(())
}

/// Record only validated release metadata. Do not synchronize factory outputs.
///
/// The trusted base is HEAD. Check mode reads Git and local files without running cargo-dist.
pub fn prepare_release(root: &Path, config_path: &Path, check: bool) -> Result<(), SyncError> {
    prepare_release_with_tools(root, config_path, check, &external::SystemTools)
}

fn prepare_release_with_tools(
    root: &Path,
    config_path: &Path,
    check: bool,
    tools: &impl ExternalToolRunner,
) -> Result<(), SyncError> {
    let root = checked_root(root, "release preparation")?;
    let top = git(&root, &["rev-parse", "--show-toplevel"])?;
    let top = Path::new(std::str::from_utf8(&top).map_err(error)?.trim());
    if top != root {
        return Err(error("run from the Git checkout root"));
    }
    let config_path = relative_config_path(&root, config_path)?;
    let revision = head(&root)?;
    let mut protected = capture_protected(
        &root,
        &revision,
        &[
            &config_path,
            MANAGED_RECORD,
            ".mise.toml",
            "mise.toml",
            ".changie.yaml",
        ],
    )?;
    let config_bytes = required(&root, &config_path)?;
    let loaded = FactoryConfig::from_toml(std::str::from_utf8(&config_bytes).map_err(error)?)
        .map_err(error)?;
    let config = &loaded;
    if config.toolchain.acme.bootstrap || config.toolchain.acme.version != env!("CARGO_PKG_VERSION")
    {
        return Err(error(format!(
            "requires a concrete Acme pin matching {}",
            env!("CARGO_PKG_VERSION")
        )));
    }
    if !config.modules.release.enabled()
        || config.modules.release.implementation() != Some(ReleaseImplementation::CargoDist)
    {
        return Err(error("requires enabled cargo-dist execution"));
    }
    let intent = config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| {
            module.enabled && module.implementation() == ReleaseIntentImplementation::Changie
        })
        .and_then(crate::config::ReleaseIntentModuleConfig::changie)
        .ok_or_else(|| error("requires enabled Changie release intent"))?;

    let owned = required(&root, MANAGED_RECORD)?;
    for (path, bytes) in verified_managed_files(&root, &owned)? {
        if tracked(&root, &revision, &path)?.as_deref() != Some(&bytes) {
            return Err(error(format!(
                "owned file differs from trusted HEAD: {path}"
            )));
        }
        protected.insert(path, Some(bytes));
    }
    let definition = release::external_tool(config, |path| read_regular(&root.join(path)))?;
    let approved_record = capture_external_base(&root, &revision, &mut protected, config)?;
    let before_cargo = tracked(&root, &revision, "Cargo.toml")?
        .ok_or_else(|| error("missing trusted Cargo.toml"))?;
    let cargo = version_changes(
        &before_cargo,
        &required(&root, "Cargo.toml")?,
        &intent.version_files,
    )?;
    let before_lock = tracked(&root, &revision, "Cargo.lock")?
        .ok_or_else(|| error("missing trusted Cargo.lock"))?;
    lock_changes(&before_lock, &required(&root, "Cargo.lock")?, &cargo)?;
    release::preflight(config, &root)?;
    release_intent::preflight(config, &root).map_err(error)?;
    let captured = external::snapshot(&root, &definition)?;
    let record_before = required(&root, external::RECORD)?;
    if record_before != approved_record && external::parse(&record_before, &definition)? != captured
    {
        return Err(error(
            "factory/external-files.json differs from the trusted or prepared baseline",
        ));
    }
    if check {
        return external::verify(config, &root);
    }
    let pending = external::prepare(config, &root, false, tools, &BTreeMap::new())?
        .ok_or_else(|| error("missing cargo-dist recorder"))?;
    check_plan(&root, tools, &cargo, config.profile == "library")?;
    verify_unchanged(
        &root,
        &revision,
        &protected,
        &captured,
        &record_before,
        &definition,
    )?;
    if pending.before.as_deref() != Some(&record_before) {
        return Err(error(
            "factory/external-files.json changed during validation",
        ));
    }
    if record_before != pending.after {
        staged_replace(&root.join(external::RECORD), &pending.after)?;
    }
    Ok(())
}
