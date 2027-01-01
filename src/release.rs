//! Check local release inputs without running Cargo, Git or cargo-dist.
use crate::FactoryConfig;
use crate::config::{CiManagement, ReleaseDistConfig, ReleaseImplementation};
use crate::render::{SyncError, check_directories, read_regular};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};
use toml::Value;

const BUILD_WORKFLOW: &str = ".github/workflows/acme-release-build.yml";
const HOMEBREW_WORKFLOW: &str = ".github/workflows/acme-publish-homebrew.yml";
const HOMEBREW_JOB: &str = "./acme-publish-homebrew";
/// The cargo-dist settings that select project-owned custom jobs.
const CUSTOM_JOB_SETTINGS: [&str; 5] = [
    "plan-jobs",
    "global-artifacts-jobs",
    "host-jobs",
    "publish-jobs",
    "post-announce-jobs",
];
/// The cargo-dist local-artifacts job that the zigbuild macOS builder installs.
pub const ZIGBUILD_JOB: &str = "./acme-release-build";

pub fn dist_version() -> &'static str {
    crate::manifest::builtin_version("github-release-execution", "cargo-dist")
}

pub fn generate() -> &'static str {
    static COMMAND: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        format!(
            "mise exec cargo-dist@{} -- dist generate --mode ci",
            dist_version()
        )
    });
    &COMMAND
}

pub static EXTERNAL_TOOL: std::sync::LazyLock<crate::external::ToolDefinition> =
    std::sync::LazyLock::new(|| crate::external::ToolDefinition {
        module: "github-release-execution",
        tool: "cargo-dist",
        executable: "dist",
        version: dist_version(),
        generation_options: ["generate", "--mode", "ci"].map(str::to_owned).to_vec(),
        inputs: [
            ".cargo/config",
            ".cargo/config.toml",
            "Cargo.lock",
            "Cargo.toml",
            "dist-workspace.toml",
            "rust-toolchain.toml",
        ]
        .map(str::to_owned)
        .to_vec(),
        outputs: vec![".github/workflows/release.yml".into()],
    });

