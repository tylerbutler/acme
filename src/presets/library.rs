use crate::render::{SyncError, check_directories, read_regular};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use toml::Value;

#[derive(Debug, Eq, PartialEq)]
pub struct LibraryInputs {
    pub channel: String,
    pub components: Vec<String>,
}

pub(super) fn checked_root(root: &Path) -> Result<PathBuf, SyncError> {
    if root.as_os_str().is_empty() {
        return Err(error("library root must be an existing directory"));
    }
    if root
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(error(
            "library root must not contain parent (..) components",
        ));
    }
    let root = std::path::absolute(root)
        .map_err(|source| error(&format!("cannot resolve {}: {source}", root.display())))?;
    check_directories(&root)?;
    if !root.is_dir() {
        return Err(error("library root must be an existing directory"));
    }
    Ok(root)
}

pub fn preflight_library(root: &Path) -> Result<LibraryInputs, SyncError> {
    let root = checked_root(root)?;
    let manifest = read_toml(&root, "Cargo.toml")?;
    let msrv = validate_manifest(&root, &manifest)?;
    let inputs = validate_toolchain(&root, msrv)?;
    validate_lockfile(&read_toml(&root, "Cargo.lock")?)?;
    validate_cargo_config(&root)?;
    Ok(inputs)
}

fn validate_manifest(root: &Path, manifest: &Value) -> Result<(u64, u64), SyncError> {
    let package = manifest
        .get("package")
        .and_then(Value::as_table)
        .ok_or_else(|| error("Cargo.toml requires a root package"))?;
    if manifest.get("workspace").is_some()
        || package.contains_key("workspace")
        || manifest
            .get("lints")
            .and_then(Value::as_table)
            .is_some_and(|table| table.contains_key("workspace"))
        || package.values().any(|value| {
            value
                .as_table()
                .is_some_and(|table| table.contains_key("workspace"))
        })
    {
        return Err(error(
            "Rust library does not support workspaces or inheritance",
        ));
    }
    for field in ["name", "version"] {
        literal(package, field)?;
    }
    if literal(package, "edition")? != "2024" {
        return Err(error("Rust library requires edition = \"2024\""));
    }
    let msrv = version(literal(package, "rust-version")?)?;
    if msrv < (85, 0) {
        return Err(error("Rust library MSRV must be at least 1.85"));
    }
    validate_manifest_dependencies(manifest)?;
    if manifest.get("bin").is_some()
        || read_regular(&root.join("src/main.rs"))?.is_some()
        || !directory_entries(&root.join("src/bin"))?.is_empty()
    {
        return Err(error("Rust library does not support binary targets"));
    }
    if read_regular(&root.join("build.rs"))?.is_some()
        || package
            .get("build")
            .is_some_and(|value| value != &Value::Boolean(false))
    {
        return Err(error("Rust library does not support root build scripts"));
    }
    if let Some(lib) = manifest.get("lib") {
        let lib = lib.as_table().ok_or_else(|| error("lib must be a table"))?;
        if lib.get("path").is_some_and(|path| path.as_str() != Some("src/lib.rs"))
            || lib.get("proc-macro").is_some_and(|value| value != &Value::Boolean(false))
            || lib.get("crate-type").is_some_and(|value| {
                !matches!(value.as_array().map(Vec::as_slice), Some([Value::String(kind)]) if kind == "lib" || kind == "rlib")
            })
        {
            return Err(error("Rust library requires an ordinary src/lib.rs target"));
        }
    } else if package
        .get("autolib")
        .is_some_and(|value| value != &Value::Boolean(true))
    {
        return Err(error("Rust library requires an enabled lib target"));
    }
    require_source(root, "src/lib.rs")?;
    let features = feature_names(manifest)?;
    for (field, directory, automatic) in [
        ("example", "examples", "autoexamples"),
        ("bench", "benches", "autobenches"),
        ("test", "tests", "autotests"),
    ] {
        let discover = match package.get(automatic) {
            None | Some(Value::Boolean(true)) => true,
            Some(Value::Boolean(false)) => false,
            Some(_) => return Err(error(&format!("package.{automatic} must be a boolean"))),
        };
        validate_targets(root, manifest.get(field), directory, discover, &features)?;
    }
    Ok(msrv)
}

fn validate_dependencies(value: &Value) -> Result<(), SyncError> {
    for field in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(dependencies) = value.get(field) {
            validate_dependency_table(dependencies)?;
        }
    }
    Ok(())
}

