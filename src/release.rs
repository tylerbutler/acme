//! Local, static release prerequisites. Never execute Cargo, Git or cargo-dist.
use crate::FactoryConfig;
use crate::config::{ReleaseDistConfig, ReleaseImplementation};
use crate::render::{SyncError, check_directories, read_regular};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};
use toml::Value;

fn error(message: &str) -> SyncError {
    SyncError(format!("release preflight: {message}"))
}

fn required(root: &Path, path: &str) -> Result<Vec<u8>, SyncError> {
    safe_path(path)?;
    read_regular(&root.join(path))?.ok_or_else(|| error(&format!("missing {path}")))
}

fn document(root: &Path, path: &str) -> Result<Value, SyncError> {
    let bytes = required(root, path)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| error(&format!("{path} must be UTF-8")))?;
    toml::from_str(text).map_err(|source| error(&format!("invalid {path}: {source}")))
}

fn safe_path(path: &str) -> Result<(), SyncError> {
    if path.is_empty()
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part.eq_ignore_ascii_case(".git"))
        || Path::new(path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(error("inputs require safe relative regular-file paths"));
    }
    Ok(())
}

fn stable_version(version: &str, components: usize) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == components
        && parts.iter().all(|part| {
            !part.is_empty()
                && (part.len() == 1 || !part.starts_with('0'))
                && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn strings<'a>(table: &'a toml::Table, key: &str) -> Result<Vec<&'a str>, SyncError> {
    table.get(key).map_or_else(
        || Ok(Vec::new()),
        |value| {
            value
                .as_array()
                .ok_or_else(|| error(&format!("{key} must be an array")))?
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .ok_or_else(|| error(&format!("{key} must contain strings")))
                })
                .collect()
        },
    )
}

pub fn preflight(config: &FactoryConfig, root: &Path) -> Result<(), SyncError> {
    if root.components().any(|part| part == Component::ParentDir) {
        return Err(error("root must not contain parent components"));
    }
    let root = std::path::absolute(root).map_err(|source| error(&source.to_string()))?;
    check_directories(&root)?;
    match config.modules.release.implementation {
        Some(ReleaseImplementation::RustCoordinated) => {
            return preflight_rust_coordinated(config, &root);
        }
        Some(ReleaseImplementation::TrellisHex) => {
            return preflight_trellis_hex(config, &root);
        }
        Some(ReleaseImplementation::CargoDist) | None => {}
    }
    let cargo = document(&root, "Cargo.toml")?;
    let package = cargo
        .get("package")
        .and_then(Value::as_table)
        .ok_or_else(|| error("requires one root Cargo package"))?;
    if cargo.get("workspace").is_some()
        || package.contains_key("workspace")
        || package
            .iter()
            .any(|(key, value)| key != "metadata" && value.get("workspace").is_some())
    {
        return Err(error("Cargo workspaces and inheritance are unsupported"));
    }
    let package_name = package
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| name(value))
        .ok_or_else(|| error("invalid package name"))?;
    let version = package
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| stable_version(value, 3))
        .ok_or_else(|| error("requires a literal stable package version"))?;
    validate_lock_and_toolchain(&root, package_name, version)?;
    validate_cargo_layout(&root, &cargo)?;
    validate_dist_profile(&cargo)?;
    let metadata = package.get("metadata").and_then(|value| value.get("dist"));
    let effective = match config.modules.release.dist_config {
        Some(ReleaseDistConfig::Generated) => {
            if metadata.is_some() {
                return Err(error(
                    "dist_config = \"generated\" forbids [package.metadata.dist] in Cargo.toml",
                ));
            }
            generated_dist_table(config)?
        }
        Some(ReleaseDistConfig::Existing) => existing_dist_table(&root, metadata)?,
        None => {
            return Err(error(
                "enabled release requires dist_config = \"generated\" or \"existing\"",
            ));
        }
    };
    let targets: Vec<_> = config
        .modules
        .release
        .effective_targets()
        .into_iter()
        .map(crate::config::ReleaseTarget::as_str)
        .collect();
    validate_dist(&effective, &targets)?;
    if package.get("publish") == Some(&Value::Boolean(false))
        && effective.get("dist").and_then(Value::as_bool) != Some(true)
    {
        return Err(error("publish=false requires cargo-dist dist = true"));
    }
    validate_binary(&root, &cargo, package, package_name, &effective)?;
    validate_includes(&root, package, &effective)?;
    if required(&root, "CHANGELOG.md")?.is_empty() {
        return Err(error("changelog must be nonempty"));
    }
    overlapping_publishers(&root)
}