pub fn external_tool(
    _config: &FactoryConfig,
    binary_sources: &[String],
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<crate::external::ToolDefinition, SyncError> {
    let mut tool = EXTERNAL_TOOL.clone();
    let dist = read("dist-workspace.toml")?.ok_or_else(|| error("missing dist-workspace.toml"))?;
    let dist: Value = toml::from_str(
        std::str::from_utf8(&dist).map_err(|_| error("dist-workspace.toml must be UTF-8"))?,
    )
    .map_err(|_| error("invalid dist-workspace.toml"))?;
    let dist = dist
        .get("dist")
        .and_then(Value::as_table)
        .ok_or_else(|| error("missing dist table"))?;
    let cargo = read("Cargo.toml")?.ok_or_else(|| error("missing Cargo.toml"))?;
    let cargo: Value =
        toml::from_str(std::str::from_utf8(&cargo).map_err(|_| error("Cargo.toml must be UTF-8"))?)
            .map_err(|_| error("invalid Cargo.toml"))?;
    if uses_library_publisher(&cargo, dist, binary_sources, &mut read)? {
        let package = cargo
            .get("package")
            .and_then(Value::as_table)
            .ok_or_else(|| error("requires one root package"))?;
        let tag = package_tag(package, true)?;
        tool.generation_options.extend(["--tag".into(), tag]);
        tool.inputs.push(library_publisher(dist)?);
        tool.inputs.sort();
    }
    Ok(tool)
}

fn uses_library_publisher(
    cargo: &Value,
    dist: &toml::Table,
    binary_sources: &[String],
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<bool, SyncError> {
    if !dist
        .get("publish-jobs")
        .and_then(Value::as_array)
        .is_some_and(|jobs| {
            jobs.iter()
                .any(|job| job.as_str().is_some_and(|job| job.starts_with("./")))
        })
    {
        return Ok(false);
    }
    let package = cargo
        .get("package")
        .and_then(Value::as_table)
        .ok_or_else(|| error("requires one root package"))?;
    let has_library = cargo.get("lib").is_some()
        || package.get("autolib").and_then(Value::as_bool) != Some(false)
            && read("src/lib.rs")?.is_some();
    let mut has_binaries = cargo
        .get("bin")
        .is_some_and(|bins| bins.as_array().is_none_or(|bins| !bins.is_empty()))
        || package.get("autobins").and_then(Value::as_bool) != Some(false)
            && read("src/main.rs")?.is_some();
    if !has_binaries && package.get("autobins").and_then(Value::as_bool) != Some(false) {
        for path in binary_sources {
            if is_inferred_binary_source(path) && read(path)?.is_some() {
                has_binaries = true;
                break;
            }
        }
    }
    Ok(has_library && !has_binaries)
}

pub fn is_inferred_binary_source(path: &str) -> bool {
    let Some(path) = path.strip_prefix("src/bin/") else {
        return false;
    };
    match path.split('/').collect::<Vec<_>>().as_slice() {
        [name] => Path::new(name)
            .extension()
            .is_some_and(|extension| extension == "rs"),
        [name, "main.rs"] => !name.is_empty(),
        _ => false,
    }
}

pub fn inferred_binary_sources(root: &Path) -> Result<Vec<String>, SyncError> {
    let mut sources = Vec::new();
    for path in crate::presets::directory_entries(&root.join("src/bin"))? {
        let source = if path.is_dir() {
            path.join("main.rs")
        } else {
            path
        };
        let relative = source
            .strip_prefix(root)
            .ok()
            .and_then(|path| {
                path.iter()
                    .map(|part| part.to_str())
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| error("binary source paths must be relative UTF-8"))?
            .join("/");
        if is_inferred_binary_source(&relative) && read_regular(&source)?.is_some() {
            sources.push(relative);
        }
    }
    Ok(sources)
}

pub fn package_tag(package: &toml::Table, library: bool) -> Result<String, SyncError> {
    let version = package
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| stable_version(value, 3))
        .ok_or_else(|| error("requires stable package version"))?;
    if library {
        let name = package
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| name(value))
            .ok_or_else(|| error("invalid package name"))?;
        Ok(format!("{name}-v{version}"))
    } else {
        Ok(format!("v{version}"))
    }
}

/// Return the workflow path for each custom job in a binary release.
fn custom_job_paths(dist: &toml::Table, homebrew_app: bool) -> Result<Vec<String>, SyncError> {
    let mut paths = Vec::new();
    for key in CUSTOM_JOB_SETTINGS {
        for job in strings(dist, key)? {
            if job.starts_with("./") {
                if job == HOMEBREW_JOB && key == "publish-jobs" && homebrew_app {
                    paths.push(HOMEBREW_WORKFLOW.to_owned());
                } else {
                    paths.push(library_publisher_path(job)?);
                }
            }
        }
    }
    Ok(paths)
}

fn library_publisher(dist: &toml::Table) -> Result<String, SyncError> {
    let jobs = strings(dist, "publish-jobs")?;
    let [job] = jobs.as_slice() else {
        return Err(error("library requires one local publish-jobs entry"));
    };
    library_publisher_path(job)
}

pub fn library_publisher_path(job: &str) -> Result<String, SyncError> {
    let slug = job
        .strip_prefix("./")
        .filter(|slug| name(slug))
        .ok_or_else(|| error("custom job must be ./NAME with no extension or path"))?;
    if matches!(
        slug,
        "release"
            | "acme-release"
            | "acme-release-check"
            | "acme-release-build"
            | "acme-release-status"
            | "acme-publish-homebrew"
    ) {
        return Err(error("custom job conflicts with an integration workflow"));
    }
    Ok(format!(".github/workflows/{slug}.yml"))
}
fn error(message: &str) -> SyncError {
    SyncError(format!("release preflight: {message}"))
}

struct Inputs<'a> {
    root: &'a Path,
    settings: &'a BTreeMap<String, Vec<u8>>,
}

impl Inputs<'_> {
    fn read(&self, path: &str) -> Result<Option<Cow<'_, [u8]>>, SyncError> {
        crate::presets::read_with_settings(self.root, path, self.settings)
    }

    fn required(&self, path: &str) -> Result<Cow<'_, [u8]>, SyncError> {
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
        self.read(path)?
            .ok_or_else(|| error(&format!("missing {path}")))
    }

    fn document(&self, path: &str) -> Result<Value, SyncError> {
        let bytes = self.required(path)?;
        let text =
            std::str::from_utf8(&bytes).map_err(|_| error(&format!("{path} must be UTF-8")))?;
        toml::from_str(text).map_err(|source| error(&format!("invalid {path}: {source}")))
    }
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

