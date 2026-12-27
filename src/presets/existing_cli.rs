use super::library::{
    directory_entries, error, feature_names, literal, parse_toml, read_toml, require_source,
    validate_cargo_config_with_settings, validate_lockfile, validate_manifest_dependencies,
    version,
};
use crate::render::{SyncError, checked_root, read_regular};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};
use toml::Value;

pub fn preflight_existing_cli(root: &Path) -> Result<(), SyncError> {
    preflight_existing_cli_with_settings(root, &BTreeMap::new())
}

pub fn preflight_existing_cli_with_settings(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), SyncError> {
    let root = checked_root(root, "CLI")?;
    let manifest = read_toml(&root, "Cargo.toml", settings)?;
    validate_manifest(&root, &manifest)?;
    validate_lockfile(&read_toml(&root, "Cargo.lock", settings)?)?;
    validate_toolchain(&root, settings)?;
    validate_cargo_config_with_settings(&root, settings)?;
    validate_directory_targets(&root, &manifest)?;
    Ok(())
}

fn validate_manifest(root: &Path, manifest: &Value) -> Result<(), SyncError> {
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
        || package.iter().any(|(field, value)| {
            field != "metadata"
                && value
                    .as_table()
                    .is_some_and(|table| table.contains_key("workspace"))
        })
    {
        return Err(error("Rust CLI does not support workspaces or inheritance"));
    }
    for field in ["name", "version"] {
        literal(package, field)?;
    }
    if literal(package, "edition")? != "2024" {
        return Err(error("Rust CLI requires edition = \"2024\""));
    }
    if version(literal(package, "rust-version")?)? < (85, 0) {
        return Err(error("Rust CLI MSRV must be at least 1.85"));
    }
    validate_manifest_dependencies(manifest)?;
    if binary_target_paths(root, manifest, package)?.is_empty() {
        return Err(error("Rust CLI requires at least one binary target"));
    }
    validate_library_target(root, manifest)?;
    validate_build_script(root, package)?;
    Ok(())
}

pub(super) fn binary_target_paths(
    root: &Path,
    manifest: &Value,
    package: &toml::Table,
) -> Result<Vec<std::path::PathBuf>, SyncError> {
    let discover = package.get("autobins").map_or(Ok(true), |value| {
        value
            .as_bool()
            .ok_or_else(|| error("package.autobins must be a boolean"))
    })?;
    let features = feature_names(manifest)?;
    let mut targets = BTreeMap::<String, String>::new();
    if discover {
        if read_regular(&root.join("src/main.rs"))?.is_some() {
            require_source(root, "src/main.rs")?;
            targets.insert(
                package["name"].as_str().unwrap().to_owned(),
                "src/main.rs".to_owned(),
            );
        }
        for path in directory_entries(&root.join("src/bin"))? {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| error("binary target names must be UTF-8"))?;
            if path.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
                let relative = format!("src/bin/{name}");
                require_source(root, &relative)?;
                insert_target(&mut targets, name.trim_end_matches(".rs"), &relative)?;
            } else if path.is_dir() {
                validate_tree(&path)?;
                let source = path.join("main.rs");
                if read_regular(&source)?.is_some() {
                    let relative = format!("src/bin/{name}/main.rs");
                    require_source(root, &relative)?;
                    insert_target(&mut targets, name, &relative)?;
                }
            }
        }
    }
    if let Some(explicit) = manifest.get("bin") {
        let mut names = BTreeSet::new();
        for target in explicit
            .as_array()
            .ok_or_else(|| error("bin targets must be an array"))?
        {
            let target = target
                .as_table()
                .ok_or_else(|| error("bin target must be a table"))?;
            if target.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "name" | "path" | "test" | "bench" | "doc" | "required-features"
                )
            }) {
                return Err(error("unsupported bin target key"));
            }
            let name = literal(target, "name")?;
            if unsafe_target_name(name) {
                return Err(error("unsafe binary target name"));
            }
            if !names.insert(name) {
                return Err(error("duplicate binary target name"));
            }
            let ordinary = if let Some(path) = target.get("path") {
                let path = path
                    .as_str()
                    .filter(|path| is_rs_path(path) && safe_relative(path))
                    .ok_or_else(|| error("binary target path must be a safe relative .rs path"))?;
                vec![path.to_owned()]
            } else if name == package["name"].as_str().unwrap() {
                vec!["src/main.rs".to_owned()]
            } else {
                vec![
                    format!("src/bin/{name}.rs"),
                    format!("src/bin/{name}/main.rs"),
                ]
            };
            let path = one_source(root, &ordinary, "binary target")?;
            targets.insert(name.to_owned(), path);
            for field in ["test", "bench", "doc"] {
                if target
                    .get(field)
                    .is_some_and(|value| value.as_bool().is_none())
                {
                    return Err(error(&format!("bin target {field} must be a boolean")));
                }
            }
            validate_required_features(target, &features)?;
        }
    }
    Ok(targets
        .into_values()
        .map(std::path::PathBuf::from)
        .collect())
}