fn preflight_rust_coordinated(config: &FactoryConfig, root: &Path) -> Result<(), SyncError> {
    let coordinated = config
        .modules
        .release
        .rust_coordinated
        .as_ref()
        .ok_or_else(|| error("rust_coordinated requires a rust_coordinated table"))?;
    let cargo = document(root, "Cargo.toml")?;
    let package = cargo
        .get("package")
        .and_then(Value::as_table)
        .ok_or_else(|| error("requires a root Cargo package"))?;
    let package_name = package
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| name(value))
        .ok_or_else(|| error("invalid package name"))?;
    let version = package
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| stable_version(value, 3))
        .ok_or_else(|| error("requires a literal stable package version"))?;
    validate_lock_and_toolchain(root, package_name, version)?;
    if let Some(dist_mode) = coordinated.cargo_dist {
        validate_dist_profile(&cargo)?;
        if dist_mode == ReleaseDistConfig::Existing
            && read_regular(&root.join("dist-workspace.toml"))?.is_none()
            && package
                .get("metadata")
                .and_then(|value| value.get("dist"))
                .is_none()
        {
            return Err(error(
                "cargo_dist = \"existing\" requires dist-workspace.toml or [package.metadata.dist]",
            ));
        }
    }
    if let Some(workflow) = coordinated.post_publish_workflow.as_deref() {
        let relative = workflow.trim_start_matches("./");
        required(root, relative)?;
    }
    if required(root, "CHANGELOG.md")?.is_empty() {
        return Err(error("changelog must be nonempty"));
    }
    Ok(())
}

fn preflight_trellis_hex(config: &FactoryConfig, root: &Path) -> Result<(), SyncError> {
    let hex = config
        .modules
        .release
        .trellis_hex
        .as_ref()
        .ok_or_else(|| error("trellis_hex requires a trellis_hex table"))?;
    let gleam = document(root, "gleam.toml")?;
    if !gleam
        .get("tools")
        .and_then(Value::as_table)
        .and_then(|tools| tools.get("trellis"))
        .is_some_and(Value::is_table)
    {
        return Err(error("gleam.toml requires a [tools.trellis] table"));
    }
    let mut mise_count = 0usize;
    let mut has_trellis = false;
    for path in [".mise.toml", "mise.toml"] {
        if read_regular(&root.join(path))?.is_some() {
            let mise = document(root, path)?;
            if mise
                .get("tools")
                .and_then(Value::as_table)
                .and_then(|tools| tools.get("trellis"))
                .and_then(Value::as_str)
                .is_some_and(|version| !version.trim().is_empty())
            {
                has_trellis = true;
            }
            mise_count += 1;
        }
    }
    if mise_count != 1 || !has_trellis {
        return Err(error(
            "trellis_hex requires exactly one root mise.toml or .mise.toml with pinned [tools].trellis",
        ));
    }
    if let Some(workflow) = hex.qualification_workflow.as_deref() {
        let relative = workflow.trim_start_matches("./");
        required(root, relative)?;
    }
    Ok(())
}

fn validate_dist_profile(cargo: &Value) -> Result<(), SyncError> {
    let profile = cargo
        .get("profile")
        .and_then(|value| value.get("dist"))
        .and_then(Value::as_table)
        .ok_or_else(|| error("Cargo.toml requires [profile.dist] with inherits = \"release\""))?;
    if profile.get("inherits").and_then(Value::as_str) != Some("release") {
        return Err(error(
            "Cargo.toml [profile.dist] requires inherits = \"release\"",
        ));
    }
    Ok(())
}