#[derive(Debug)]
pub struct DistIntegration {
    pub source: String,
    pub version: String,
    pub targets: Vec<String>,
    pub tap: Option<String>,
    /// Local workflows that the generated workflow can call.
    pub called_workflows: Vec<String>,
}

pub fn effective_dist(config: &FactoryConfig, root: &Path) -> Result<DistIntegration, SyncError> {
    effective_dist_with_settings(config, root, &BTreeMap::new())
}

pub fn effective_dist_with_settings(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<DistIntegration, SyncError> {
    let inputs = Inputs { root, settings };
    let cargo = inputs.document("Cargo.toml")?;
    let metadata = cargo
        .get("package")
        .and_then(|value| value.get("metadata"))
        .and_then(|value| value.get("dist"));
    let (source, table) = existing_dist_table(&inputs, metadata)?;
    let library =
        uses_library_publisher(&cargo, &table, &inferred_binary_sources(root)?, |path| {
            read_regular(&root.join(path))
        })?;
    let homebrew_app = config.modules.release.homebrew_app().is_some();
    validate_homebrew_publisher(&table, library, homebrew_app)?;
    validate_dist(&table, library, config.modules.release.zigbuild_selected()).map_err(|failure| error(&format!(
        "{source}: {failure}; change this project-owned configuration, then run `{}` and review generated files", generate()
    )))?;
    let mut called_workflows = if library {
        vec![library_publisher(&table)?]
    } else {
        custom_job_paths(&table, homebrew_app)?
    };
    if config.modules.release.zigbuild_selected() {
        called_workflows.push(BUILD_WORKFLOW.into());
    }
    Ok(DistIntegration {
        source,
        version: dist_version().to_owned(),
        targets: strings(&table, "targets")?
            .into_iter()
            .map(str::to_owned)
            .collect(),
        tap: selected_tap(&table)?,
        called_workflows,
    })
}

pub fn preflight(config: &FactoryConfig, root: &Path) -> Result<(), SyncError> {
    preflight_with_settings(config, root, &BTreeMap::new())
}

pub fn preflight_with_settings(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), SyncError> {
    if root.components().any(|part| part == Component::ParentDir) {
        return Err(error("root must not contain parent components"));
    }
    let root = std::path::absolute(root).map_err(|source| error(&source.to_string()))?;
    check_directories(&root)?;
    let inputs = Inputs {
        root: &root,
        settings,
    };
    match config.modules.release.implementation() {
        Some(ReleaseImplementation::RustCoordinated) => {
            return preflight_rust_coordinated(config, &inputs);
        }
        Some(ReleaseImplementation::Trellis) => {
            return crate::release_intent::preflight_trellis(&root, settings)
                .map_err(|message| error(&message));
        }
        Some(ReleaseImplementation::CargoDist) | None => {}
    }
    let cargo = inputs.document("Cargo.toml")?;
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
    validate_lock_and_toolchain(&inputs, package_name, version)?;
    crate::presets::validate_cargo_config_with_settings(&root, settings)
        .map_err(|source| error(&source.to_string()))?;
    validate_dist_profile(&cargo)?;
    let metadata = package.get("metadata").and_then(|value| value.get("dist"));
    let (source, effective) = existing_dist_table(&inputs, metadata)?;
    let library = uses_library_publisher(
        &cargo,
        &effective,
        &inferred_binary_sources(&root)?,
        |path| read_regular(&root.join(path)),
    )?;
    let homebrew_app = config.modules.release.homebrew_app().is_some();
    validate_homebrew_publisher(&effective, library, homebrew_app)?;
    validate_dist(&effective, library, config.modules.release.zigbuild_selected()).map_err(|failure| error(&format!(
        "{source}: {failure}; change this project-owned configuration, then run `{}` and review generated files", generate()
    )))?;
    if library {
        crate::presets::preflight_library_with_settings(&root, settings)?;
        if !match package.get("publish") {
            None | Some(Value::Boolean(true)) => true,
            Some(Value::Array(registries)) => {
                registries.iter().all(Value::is_str)
                    && registries
                        .iter()
                        .any(|registry| registry.as_str() == Some("crates-io"))
            }
            _ => false,
        } {
            return Err(error(
                "library crates.io publication requires a publishable package",
            ));
        }
        if inputs
            .required(&library_publisher(&effective)?)?
            .iter()
            .all(u8::is_ascii_whitespace)
        {
            return Err(error("library publisher must be nonempty"));
        }
    } else {
        crate::presets::preflight_existing_cli_with_settings(&root, settings)?;
    }
    if package.get("publish") == Some(&Value::Boolean(false))
        && effective.get("dist").and_then(Value::as_bool) != Some(true)
    {
        return Err(error(&format!(
            "{source}: Cargo.toml publish=false requires cargo-dist dist = true; keep crate publication disabled"
        )));
    }
    finish_cargo_dist_preflight(&inputs, &root, &effective, library, homebrew_app)
}

fn finish_cargo_dist_preflight(
    inputs: &Inputs,
    root: &Path,
    effective: &toml::Table,
    library: bool,
    homebrew_app: bool,
) -> Result<(), SyncError> {
    if inputs.required("CHANGELOG.md")?.is_empty() {
        return Err(error("changelog must be nonempty"));
    }
    let custom_jobs = if library {
        Vec::new()
    } else {
        custom_job_paths(effective, homebrew_app)?
    };
    overlapping_publishers(root, &custom_jobs)?;
    Ok(())
}

fn preflight_rust_coordinated(
    config: &FactoryConfig,
    inputs: &Inputs<'_>,
) -> Result<(), SyncError> {
    let coordinated = config
        .modules
        .release
        .rust_coordinated()
        .ok_or_else(|| error("rust_coordinated requires a rust_coordinated table"))?;
    let cargo = inputs.document("Cargo.toml")?;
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
    validate_lock_and_toolchain(inputs, package_name, version)?;
    if let Some(dist_mode) = coordinated.cargo_dist {
        validate_dist_profile(&cargo)?;
        if dist_mode == ReleaseDistConfig::Existing && inputs.read("dist-workspace.toml")?.is_none()
        {
            return Err(error(
                "cargo_dist = \"existing\" requires dist-workspace.toml",
            ));
        }
    }
    if let Some(workflow) = coordinated.post_publish_workflow.as_deref() {
        inputs.required(workflow.trim_start_matches("./"))?;
    }
    if inputs.required("CHANGELOG.md")?.is_empty() {
        return Err(error("changelog must be nonempty"));
    }
    Ok(())
}

fn validate_dist_profile(cargo: &Value) -> Result<(), SyncError> {
    if cargo
        .get("profile")
        .and_then(|value| value.get("dist"))
        .and_then(|value| value.get("inherits"))
        .and_then(Value::as_str)
        != Some("release")
    {
        return Err(error(
            "Cargo.toml requires [profile.dist] with inherits = \"release\"; add this profile before setup",
        ));
    }
    Ok(())
}

pub fn missing_dist_workspace(has_metadata: bool) -> SyncError {
    error(if has_metadata {
        "cargo-dist requires dist-workspace.toml; move workspace settings out of Cargo.toml [package.metadata.dist] and keep only package overrides there"
    } else {
        "missing project-owned dist-workspace.toml; use acme init for an absent-config starter"
    })
}

fn existing_dist_table(
    inputs: &Inputs<'_>,
    metadata: Option<&Value>,
) -> Result<(String, toml::Table), SyncError> {
    let source = "dist-workspace.toml";
    if inputs.read(source)?.is_none() {
        return Err(missing_dist_workspace(metadata.is_some()));
    }
    let dist_file = inputs.document(source)?;
    if let Some(workspace) = dist_file.get("workspace") {
        if workspace.get("members") != Some(&Value::Array(vec![Value::String("cargo:.".into())])) {
            return Err(error(
                "dist-workspace.toml requires workspace members = [\"cargo:.\"]",
            ));
        }
    }
    let dist = dist_file
        .get("dist")
        .and_then(Value::as_table)
        .ok_or_else(|| {
            error(&format!(
                "{source}: missing [dist] table; configure cargo-dist {}",
                dist_version()
            ))
        })?;
    let mut effective = dist.clone();
    if let Some(metadata) = metadata {
        for (key, value) in metadata
            .as_table()
            .ok_or_else(|| error("Cargo.toml package.metadata.dist must be a table"))?
        {
            if matches!(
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
                effective.insert(key.clone(), value.clone());
            } else {
                return Err(error(&format!(
                    "Cargo.toml [package.metadata.dist]: {key} is not a supported package override; move workspace settings to dist-workspace.toml"
                )));
            }
        }
    }
    Ok((source.to_owned(), effective))
}

fn validate_lock_and_toolchain(
    inputs: &Inputs<'_>,
    package_name: &str,
    version: &str,
) -> Result<(), SyncError> {
    let lock = inputs.document("Cargo.lock")?;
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
    let toolchain = inputs.document("rust-toolchain.toml")?;
    let channel = toolchain
        .get("toolchain")
        .and_then(|value| value.get("channel"))
        .and_then(Value::as_str)
        .ok_or_else(|| error("requires a concrete Rust toolchain"))?;
    if !(stable_version(channel, 2) || stable_version(channel, 3))
        || inputs.read("rust-toolchain")?.is_some()
    {
        return Err(error("requires one concrete Rust toolchain pin"));
    }
    Ok(())
}

fn validate_homebrew_publisher(
    dist: &toml::Table,
    library: bool,
    homebrew_app: bool,
) -> Result<(), SyncError> {
    let jobs = strings(dist, "publish-jobs")?;
    let count = jobs.iter().filter(|job| **job == HOMEBREW_JOB).count();
    if homebrew_app {
        if library || count != 1 || jobs.contains(&"homebrew") {
            return Err(error(
                "github-app Homebrew publication requires a binary release, exactly one ./acme-publish-homebrew job and no built-in homebrew job",
            ));
        }
        selected_tap(dist)?;
    } else if count != 0 {
        return Err(error(
            "./acme-publish-homebrew requires homebrew_publisher = \"github-app\"",
        ));
    }
    Ok(())
}

fn selected_tap(dist: &toml::Table) -> Result<Option<String>, SyncError> {
    let installers = strings(dist, "installers")?;
    let jobs = strings(dist, "publish-jobs")?;
    if !jobs.contains(&"homebrew") && !jobs.contains(&HOMEBREW_JOB) {
        return Ok(None);
    }
    let tap = dist
        .get("tap")
        .and_then(Value::as_str)
        .filter(|tap| {
            let parts: Vec<_> = tap.split('/').collect();
            parts.len() == 2
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && *part != "."
                        && *part != ".."
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                })
        })
        .ok_or_else(|| error("Homebrew publication requires tap = \"OWNER/REPOSITORY\""))?;
    if !installers.contains(&"homebrew") {
        return Err(error(
            "Homebrew publish-jobs requires installers to include homebrew",
        ));
    }
    Ok(Some(tap.to_owned()))
}