fn validate_library_target(root: &Path, manifest: &Value) -> Result<(), SyncError> {
    let source = read_regular(&root.join("src/lib.rs"))?;
    if let Some(value) = manifest.get("lib") {
        let lib = value
            .as_table()
            .ok_or_else(|| error("lib must be a table"))?;
        if lib
            .get("path")
            .is_some_and(|path| path.as_str() != Some("src/lib.rs"))
            || lib
                .get("proc-macro")
                .is_some_and(|value| value != &Value::Boolean(false))
            || lib.get("crate-type").is_some_and(|value| {
                !matches!(
                    value.as_array().map(Vec::as_slice),
                    Some([Value::String(kind)]) if kind == "lib" || kind == "rlib"
                )
            })
        {
            return Err(error("Rust CLI requires an ordinary src/lib.rs target"));
        }
        require_source(root, "src/lib.rs")?;
    } else if source.is_some() {
        require_source(root, "src/lib.rs")?;
    }
    Ok(())
}

fn validate_build_script(root: &Path, package: &toml::Table) -> Result<(), SyncError> {
    let path = match package.get("build") {
        None | Some(Value::Boolean(true)) => Some("build.rs"),
        Some(Value::Boolean(false)) => None,
        Some(Value::String(path)) if is_rs_path(path) && safe_relative(path) => Some(path.as_str()),
        _ => {
            return Err(error(
                "package.build must be false or a safe relative .rs path",
            ));
        }
    };
    if let Some(path) = path {
        if read_regular(&root.join(path))?.is_some() {
            require_source(root, path)?;
        } else if package.get("build").is_some_and(Value::is_str) {
            return Err(error("configured build script is missing"));
        }
    }
    Ok(())
}

fn validate_toolchain(root: &Path, settings: &BTreeMap<String, Vec<u8>>) -> Result<(), SyncError> {
    let legacy = read_regular(&root.join("rust-toolchain"))?;
    let modern = super::read_with_settings(root, "rust-toolchain.toml", settings)?;
    if legacy.is_some() && modern.is_some() {
        return Err(error("use only one Rust toolchain file"));
    }
    if let Some(bytes) = legacy {
        let channel = std::str::from_utf8(&bytes)
            .map_err(|source| error(&format!("invalid rust-toolchain: {source}")))?;
        if channel.trim().is_empty() {
            return Err(error("rust-toolchain must be nonempty"));
        }
    }
    if let Some(bytes) = modern {
        let value = parse_toml(&bytes, "rust-toolchain.toml")?;
        if value
            .get("toolchain")
            .and_then(Value::as_table)
            .and_then(|toolchain| toolchain.get("channel"))
            .and_then(Value::as_str)
            .is_none_or(|channel| channel.trim().is_empty())
        {
            return Err(error(
                "rust-toolchain.toml requires a nonempty toolchain.channel",
            ));
        }
    }
    Ok(())
}