fn generated_dist_table(config: &FactoryConfig) -> Result<toml::Table, SyncError> {
    let plan = crate::render::build_render_plan(config)
        .map_err(|source| error(&format!("invalid release plan: {source}")))?;
    let output = plan
        .outputs
        .iter()
        .find(|output| output.path == "dist-workspace.toml")
        .ok_or_else(|| error("generated dist_config did not plan dist-workspace.toml"))?;
    let bytes = crate::render::render_planned_output(output, crate::presets::Preset::RustCli, None)
        .map_err(|source| error(&format!("cannot render dist-workspace.toml: {source}")))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| error("rendered dist-workspace.toml must be UTF-8"))?;
    let document: Value = toml::from_str(text)
        .map_err(|source| error(&format!("invalid rendered dist-workspace.toml: {source}")))?;
    document
        .get("dist")
        .and_then(Value::as_table)
        .cloned()
        .ok_or_else(|| error("rendered dist-workspace.toml requires a [dist] table"))
}

fn existing_dist_table(root: &Path, metadata: Option<&Value>) -> Result<toml::Table, SyncError> {
    let dist_document = read_regular(&root.join("dist-workspace.toml"))?;
    let dist_file = if dist_document.is_some() {
        Some(document(root, "dist-workspace.toml")?)
    } else {
        None
    };
    if let Some(workspace) = dist_file.as_ref().and_then(|value| value.get("workspace")) {
        if workspace.get("members") != Some(&Value::Array(vec![Value::String("cargo:.".into())])) {
            return Err(error("unsupported cargo-dist workspace members"));
        }
    }
    let dist = dist_file
        .as_ref()
        .and_then(|value| value.get("dist"))
        .or(metadata)
        .and_then(Value::as_table)
        .ok_or_else(|| error("requires project-owned cargo-dist configuration"))?;
    let mut effective = dist.clone();
    if dist_file.is_some() {
        if let Some(metadata) = metadata {
            for (key, value) in metadata
                .as_table()
                .ok_or_else(|| error("package.metadata.dist must be a table"))?
            {
                if !matches!(
                    key.as_str(),
                    "dist"
                        | "binaries"
                        | "include"
                        | "auto-includes"
                        | "features"
                        | "all-features"
                        | "default-features"
                        | "unix-archive"
                        | "windows-archive"
                ) {
                    return Err(error("unsupported package cargo-dist override"));
                }
                effective.insert(key.clone(), value.clone());
            }
        }
    }
    Ok(effective)
}

fn validate_lock_and_toolchain(
    root: &Path,
    package_name: &str,
    version: &str,
) -> Result<(), SyncError> {
    let lock = document(root, "Cargo.lock")?;
    let roots: Vec<_> = lock
        .get("package")
        .and_then(Value::as_array)
        .ok_or_else(|| error("Cargo.lock requires package records"))?
        .iter()
        .filter(|entry| {
            entry.get("name").and_then(Value::as_str) == Some(package_name)
                && entry.get("source").is_none()
        })
        .collect();
    if roots.len() != 1 || roots[0].get("version").and_then(Value::as_str) != Some(version) {
        return Err(error("lockfile root package version must agree"));
    }
    if !matches!(lock.get("version").and_then(Value::as_integer), Some(3 | 4)) {
        return Err(error("unsupported lockfile format"));
    }
    // Static presence is all a local deterministic check can establish about commitment.
    let toolchain = document(root, "rust-toolchain.toml")?;
    let channel = toolchain
        .get("toolchain")
        .and_then(|value| value.get("channel"))
        .and_then(Value::as_str)
        .ok_or_else(|| error("requires a concrete Rust toolchain"))?;
    if !(stable_version(channel, 2) || stable_version(channel, 3))
        || read_regular(&root.join("rust-toolchain"))?.is_some()
    {
        return Err(error("requires one concrete Rust toolchain pin"));
    }
    Ok(())
}