fn validate_library_dist(dist: &toml::Table) -> Result<(), SyncError> {
    if dist.get("github-release").and_then(Value::as_str) != Some("announce")
        || dist.get("pr-run-mode").and_then(Value::as_str) != Some("skip")
        || !strings(dist, "installers")?.is_empty()
        || dist.get("tap").is_some()
    {
        return Err(error(
            "library requires github-release = announce, pr-run-mode = skip, no installers or tap",
        ));
    }
    library_publisher(dist)?;
    for key in [
        "plan-jobs",
        "build-local-jobs",
        "build-global-jobs",
        "host-jobs",
        "post-announce-jobs",
    ] {
        if !strings(dist, key)?.is_empty() {
            return Err(error("library supports only one custom publish job"));
        }
    }
    Ok(())
}

fn validate_zigbuild_hook(
    dist: &toml::Table,
    library: bool,
    zigbuild: bool,
) -> Result<(), SyncError> {
    let local = dist.get("build-local-artifacts").map(Value::as_bool);
    let jobs = strings(dist, "local-artifacts-jobs")?;
    if zigbuild {
        if library {
            return Err(error(
                "macos_builder = \"zigbuild\" requires a binary release, not a library",
            ));
        }
        if local != Some(Some(false)) || jobs != [ZIGBUILD_JOB] {
            return Err(error(&format!(
                "macos_builder = \"zigbuild\" requires build-local-artifacts = false and local-artifacts-jobs = [\"{ZIGBUILD_JOB}\"]"
            )));
        }
    } else if !matches!(local, None | Some(Some(true))) || !jobs.is_empty() {
        return Err(error(
            "build-local-artifacts and local-artifacts-jobs require macos_builder = \"zigbuild\"; remove them or select the zigbuild macOS builder",
        ));
    }
    Ok(())
}