fn validate_dependency_table(dependencies: &Value) -> Result<(), SyncError> {
    for dependency in dependencies
        .as_table()
        .ok_or_else(|| error("dependencies must be a table"))?
        .values()
    {
        if dependency
            .as_table()
            .is_some_and(|table| table.contains_key("path") || table.contains_key("workspace"))
        {
            return Err(error(
                "Rust library does not support path dependencies or workspace inheritance",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_manifest_dependencies(manifest: &Value) -> Result<(), SyncError> {
    validate_dependencies(manifest)?;
    if let Some(targets) = manifest.get("target") {
        for target in targets
            .as_table()
            .ok_or_else(|| error("target must be a table"))?
            .values()
        {
            validate_dependencies(target)?;
        }
    }
    if let Some(patches) = manifest.get("patch") {
        for dependencies in patches
            .as_table()
            .ok_or_else(|| error("patch must be a table"))?
            .values()
        {
            validate_dependency_table(dependencies)?;
        }
    }
    if let Some(replacements) = manifest.get("replace") {
        validate_dependency_table(replacements)?;
    }
    Ok(())
}

pub(super) fn validate_lockfile(lock: &Value) -> Result<(), SyncError> {
    if lock.get("version").and_then(Value::as_integer) != Some(4) {
        return Err(error("Cargo.lock requires version = 4"));
    }
    let packages = lock
        .get("package")
        .and_then(Value::as_array)
        .filter(|packages| !packages.is_empty())
        .ok_or_else(|| error("Cargo.lock requires package records"))?;
    for package in packages {
        let package = package
            .as_table()
            .ok_or_else(|| error("Cargo.lock package must be a table"))?;
        literal(package, "name")?;
        literal(package, "version")?;
        if ["source", "checksum", "replace"].iter().any(|field| {
            package
                .get(*field)
                .is_some_and(|value| value.as_str().is_none())
        }) || package.get("dependencies").is_some_and(|value| {
            value
                .as_array()
                .is_none_or(|entries| entries.iter().any(|entry| entry.as_str().is_none()))
        }) {
            return Err(error("Cargo.lock package fields have invalid types"));
        }
    }
    Ok(())
}

pub(super) fn feature_names(manifest: &Value) -> Result<BTreeSet<String>, SyncError> {
    let mut names = BTreeSet::new();
    let mut explicit_dependencies = BTreeSet::new();
    if let Some(features) = manifest.get("features") {
        for (name, values) in features
            .as_table()
            .ok_or_else(|| error("features must be a table"))?
        {
            names.insert(name.clone());
            for value in values
                .as_array()
                .ok_or_else(|| error("feature values must be arrays"))?
            {
                let value = value
                    .as_str()
                    .ok_or_else(|| error("feature values must be strings"))?;
                if let Some(dependency) = value.strip_prefix("dep:") {
                    explicit_dependencies.insert(dependency.to_owned());
                }
            }
        }
    }
    add_optional_features(manifest, &explicit_dependencies, &mut names)?;
    if let Some(targets) = manifest.get("target").and_then(Value::as_table) {
        for target in targets.values() {
            add_optional_features(target, &explicit_dependencies, &mut names)?;
        }
    }
    Ok(names)
}

fn add_optional_features(
    value: &Value,
    suppressed: &BTreeSet<String>,
    names: &mut BTreeSet<String>,
) -> Result<(), SyncError> {
    for dependencies in ["dependencies", "build-dependencies"]
        .iter()
        .filter_map(|field| value.get(*field))
    {
        for (name, dependency) in dependencies
            .as_table()
            .ok_or_else(|| error("dependencies must be a table"))?
        {
            if dependency.get("optional").and_then(Value::as_bool) == Some(true)
                && !suppressed.contains(name)
            {
                names.insert(name.clone());
            }
        }
    }
    Ok(())
}

fn validate_targets(
    root: &Path,
    explicit: Option<&Value>,
    directory: &str,
    discover: bool,
    features: &BTreeSet<String>,
) -> Result<(), SyncError> {
    let mut candidates: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in directory_entries(&root.join(directory))? {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| error("target names must be UTF-8"))?;
        let relative = format!("{directory}/{name}");
        if path.is_dir() {
            validate_tree(&path)?;
            if discover && directory != "tests" && read_regular(&path.join("main.rs"))?.is_some() {
                require_source(root, &format!("{relative}/main.rs"))?;
                candidates
                    .entry(name.into())
                    .or_default()
                    .push(format!("{relative}/main.rs"));
            }
        } else if discover && path.extension().is_some_and(|extension| extension == "rs") {
            require_source(root, &relative)?;
            candidates
                .entry(name.trim_end_matches(".rs").into())
                .or_default()
                .push(relative);
        }
    }
    let mut declared = BTreeSet::new();
    if let Some(explicit) = explicit {
        for target in explicit
            .as_array()
            .ok_or_else(|| error("example/bench targets must be arrays"))?
        {
            let target = target
                .as_table()
                .ok_or_else(|| error("example/bench target must be a table"))?;
            if target.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "name" | "path" | "harness" | "required-features"
                )
            }) {
                return Err(error("unsupported example/bench target key"));
            }
            let name = literal(target, "name")?;
            if name.contains(['/', '\\'])
                || matches!(name, "." | "..")
                || name.chars().any(char::is_control)
                || !declared.insert(name)
            {
                return Err(error("unsafe or duplicate example/bench target name"));
            }
            let mut ordinary = vec![format!("{directory}/{name}.rs")];
            if directory != "tests" {
                ordinary.push(format!("{directory}/{name}/main.rs"));
            }
            let path = target_path(root, target.get("path"), &ordinary)?;
            require_source(root, &path)?;
            if candidates
                .get(name)
                .is_some_and(|paths| paths.iter().any(|candidate| candidate != &path))
            {
                return Err(error("ambiguous duplicate example/bench target"));
            }
            candidates.insert(name.into(), vec![path]);
            if target
                .get("harness")
                .is_some_and(|value| value.as_bool().is_none())
            {
                return Err(error("target harness must be a boolean"));
            }
            if let Some(required) = target.get("required-features") {
                let mut seen = BTreeSet::new();
                for feature in required
                    .as_array()
                    .ok_or_else(|| error("required-features must be an array"))?
                {
                    let feature = feature
                        .as_str()
                        .ok_or_else(|| error("required-features must contain strings"))?;
                    if !features.contains(feature) || !seen.insert(feature) {
                        return Err(error(
                            "required-features must name distinct declared or implicit features",
                        ));
                    }
                }
            }
        }
    }
    if candidates.values().any(|paths| paths.len() != 1) {
        return Err(error("ambiguous duplicate example/bench target"));
    }
    Ok(())
}

fn target_path(
    root: &Path,
    path: Option<&Value>,
    ordinary: &[String],
) -> Result<String, SyncError> {
    if let Some(path) = path {
        let path = path
            .as_str()
            .ok_or_else(|| error("target path must be a string"))?;
        if !ordinary.iter().any(|ordinary| ordinary == path) {
            return Err(error("example/bench path must be ordinary for its name"));
        }
        return Ok(path.to_owned());
    }
    let mut found = Vec::new();
    for path in ordinary {
        if read_regular(&root.join(path))?.is_some() {
            found.push(path.clone());
        }
    }
    if found.len() != 1 {
        return Err(error("example/bench requires one unambiguous entry point"));
    }
    Ok(found.remove(0))
}

fn validate_tree(directory: &Path) -> Result<(), SyncError> {
    for path in directory_entries(directory)? {
        if path.is_dir() {
            validate_tree(&path)?;
        }
    }
    Ok(())
}

pub(super) fn directory_entries(directory: &Path) -> Result<Vec<std::path::PathBuf>, SyncError> {
    check_directories(directory)?;
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(error(&format!(
                "cannot read {}: {source}",
                directory.display()
            )));
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|source| error(&format!("cannot read {}: {source}", directory.display())))?
            .path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|source| error(&format!("cannot inspect {}: {source}", path.display())))?;
        if metadata.is_symlink() || (!metadata.is_file() && !metadata.is_dir()) {
            return Err(error(&format!("unsafe Cargo input: {}", path.display())));
        }
        paths.push(path);
    }
    paths.sort();
    Ok(paths)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolchainFile {
    toolchain: Toolchain,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toolchain {
    channel: String,
    components: Vec<String>,
    profile: Option<String>,
}

fn validate_toolchain(root: &Path, msrv: (u64, u64)) -> Result<LibraryInputs, SyncError> {
    if read_regular(&root.join("rust-toolchain"))?.is_some() {
        return Err(error("Rust library requires only rust-toolchain.toml"));
    }
    let value = read_toml(root, "rust-toolchain.toml")?;
    let file: ToolchainFile = value
        .try_into()
        .map_err(|source| error(&format!("invalid rust-toolchain.toml: {source}")))?;
    let toolchain = file.toolchain;
    if version(&toolchain.channel)? < msrv {
        return Err(error(
            "Rust toolchain channel must be at least package MSRV",
        ));
    }
    let components: BTreeSet<_> = toolchain.components.iter().map(String::as_str).collect();
    if components.len() != toolchain.components.len()
        || !components.contains("rustfmt")
        || !components.contains("clippy")
        || components
            .iter()
            .any(|name| !matches!(*name, "rustfmt" | "clippy" | "llvm-tools-preview"))
        || toolchain
            .profile
            .as_deref()
            .is_some_and(|profile| !matches!(profile, "minimal" | "default" | "complete"))
    {
        return Err(error("unsupported Rust toolchain profile or components"));
    }
    Ok(LibraryInputs {
        channel: toolchain.channel,
        components: toolchain.components,
    })
}

pub(super) fn version(text: &str) -> Result<(u64, u64), SyncError> {
    let parts: Vec<_> = text.split('.').collect();
    if !(2..=3).contains(&parts.len()) || parts[0] != "1" {
        return Err(error("Rust version must be 1.MINOR or 1.MINOR.PATCH"));
    }
    let mut numbers = Vec::new();
    for part in &parts[1..] {
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(error(
                "Rust version requires decimal components without leading zeros",
            ));
        }
        numbers.push(
            part.parse::<u64>()
                .map_err(|_| error("Rust version component is too large"))?,
        );
    }
    Ok((numbers[0], numbers.get(1).copied().unwrap_or(0)))
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CargoConfig {
    alias: BTreeMap<String, String>,
    build: BuildConfig,
    net: NetConfig,
    target: BTreeMap<String, BTreeMap<String, Value>>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildConfig {
    jobs: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NetConfig {
    retry: Option<u64>,
}

pub(super) fn validate_cargo_config(root: &Path) -> Result<(), SyncError> {
    if read_regular(&root.join(".cargo/config"))?.is_some() {
        return Err(error("legacy .cargo/config is unsupported"));
    }
    let Some(bytes) = read_regular(&root.join(".cargo/config.toml"))? else {
        return Ok(());
    };
    let config: CargoConfig = parse_toml(&bytes, ".cargo/config.toml")?
        .try_into()
        .map_err(|source| error(&format!("unsupported .cargo/config.toml: {source}")))?;
    let allowed = BTreeMap::from([
        ("b", "build"),
        ("c", "check"),
        ("t", "test"),
        ("r", "run"),
        ("d", "doc"),
    ]);
    if config
        .alias
        .iter()
        .any(|(name, command)| allowed.get(name.as_str()).copied() != Some(command.as_str()))
        || config.build.jobs == Some(0)
        || config
            .target
            .iter()
            .any(|(target, table)| target != "x86_64-unknown-linux-gnu" || !table.is_empty())
    {
        return Err(error(
            "unsupported Cargo config alias, build.jobs or target",
        ));
    }
    let _ = config.net.retry;
    Ok(())
}

pub(super) fn literal<'a>(table: &'a toml::Table, field: &str) -> Result<&'a str, SyncError> {
    table
        .get(field)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| error(&format!("Cargo.toml requires nonempty literal {field}")))
}

pub(super) fn require_source(root: &Path, path: &str) -> Result<(), SyncError> {
    if Path::new(path)
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(error(
            "Rust source paths must be relative without parent components",
        ));
    }
    let bytes = required(root, path)?;
    if std::str::from_utf8(&bytes).is_err() || bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(error(&format!(
            "Rust source must be nonempty UTF-8: {path}"
        )));
    }
    Ok(())
}

pub(super) fn read_toml(root: &Path, path: &str) -> Result<Value, SyncError> {
    parse_toml(&required(root, path)?, path)
}

pub(super) fn parse_toml(bytes: &[u8], path: &str) -> Result<Value, SyncError> {
    let text =
        std::str::from_utf8(bytes).map_err(|source| error(&format!("invalid {path}: {source}")))?;
    toml::from_str(text).map_err(|source| error(&format!("invalid {path}: {source}")))
}

fn required(root: &Path, path: &str) -> Result<Vec<u8>, SyncError> {
    read_regular(&root.join(path))?
        .ok_or_else(|| error(&format!("missing Cargo prerequisite {path}")))
}

pub(super) fn error(message: &str) -> SyncError {
    SyncError(message.to_owned())
}