fn validate_cargo_layout(root: &Path, cargo: &Value) -> Result<(), SyncError> {
    crate::presets::validate_cargo_config(root).map_err(|source| error(&source.to_string()))?;
    if cargo.get("lib").is_some_and(|lib| {
        lib.get("proc-macro")
            .is_some_and(|value| value != &Value::Boolean(false))
            || lib.get("crate-type").is_some_and(|value| {
                !matches!(value.as_array().map(Vec::as_slice),
                    Some([Value::String(kind)]) if matches!(kind.as_str(), "lib" | "rlib"))
            })
    }) {
        return Err(error("only an ordinary companion library is supported"));
    }
    Ok(())
}

fn validate_dist(dist: &toml::Table, expected_targets: &[&str]) -> Result<(), SyncError> {
    if dist.get("cargo-dist-version").and_then(Value::as_str) != Some("0.32.0") {
        return Err(error("cargo-dist must be pinned to 0.32.0"));
    }
    if dist.get("auto-includes").and_then(Value::as_bool) != Some(false) {
        return Err(error(
            "auto-includes must be false; explicitly review regular included files",
        ));
    }
    if dist
        .get("checksum")
        .is_some_and(|value| value.as_str() != Some("sha256"))
    {
        return Err(error("requires SHA-256 checksum artifacts"));
    }
    if dist.keys().any(|key| {
        !matches!(
            key.as_str(),
            "cargo-dist-version"
                | "dist"
                | "targets"
                | "binaries"
                | "include"
                | "auto-includes"
                | "unix-archive"
                | "windows-archive"
                | "checksum"
                | "installers"
                | "source-tarball"
                | "github-attestations"
                | "tap"
                | "publish-jobs"
                | "ci"
                | "pr-run-mode"
                | "install-path"
                | "install-updater"
                | "features"
                | "all-features"
                | "default-features"
                | "msvc-crt-static"
                | "macos-sign"
                | "ssldotcom-windows-sign"
                | "build-command"
                | "build-setup"
                | "extra-artifacts"
        )
    }) {
        return Err(error(
            "unsupported cargo-dist setting; review compatibility before rendering",
        ));
    }
    for field in ["source-tarball", "github-attestations", "install-updater"] {
        if dist
            .get(field)
            .is_some_and(|value| value.as_bool().is_none())
        {
            return Err(error("cargo-dist toggles must be booleans"));
        }
    }
    let targets = strings(dist, "targets")?;
    if targets.len() != expected_targets.len()
        || targets.iter().copied().collect::<BTreeSet<_>>()
            != expected_targets.iter().copied().collect()
    {
        return Err(error(
            "cargo-dist targets must match the selected release targets",
        ));
    }
    for (field, expected) in [("unix-archive", ".tar.xz"), ("windows-archive", ".zip")] {
        if dist
            .get(field)
            .is_some_and(|value| value.as_str() != Some(expected))
        {
            return Err(error("unsupported archive formats"));
        }
    }
    validate_build_options(dist)
}

fn validate_build_options(dist: &toml::Table) -> Result<(), SyncError> {
    for (field, expected) in [
        ("default-features", true),
        ("all-features", false),
        ("msvc-crt-static", true),
        ("macos-sign", false),
        ("ssldotcom-windows-sign", false),
    ] {
        if dist
            .get(field)
            .is_some_and(|value| value.as_bool() != Some(expected))
        {
            return Err(error("custom features, runtime or signing are unsupported"));
        }
    }
    for field in [
        "features",
        "build-command",
        "build-setup",
        "extra-artifacts",
    ] {
        if dist
            .get(field)
            .is_some_and(|value| value.as_array().is_none_or(|array| !array.is_empty()))
        {
            return Err(error("custom build commands/features are unsupported"));
        }
    }
    if strings(dist, "installers")?
        .iter()
        .any(|value| !matches!(*value, "shell" | "powershell" | "homebrew"))
    {
        return Err(error("unsupported installers"));
    }
    if dist
        .get("dist")
        .is_some_and(|value| value.as_bool() != Some(true))
    {
        return Err(error(
            "package distribution must be explicitly enabled for publish=false",
        ));
    }
    Ok(())
}