fn validate_dist(dist: &toml::Table, library: bool, zigbuild: bool) -> Result<(), SyncError> {
    validate_zigbuild_hook(dist, library, zigbuild)?;
    validate_dist_settings(dist, library)
}

fn validate_dist_settings(dist: &toml::Table, library: bool) -> Result<(), SyncError> {
    if dist.get("cargo-dist-version").and_then(Value::as_str) != Some(dist_version()) {
        return Err(error(&format!(
            "cargo-dist must be pinned to {}",
            dist_version()
        )));
    }
    if dist.get("dispatch-releases").and_then(Value::as_bool) != Some(true) {
        return Err(error(
            "dispatch-releases = true is required for the exact-merge handoff",
        ));
    }
    let ci = dist.get("ci");
    if !(ci.and_then(Value::as_str) == Some("github")
        || ci
            .and_then(Value::as_array)
            .is_some_and(|values| values.iter().any(|value| value.as_str() == Some("github"))))
    {
        return Err(error("cargo-dist ci must select github"));
    }
    if library {
        validate_library_dist(dist)?;
    } else if dist
        .get("github-release")
        .is_some_and(|value| !matches!(value.as_str(), Some("host" | "auto")))
    {
        return Err(error(
            "github-release must be host or auto, not announce; GitHub downloads must precede tap publication",
        ));
    }
    if dist
        .get("create-release")
        .is_some_and(|value| value.as_bool() != Some(true))
        || dist.get("release-branch").is_some()
        || dist
            .get("tag-namespace")
            .is_some_and(|value| value.as_str() != Some(""))
    {
        return Err(error(
            "handoff requires cargo-dist release creation without release-branch or tag namespace",
        ));
    }
    let targets = strings(dist, "targets")?;
    let selected: BTreeSet<_> = targets.iter().copied().collect();
    if targets.is_empty()
        || selected.len() != targets.len()
        || targets.iter().any(|target| {
            serde_json::from_value::<crate::config::ReleaseTarget>(serde_json::Value::String(
                (*target).to_owned(),
            ))
            .is_err()
        })
    {
        return Err(error(
            "targets must be a nonempty unique selection of the five supported release triples",
        ));
    }
    selected_tap(dist)?;
    let pins = dist
        .get("github-action-commits")
        .and_then(Value::as_table)
        .ok_or_else(|| error("github-action-commits must pin all selected generated Actions"))?;
    let mut actions = vec![
        "actions/checkout",
        "actions/upload-artifact",
        "actions/download-artifact",
    ];
    if dist.get("cache-builds").and_then(Value::as_bool) != Some(false) {
        actions.push("swatinem/rust-cache");
    }
    if dist.get("github-attestations").and_then(Value::as_bool) == Some(true) {
        actions.push("actions/attest");
    }
    if strings(dist, "installers")?.contains(&"npm")
        || strings(dist, "publish-jobs")?.contains(&"npm")
    {
        actions.push("actions/setup-node");
    }
    for action in actions {
        if !pins
            .get(action)
            .and_then(Value::as_str)
            .is_some_and(|value| {
                let Some((sha, comment)) = value.split_once("# ratchet:") else {
                    return false;
                };
                let Some((comment_action, reference)) = comment.trim().split_once('@') else {
                    return false;
                };
                sha.trim().len() == 40
                    && sha.trim().bytes().all(|byte| byte.is_ascii_hexdigit())
                    && comment_action.eq_ignore_ascii_case(action)
                    && !reference.trim().is_empty()
            })
        {
            return Err(error(&format!(
                "github-action-commits requires a full SHA pin and ratchet comment for {action}"
            )));
        }
    }
    Ok(())
}