fn validate_directory_targets(root: &Path, manifest: &Value) -> Result<(), SyncError> {
    let package = manifest["package"].as_table().unwrap();
    let features = feature_names(manifest)?;
    for (field, directory, automatic) in [
        ("example", "examples", "autoexamples"),
        ("bench", "benches", "autobenches"),
        ("test", "tests", "autotests"),
    ] {
        let discover = package.get(automatic).map_or(Ok(true), |value| {
            value
                .as_bool()
                .ok_or_else(|| error(&format!("package.{automatic} must be a boolean")))
        })?;
        let root_entries = directory_entries(&root.join(directory))?;
        let mut candidates = BTreeMap::<String, String>::new();
        if discover {
            for path in &root_entries {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| error("target names must be UTF-8"))?;
                if path.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
                    let relative = format!("{directory}/{name}");
                    require_source(root, &relative)?;
                    insert_target(&mut candidates, name.trim_end_matches(".rs"), &relative)?;
                } else if path.is_dir() {
                    if directory != "tests" {
                        validate_tree(path)?;
                    }
                    let relative = format!("{directory}/{name}/main.rs");
                    if read_regular(&root.join(&relative))?.is_some() {
                        require_source(root, &relative)?;
                        insert_target(&mut candidates, name, &relative)?;
                    }
                }
            }
        } else if directory != "tests" {
            for path in &root_entries {
                if path.is_dir() {
                    validate_tree(path)?;
                }
            }
        }
        if let Some(explicit) = manifest.get(field) {
            let mut names = BTreeSet::new();
            for target in explicit
                .as_array()
                .ok_or_else(|| error("example/bench/test targets must be arrays"))?
            {
                let target = target
                    .as_table()
                    .ok_or_else(|| error("example/bench/test target must be a table"))?;
                if target.keys().any(|key| {
                    !matches!(
                        key.as_str(),
                        "name" | "path" | "harness" | "required-features"
                    )
                }) {
                    return Err(error("unsupported example/bench/test target key"));
                }
                let name = literal(target, "name")?;
                if unsafe_target_name(name) {
                    return Err(error("unsafe or duplicate example/bench/test target name"));
                }
                if !names.insert(name) {
                    return Err(error("duplicate example/bench/test target name"));
                }
                let path = if let Some(path) = target.get("path") {
                    let path = path
                        .as_str()
                        .filter(|path| safe_relative(path) && is_rs_path(path))
                        .ok_or_else(|| error("target path must be a safe relative .rs path"))?;
                    require_source(root, path)?;
                    path.to_owned()
                } else {
                    let ordinary = [
                        format!("{directory}/{name}.rs"),
                        format!("{directory}/{name}/main.rs"),
                    ];
                    one_source(root, &ordinary, "example/bench/test target")?
                };
                candidates.insert(name.to_owned(), path);
                if target
                    .get("harness")
                    .is_some_and(|value| value.as_bool().is_none())
                {
                    return Err(error("target harness must be a boolean"));
                }
                validate_required_features(target, &features)?;
            }
        }
    }
    Ok(())
}

fn validate_required_features(
    target: &toml::Table,
    features: &BTreeSet<String>,
) -> Result<(), SyncError> {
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
    Ok(())
}

fn one_source(root: &Path, paths: &[String], target: &str) -> Result<String, SyncError> {
    let mut found = Vec::new();
    for path in paths {
        if read_regular(&root.join(path))?.is_some() {
            require_source(root, path)?;
            found.push(path.clone());
        }
    }
    if found.len() != 1 {
        return Err(error(&format!(
            "{target} requires one unambiguous entry point"
        )));
    }
    Ok(found.remove(0))
}

fn insert_target(
    targets: &mut BTreeMap<String, String>,
    name: &str,
    path: &str,
) -> Result<(), SyncError> {
    if let Some(previous) = targets.get(name) {
        if previous != path {
            return Err(error("duplicate or ambiguous target name"));
        }
    } else {
        targets.insert(name.to_owned(), path.to_owned());
    }
    Ok(())
}

fn validate_tree(directory: &Path) -> Result<(), SyncError> {
    for path in directory_entries(directory)? {
        if path.is_dir() {
            validate_tree(&path)?;
        }
    }
    Ok(())
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !Path::new(path)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
}

fn is_rs_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "rs")
}

fn unsafe_target_name(name: &str) -> bool {
    name.contains(['/', '\\', ':'])
        || matches!(name, "." | "..")
        || name.chars().any(char::is_control)
}