fn validate_binary(
    root: &Path,
    cargo: &Value,
    package: &toml::Table,
    package_name: &str,
    dist: &toml::Table,
) -> Result<(), SyncError> {
    let mut binaries = BTreeMap::new();
    if package.get("autobins").and_then(Value::as_bool) != Some(false) {
        if read_regular(&root.join("src/main.rs"))?.is_some() {
            binaries.insert(package_name.to_owned(), "src/main.rs".to_owned());
        }
        let directory = root.join("src/bin");
        check_directories(&directory)?;
        if directory.is_dir() {
            for path in directory_entries(&directory)? {
                let metadata = std::fs::symlink_metadata(&path)
                    .map_err(|source| error(&source.to_string()))?;
                if metadata.is_symlink() {
                    return Err(error("symlink in binary target directory"));
                }
                if path.extension().is_some_and(|extension| extension == "rs") {
                    read_regular(&path)?;
                    let name = path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .ok_or_else(|| error("invalid binary name"))?;
                    binaries.insert(name.to_owned(), format!("src/bin/{name}.rs"));
                } else if metadata.is_dir() {
                    let name = path
                        .file_name()
                        .and_then(|value| value.to_str())
                        .ok_or_else(|| error("invalid binary name"))?;
                    if read_regular(&path.join("main.rs"))?.is_some() {
                        binaries.insert(name.to_owned(), format!("src/bin/{name}/main.rs"));
                    }
                }
            }
        }
    }
    if let Some(explicit) = cargo.get("bin") {
        for binary in explicit
            .as_array()
            .ok_or_else(|| error("bin must be an array"))?
        {
            let binary_name = binary
                .get("name")
                .and_then(Value::as_str)
                .filter(|value| name(value))
                .ok_or_else(|| error("invalid binary name"))?;
            if binary
                .get("required-features")
                .is_some_and(|value| value.as_array().is_none_or(|array| !array.is_empty()))
            {
                binaries.remove(binary_name);
                continue;
            }
            let path = binary.get("path").and_then(Value::as_str).map_or_else(
                || {
                    binaries
                        .get(binary_name)
                        .cloned()
                        .unwrap_or_else(|| format!("src/bin/{binary_name}.rs"))
                },
                str::to_owned,
            );
            binaries.insert(binary_name.to_owned(), path);
        }
    }
    let selected = selected_binary(dist)?;
    let path = binaries
        .get(selected)
        .ok_or_else(|| error("selected binary is missing or requires features"))?;
    let source = required(root, path)?;
    if Path::new(path)
        .extension()
        .is_none_or(|extension| extension != "rs")
        || std::str::from_utf8(&source).is_err()
        || source.iter().all(u8::is_ascii_whitespace)
    {
        return Err(error(
            "selected binary entry point must be nonempty UTF-8 Rust",
        ));
    }
    Ok(())
}

fn selected_binary(dist: &toml::Table) -> Result<&str, SyncError> {
    let selection = dist.get("binaries");
    let selected = match selection {
        Some(value) => {
            let map = value
                .as_table()
                .ok_or_else(|| error("binaries must be a per-target map"))?;
            let targets = strings(dist, "targets")?;
            if map.len() != targets.len() || targets.iter().any(|target| !map.contains_key(*target))
            {
                return Err(error(
                    "binaries must select the same binary for all selected targets",
                ));
            }
            let mut selected = None;
            for value in map.values() {
                match value.as_array().map(Vec::as_slice) {
                    Some([Value::String(binary)])
                        if name(binary) && selected.is_none_or(|previous| previous == binary) =>
                    {
                        selected = Some(binary.as_str());
                    }
                    _ => {
                        return Err(error(
                            "requires one identical selected release binary on all targets",
                        ));
                    }
                }
            }
            selected.ok_or_else(|| error("release targets must be nonempty"))?
        }
        None => {
            return Err(error(
                "requires one selected release binary in the cargo-dist per-target binaries map",
            ));
        }
    };
    Ok(selected)
}