/// Check project files and return the references to check in generated CI.
pub fn ownership_handoff(
    config: &FactoryConfig,
    root: &Path,
) -> Result<Vec<&'static str>, SyncError> {
    let coordinated =
        config.modules.release.implementation() == Some(ReleaseImplementation::RustCoordinated);
    let mut owned_integration = BTreeSet::new();
    let mut managed_ci = false;
    if let Some(bytes) = read_regular(&root.join("factory/managed-files.json"))? {
        let record: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|source| error(&format!("malformed ownership record: {source}")))?;
        if let Some(entries) = record["entries"].as_array() {
            for entry in entries {
                let path = entry["path"].as_str().unwrap_or_default();
                if entry["module"] == "github-release-execution" {
                    owned_integration.insert(path.to_owned());
                }
                if entry["module"] == "ci"
                    && path == ".github/workflows/ci.yml"
                    && config.modules.ci.management() == CiManagement::Generated
                {
                    managed_ci = true;
                }
                if (!coordinated && path == "dist-workspace.toml")
                    || matches!(
                        path,
                        ".github/workflows/release.yml" | ".github/workflows/release.yaml"
                    )
                {
                    return Err(error(&format!(
                        "ownership handoff required: factory/managed-files.json owns project/cargo-dist-owned {path}; preserve its bytes and remove this ownership manually after owner review"
                    )));
                }
            }
        }
    }
    let cargo_dist = config.modules.release.enabled()
        && config.modules.release.implementation() == Some(ReleaseImplementation::CargoDist);
    let trellis = crate::trellis::selected(config, "github-release-execution");
    let owns_assets = config.modules.release.enabled() && !trellis;
    let mut removed_references = Vec::new();
    if !cargo_dist {
        if owned_integration.contains(".github/workflows/acme-release-check.yml") {
            removed_references.push("acme-release-check");
        }
        if owned_integration.contains(".github/workflows/acme-release-status.yml") {
            removed_references.push("acme-release-status");
        }
    }
    if !config.modules.release.zigbuild_selected()
        && owned_integration.contains(".github/workflows/acme-release-build.yml")
    {
        removed_references.push("acme-release-build");
    }
    // The cargo-dist workflows identify a provider change. The new helper has a different command interface.
    if (!owns_assets || !removed_references.is_empty())
        && owned_integration.contains(".github/acme/release.py")
    {
        removed_references.push(".github/acme/release.py");
    }
    if !owns_assets && owned_integration.contains(".github/workflows/acme-release.yml") {
        removed_references.push("acme-release");
    }
    if config.modules.release.homebrew_app().is_none()
        && owned_integration.contains(HOMEBREW_WORKFLOW)
    {
        removed_references.push("acme-publish-homebrew");
    }
    check_removed_release_references(root, &owned_integration, managed_ci, &removed_references)?;
    Ok(removed_references)
}