fn validate_includes(
    root: &Path,
    package: &toml::Table,
    dist: &toml::Table,
) -> Result<(), SyncError> {
    let includes = strings(dist, "include")?;
    let binary = selected_binary(dist)?.to_ascii_lowercase();
    let mut basenames = BTreeSet::new();
    for path in &includes {
        let bytes = required(root, path)?;
        let basename = Path::new(path)
            .file_name()
            .ok_or_else(|| error("invalid include"))?;
        let lower = path.to_ascii_lowercase();
        let filename = basename.to_string_lossy().to_ascii_lowercase();
        if filename == binary
            || filename == format!("{binary}.exe")
            || ["secret", "credential", "token", "id_rsa", "id_ed25519"]
                .iter()
                .any(|marker| lower.contains(marker))
            || Path::new(path).extension().is_some_and(|extension| {
                matches!(
                    extension.to_str().map(str::to_ascii_lowercase).as_deref(),
                    Some("pem" | "key" | "p12" | "pfx")
                )
            })
        {
            return Err(error("unsafe or executable-colliding included file"));
        }
        if bytes.is_empty() || !basenames.insert(basename.to_ascii_lowercase()) {
            return Err(error("empty or colliding included files"));
        }
        if Path::new(path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("rs"))
            || path.starts_with("src/")
            || path.starts_with(".github/")
            || path.starts_with("target/")
            || path.split('/').any(|part| part.starts_with('.'))
        {
            return Err(error("unsafe source, token or intermediate include"));
        }
    }
    let mut licenses = Vec::new();
    if let Some(path) = package.get("license-file") {
        licenses.push(
            path.as_str()
                .ok_or_else(|| error("invalid license-file"))?
                .to_owned(),
        );
    }
    for path in directory_entries(root)? {
        let filename = path
            .file_name()
            .expect("directory entry has a name")
            .to_string_lossy()
            .into_owned();
        let lower = filename.to_ascii_lowercase();
        if lower.starts_with("license") || lower.starts_with("copying") {
            licenses.push(filename);
        }
    }
    if licenses.is_empty()
        || licenses
            .iter()
            .any(|license| !includes.contains(&license.as_str()))
    {
        return Err(error(
            "explicit include must list every project license file",
        ));
    }
    Ok(())
}

fn overlapping_publishers(root: &Path) -> Result<(), SyncError> {
    let directory = root.join(".github/workflows");
    check_directories(&directory)?;
    if !directory.is_dir() {
        return Ok(());
    }
    for path in directory_entries(&directory)? {
        if path
            .file_name()
            .is_some_and(|name| name == "acme-release.yml")
            || !path
                .extension()
                .is_some_and(|extension| extension == "yml" || extension == "yaml")
        {
            continue;
        }
        let bytes = read_regular(&path)?.ok_or_else(|| error("workflow disappeared"))?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| error("workflow must be UTF-8"))?
            .to_ascii_lowercase();
        if [
            "gh release create",
            "gh release upload",
            "softprops/action-gh-release",
            "ncipollo/release-action",
            "actions/create-release",
            "release-plz",
            "cargo dist host",
            "dist host",
            "cargo dist publish",
            "dist publish",
            "axodotdev/cargo-dist",
            "releases: write",
        ]
        .iter()
        .any(|marker| text.contains(marker))
        {
            return Err(error(&format!(
                "known overlapping publisher: {}; owner-reviewed handoff required",
                path.display()
            )));
        }
    }
    Ok(())
}

fn directory_entries(directory: &Path) -> Result<Vec<std::path::PathBuf>, SyncError> {
    let mut paths = std::fs::read_dir(directory)
        .map_err(|source| error(&source.to_string()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| error(&source.to_string()))?;
    paths.sort();
    Ok(paths)
}