fn check_removed_release_references(
    root: &Path,
    owned_integration: &BTreeSet<String>,
    managed_ci: bool,
    removed_references: &[&str],
) -> Result<(), SyncError> {
    if removed_references.is_empty() {
        return Ok(());
    }
    let mut paths = vec![root.join("Cargo.toml"), root.join("dist-workspace.toml")];
    let workflows = root.join(".github/workflows");
    check_directories(&workflows)?;
    if workflows.is_dir() {
        for entry in std::fs::read_dir(&workflows).map_err(|source| error(&source.to_string()))? {
            let path = entry.map_err(|source| error(&source.to_string()))?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "yml" || extension == "yaml")
                && !path
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .is_some_and(|relative| {
                        owned_integration.contains(relative)
                            || (managed_ci && relative == ".github/workflows/ci.yml")
                    })
            {
                paths.push(path);
            }
        }
    }
    for path in paths {
        if let Some(bytes) = read_regular(&path)? {
            check_references(&path, &bytes, removed_references)?;
        }
    }
    Ok(())
}

pub fn check_references(path: &Path, bytes: &[u8], removed: &[&str]) -> Result<(), SyncError> {
    let text = std::str::from_utf8(bytes).map_err(|_| error("release references must be UTF-8"))?;
    if let Some(reference) = removed
        .iter()
        .copied()
        .find(|reference| text.contains(reference))
    {
        return Err(error(&format!(
            "{} references {reference}; owner-reviewed reference handoff required before changing release assets",
            path.display()
        )));
    }
    Ok(())
}

fn overlapping_publishers(root: &Path, custom_jobs: &[String]) -> Result<(), SyncError> {
    let directory = root.join(".github/workflows");
    check_directories(&directory)?;
    if !directory.is_dir() {
        return Ok(());
    }
    let mut paths = std::fs::read_dir(&directory)
        .map_err(|source| error(&source.to_string()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| error(&source.to_string()))?;
    paths.sort();
    for path in paths {
        if custom_jobs.iter().any(|job| path == root.join(job)) {
            continue;
        }
        if path.file_name().is_some_and(|name| {
            matches!(
                name.to_str(),
                Some(
                    "acme-release.yml"
                        | "acme-release-check.yml"
                        | "acme-release-build.yml"
                        | "acme-release-status.yml"
                        | "acme-publish-homebrew.yml"
                )
            )
        }) || !path
            .extension()
            .is_some_and(|extension| extension == "yml" || extension == "yaml")
        {
            continue;
        }
        let bytes = read_regular(&path)?.ok_or_else(|| error("workflow disappeared"))?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| error("workflow must be UTF-8"))?
            .to_ascii_lowercase();
        if path.file_name().is_some_and(|name| name == "release.yml")
            && text.starts_with("# this file was autogenerated by dist:")
        {
            continue;
        }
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
            "homebrew-tap",
            "brew publish",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigbuild_hook_settings_follow_the_macos_builder() {
        let table = |text: &str| -> toml::Table { toml::from_str(text).unwrap() };
        let hook = table(
            "build-local-artifacts = false\nlocal-artifacts-jobs = [\"./acme-release-build\"]",
        );
        validate_zigbuild_hook(&hook, false, true).unwrap();
        validate_zigbuild_hook(&table(""), false, false).unwrap();
        validate_zigbuild_hook(&table("build-local-artifacts = true"), false, false).unwrap();
        for (dist, library, zigbuild) in [
            ("", false, true),
            ("build-local-artifacts = false", false, true),
            (
                "build-local-artifacts = false\nlocal-artifacts-jobs = [\"./other\"]",
                false,
                true,
            ),
            (
                "build-local-artifacts = false\nlocal-artifacts-jobs = [\"./acme-release-build\"]",
                true,
                true,
            ),
            (
                "build-local-artifacts = false\nlocal-artifacts-jobs = [\"./acme-release-build\"]",
                false,
                false,
            ),
            (
                "local-artifacts-jobs = [\"./acme-release-build\"]",
                false,
                false,
            ),
        ] {
            assert!(
                validate_zigbuild_hook(&table(dist), library, zigbuild).is_err(),
                "{dist} library={library} zigbuild={zigbuild}"
            );
        }
    }

    #[test]
    fn external_definition_uses_captured_inferred_binary_inputs() {
        let config =
            FactoryConfig::from_toml(include_str!("../tests/fixtures/factory-v2-no-agents.toml"))
                .unwrap();
        for target in ["src/bin/tool.rs", "src/bin/tool/main.rs"] {
            let files = BTreeMap::from([
                (
                    "Cargo.toml",
                    b"[package]\nname = \"demo\"\nversion = \"1.2.3\"\n".to_vec(),
                ),
                ("src/lib.rs", b"pub fn answer() -> u32 { 42 }\n".to_vec()),
                (target, b"fn main() {}\n".to_vec()),
                (
                    "dist-workspace.toml",
                    b"[dist]\npublish-jobs = [\"./project-publisher\"]\n".to_vec(),
                ),
            ]);
            let sources = files
                .keys()
                .map(|path| (*path).to_owned())
                .collect::<Vec<_>>();
            let tool =
                external_tool(&config, &sources, |path| Ok(files.get(path).cloned())).unwrap();
            assert_eq!(tool.generation_options, ["generate", "--mode", "ci"]);
        }
    }
}
