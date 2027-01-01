//! Explicit, offline compilation and the reusable review-directory trust boundary.
use super::{AgentSourcePlan, build_agent_source_plan};
use crate::FactoryConfig;
use crate::agent_catalog::{AgentModuleDefinition, AgentOwnedPath, AgentPathKind, agent_modules};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const RECORD: &str = "compiled-workflows.json";
const COMPILER: &str = "v1.4.8";
const ACTION_SHA: &str = "77d9990c6365a3aec005be071518ac236abafce5";
// Preserve the reviewed version comments and manifest.
// Resolve the tag only from the fixed local cache.
const OPTIONS: &[&str] = &["--no-check-update", "--strict", "--action-mode", "action"];
const LINT_OPTIONS: &[&str] = &[
    "-shellcheck=",
    "-pyflakes=",
    // Limit compatibility exceptions to the pinned compiler's concurrency, cache policy, and job context.
    "-ignore",
    r#"^unexpected key "queue" for "concurrency" section\. expected one of "cancel-in-progress", "group"$"#,
    "-ignore",
    r#"^property "workflow_(ref|sha)" is not defined in object type \{check_run_id: number; .*; status: string\}$"#,
    "-ignore",
    r#"^unexpected key "cache-mode" for "job" section\. expected one of "#,
];
const CACHE_PATH: &str = ".github/aw/actions-lock.json";
// Reviewed v1.4.8 actions. Never let a user cache select or resolve these refs.
const PINS: &[(&str, &str, &str)] = &[
    (
        "actions/checkout",
        "v7.0.1",
        "3d3c42e5aac5ba805825da76410c181273ba90b1",
    ),
    (
        "actions/download-artifact",
        "v8.0.2",
        "9000827ccba6bdab643e8b6fd33ac0654aef8333",
    ),
    (
        "actions/github-script",
        "v9.0.0",
        "3a2844b7e9c422d3c10d287c895573f7108da1b3",
    ),
    (
        "actions/setup-node",
        "v7.2.0",
        "8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce",
    ),
    (
        "actions/upload-artifact",
        "v7.0.2",
        "cf430e030ddbb5b0abf93d22962f4752f3646cd9",
    ),
    ("github/gh-aw-actions/setup", COMPILER, ACTION_SHA),
];

#[derive(Debug)]
pub struct CompileError(String);

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CompileError {}

/// Validated, independent bytes: consumers need not reopen the review directory.
#[derive(Debug, Eq, PartialEq)]
pub struct ValidatedCompiledInputs {
    pub outputs: Vec<CompiledAgentOutput>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct CompiledAgentOutput {
    pub ownership: AgentOwnedPath,
    pub contents: Vec<u8>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct CompilationRecord {
    format_version: u32,
    acme_version: String,
    config_sha256: String,
    assets: BTreeMap<String, String>,
    compiler_version: String,
    compiler_options: Vec<String>,
    action_cache_sha256: String,
    validator_options: Vec<String>,
    outputs: Vec<RecordedOutput>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordedOutput {
    module: String,
    path: String,
    sha256: String,
}

/// Compile bundled sources without running repository commands or accessing credentials.
///
/// The compiler, actionlint, and Git must already be installed. The destination must be
/// new or empty. I/O failures may leave incomplete output, never a completed record.
/// As with sync, callers must exclude concurrent filesystem writers.
pub fn compile_agent_workflows(
    config: &FactoryConfig,
    repository: &Path,
    destination: &Path,
) -> Result<ValidatedCompiledInputs, CompileError> {
    let plan = source_plan(config, repository)?;
    let destination = safe_absolute(destination)?;
    require_empty(&destination)?;
    let workspace = Workspace::new(repository, &destination)?;
    let root = workspace.0.join("repository");
    let home = workspace.0.join("home");
    create_directories(&root)?;
    create_directories(&home)?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let compiler = compiler_executable(&path)?;
    let actionlint = find_executable("actionlint", &path)
        .ok_or_else(|| error("compile requires already-installed actionlint on PATH; no tools are installed automatically"))?;
    let environment = Environment { path, home };
    let version = environment.run(&compiler, &["version"], &root)?;
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout).trim()
            != format!("gh aw version {}", plan.gh_aw_version)
    {
        return Err(error(format!(
            "compile requires gh-aw {}; installed compiler reported {:?}",
            plan.gh_aw_version,
            String::from_utf8_lossy(&version.stdout).trim()
        )));
    }
    require_actionlint(&environment, &actionlint, &root, &plan.actionlint_minimum)?;
    let git_marker = if plan.outputs.is_empty() {
        None
    } else {
        Some(environment.initialize_git(&root, &workspace.0.join("git"))?)
    };
    for output in &plan.outputs {
        write_new(&root.join(output.path), &output.contents)?;
    }
    write_new(&root.join(CACHE_PATH), &action_cache(&plan.gh_aw_version)?)?;
    let mut arguments = vec!["compile"];
    arguments.extend_from_slice(OPTIONS);
    arguments.extend(["--action-tag", &plan.gh_aw_version]);
    for output in &plan.outputs {
        if plan
            .ownership
            .iter()
            .any(|entry| entry.path == output.path && entry.kind == AgentPathKind::WorkflowSource)
        {
            arguments.push(output.path);
        }
    }
    if !plan.outputs.is_empty() {
        require_success(
            &environment.run(&compiler, &arguments, &root)?,
            "gh-aw compile",
        )?;
    }
    let mut expected = expected_paths(&plan);
    expected.insert(CACHE_PATH.to_owned());
    if git_marker.is_some() {
        expected.insert(".git".to_owned());
    }
    // gh-aw writes this infrastructure file; it is not part of module ownership.
    // Its bytes are compiler infrastructure, never handed off to a checkout.
    if root.join(".gitattributes").try_exists().map_err(io_error)? {
        expected.insert(".gitattributes".to_owned());
    }
    check_inventory(&root, &expected)?;
    let outputs = read_outputs(&plan, &root)?;
    let mut lint_arguments = LINT_OPTIONS.to_vec();
    lint_arguments.extend(
        plan.ownership
            .iter()
            .filter(|entry| entry.kind == AgentPathKind::CompilerOutput)
            .map(|entry| entry.path),
    );
    if lint_arguments.len() > LINT_OPTIONS.len() {
        require_success(
            &environment.run(&actionlint, &lint_arguments, &root)?,
            "actionlint",
        )?;
    }
    // Validators must not be able to mutate planned inputs after their initial read.
    check_inventory(&root, &expected)?;
    if read_outputs(&plan, &root)? != outputs {
        return Err(error("validation tools mutated compiled outputs"));
    }
    if let Some(marker) = git_marker {
        if read_regular(&root.join(".git"))? != marker {
            return Err(error("compilation tools mutated the private Git marker"));
        }
    }
    let record = make_record(config, &plan, &outputs, agent_modules())?;
    let record_bytes = json(&record)?;
    require_empty(&destination)?;
    create_directories(&destination)?;
    for output in &outputs {
        write_new(&destination.join(output.ownership.path), &output.contents)?;
    }
    check_inventory(&destination, &expected_paths(&plan))?;
    // Last write is the completion marker, only after the inventory is validated.
    write_new(&destination.join(RECORD), &record_bytes)?;
    validate_compiled_inputs(config, repository, &destination)
}

/// Reject stale, edited, extra or unsafe review inputs without invoking any tools.
///
/// Hashes detect mismatches, not authenticity. A directory is not a trusted
/// compiler attestation; a human still reviews the generated bytes.
pub fn validate_compiled_inputs(
    config: &FactoryConfig,
    repository: &Path,
    directory: &Path,
) -> Result<ValidatedCompiledInputs, CompileError> {
    validate_compiled_inputs_with_modules(config, repository, directory, agent_modules())
}

pub fn validate_compiled_inputs_with_modules(
    config: &FactoryConfig,
    repository: &Path,
    directory: &Path,
    agents: &[AgentModuleDefinition],
) -> Result<ValidatedCompiledInputs, CompileError> {
    let repository = safe_absolute(repository)?;
    check_directories(&repository)?;
    let plan =
        super::agent_sources::build_agent_source_plan_with_modules(config, &repository, agents)
            .map_err(|source| error(source.to_string()))?;
    let directory = safe_absolute(directory)?;
    let mut expected = expected_paths(&plan);
    expected.insert(RECORD.to_owned());
    check_inventory(&directory, &expected)?;
    let record: CompilationRecord = serde_json::from_slice(&read_regular(&directory.join(RECORD))?)
        .map_err(|source| error(format!("invalid {RECORD}: {source}")))?;
    let outputs = read_outputs(&plan, &directory)?;
    if record != make_record(config, &plan, &outputs, agents)? {
        return Err(error(
            "compiled inputs are stale, edited or incompatible; explicitly recompile approved config",
        ));
    }
    Ok(ValidatedCompiledInputs { outputs })
}

fn source_plan(config: &FactoryConfig, repository: &Path) -> Result<AgentSourcePlan, CompileError> {
    let repository = safe_absolute(repository)?;
    check_directories(&repository)?;
    build_agent_source_plan(config, repository).map_err(|source| error(source.to_string()))
}

fn make_record(
    config: &FactoryConfig,
    plan: &AgentSourcePlan,
    outputs: &[CompiledAgentOutput],
    agents: &[AgentModuleDefinition],
) -> Result<CompilationRecord, CompileError> {
    let mut assets = BTreeMap::new();
    // Include capability-provider manifests too: their dependency declarations
    // participate in validating the source plan even though M2 is not compiled.
    for module in crate::builtin_modules() {
        let manifest = module
            .manifest()
            .map_err(|source| error(source.to_string()))?;
        if manifest.name == "next_build" {
            continue;
        }
        if manifest.name == "spec-issues" && !config.modules.spec_issues.enabled() {
            continue;
        }
        if manifest.name == "agent_failure" && !config.modules.agent_failure.enabled() {
            continue;
        }
        if manifest.name == "review" && !config.modules.review.enabled() {
            continue;
        }
        if manifest.name == "release_intent"
            && !config
                .modules
                .release_intent
                .as_ref()
                .is_some_and(|module| module.enabled)
        {
            continue;
        }
        assets.insert(
            format!("module:{}", manifest.name),
            hash(module.manifest_toml.as_bytes()),
        );
        for asset in module.assets {
            if manifest.name == "review"
                && !super::module_asset_selected(config, &manifest.name, asset.output_path)
            {
                continue;
            }
            assets.insert(asset.output_path.to_owned(), hash(asset.contents));
            if asset.template() != asset.contents {
                assets.insert(
                    format!("template:{}", asset.output_path),
                    hash(asset.template()),
                );
            }
        }
    }
    for module in agents.iter().filter(|module| module.enabled(config)) {
        assets.insert(
            format!("module:{}", module.module.name()),
            hash(module.manifest_toml.as_bytes()),
        );
        for asset in module.assets {
            assets.insert(asset.output_path.to_owned(), hash(asset.contents));
        }
    }
    Ok(CompilationRecord {
        format_version: 2,
        acme_version: plan.acme_version.to_owned(),
        config_sha256: hash(&json(config)?),
        assets,
        compiler_version: plan.gh_aw_version.clone(),
        compiler_options: OPTIONS
            .iter()
            .map(|value| (*value).to_owned())
            .chain(["--action-tag".to_owned(), plan.gh_aw_version.clone()])
            .collect(),
        action_cache_sha256: hash(&action_cache(&plan.gh_aw_version)?),
        validator_options: LINT_OPTIONS
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        outputs: outputs
            .iter()
            .map(|output| RecordedOutput {
                module: output.ownership.module.name().to_owned(),
                path: output.ownership.path.to_owned(),
                sha256: hash(&output.contents),
            })
            .collect(),
    })
}

fn expected_paths(plan: &AgentSourcePlan) -> BTreeSet<String> {
    plan.ownership
        .iter()
        .map(|entry| entry.path.to_owned())
        .collect()
}

fn read_outputs(
    plan: &AgentSourcePlan,
    directory: &Path,
) -> Result<Vec<CompiledAgentOutput>, CompileError> {
    plan.ownership
        .iter()
        .map(|ownership| {
            let contents = read_regular(&directory.join(ownership.path))?;
            if contents.is_empty() {
                return Err(error(format!("empty compiled input: {}", ownership.path)));
            }
            if let Some(source) = plan
                .outputs
                .iter()
                .find(|source| source.path == ownership.path)
            {
                if contents != source.contents {
                    return Err(error(format!(
                        "mutated expected agent source: {}",
                        ownership.path
                    )));
                }
            }
            Ok(CompiledAgentOutput {
                ownership: *ownership,
                contents,
            })
        })
        .collect()
}

fn action_cache(compiler: &str) -> Result<Vec<u8>, CompileError> {
    let entries: BTreeMap<_, _> = PINS
        .iter()
        .map(|(repo, version, sha)| {
            let version = if *repo == "github/gh-aw-actions/setup" {
                compiler
            } else {
                version
            };
            (
                format!("{repo}@{version}"),
                serde_json::json!({"repo": repo, "version": version, "sha": sha}),
            )
        })
        .collect();
    json(&serde_json::json!({"entries": entries}))
}

struct Environment {
    path: OsString,
    home: PathBuf,
}

impl Environment {
    fn initialize_git(&self, root: &Path, directory: &Path) -> Result<Vec<u8>, CompileError> {
        let git = find_executable("git", &self.path)
            .ok_or_else(|| error("compile requires already-installed git on PATH"))?;
        // gh-aw reconciles failure-issue expiry only within a Git repository.
        // Keep Git metadata outside the reviewed output inventory.
        require_success(
            &self.run(
                &git,
                &[
                    "init",
                    "--quiet",
                    "--template=",
                    "--initial-branch=acme",
                    "--separate-git-dir",
                    directory
                        .to_str()
                        .ok_or_else(|| error("non-UTF-8 Git directory"))?,
                    ".",
                ],
                root,
            )?,
            "git init",
        )?;
        read_regular(&root.join(".git"))
    }

    fn run(&self, executable: &Path, args: &[&str], root: &Path) -> Result<Output, CompileError> {
        Command::new(executable)
            .args(args)
            .current_dir(root)
            .env_clear()
            .env("PATH", &self.path)
            .env("HOME", &self.home)
            .env("GH_CONFIG_DIR", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("XDG_CACHE_HOME", &self.home)
            .env("XDG_DATA_HOME", &self.home)
            .env("TMPDIR", &self.home)
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
            // gh-aw uses the GitHub API if a pin is missing from the cache.
            // Block unexpected HTTP(S) requests.
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("http_proxy", "http://127.0.0.1:9")
            .env("https_proxy", "http://127.0.0.1:9")
            .env("all_proxy", "http://127.0.0.1:9")
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .stdin(Stdio::null())
            .output()
            .map_err(|source| error(format!("cannot run {}: {source}", executable.display())))
    }
}

fn require_actionlint(
    environment: &Environment,
    executable: &Path,
    root: &Path,
    minimum: &semver::Version,
) -> Result<(), CompileError> {
    let version = environment.run(executable, &["-version"], root)?;
    if !version.status.success() || !supported_actionlint(&version.stdout, minimum) {
        return Err(error(format!(
            "compile requires native actionlint >={minimum} with a parseable stable version; no Docker fallback or installation is attempted",
        )));
    }
    Ok(())
}

fn supported_actionlint(bytes: &[u8], minimum: &semver::Version) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some(version) = text.split_whitespace().next() else {
        return false;
    };
    let Ok(version) = semver::Version::parse(version.strip_prefix('v').unwrap_or(version)) else {
        return false;
    };
    version.pre.is_empty() && version.build.is_empty() && version >= *minimum
}

fn compiler_executable(path: &std::ffi::OsStr) -> Result<PathBuf, CompileError> {
    if let Some(executable) = find_executable("gh-aw", path) {
        return Ok(executable);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(data) = data {
        let executable = data.join("gh/extensions/gh-aw/gh-aw");
        if executable.is_file() {
            return std::path::absolute(executable).map_err(io_error);
        }
    }
    Err(error(format!(
        "compile requires already-installed gh-aw {COMPILER} on PATH or in the standard gh extension directory; no installation is attempted"
    )))
}

fn find_executable(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
        .and_then(|candidate| std::path::absolute(candidate).ok())
}

fn require_success(output: &Output, tool: &str) -> Result<(), CompileError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(error(format!(
            "{tool} failed ({}):\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}

fn safe_absolute(path: &Path) -> Result<PathBuf, CompileError> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(error(
            "compile paths must not contain parent (..) components",
        ));
    }
    let path = std::path::absolute(path).map_err(io_error)?;
    let path = super::resolve_os_root_alias(&path);
    check_directories(&path)?;
    Ok(path)
}

fn check_directories(path: &Path) -> Result<(), CompileError> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => {}
            Ok(_) => {
                return Err(error(format!(
                    "not a real directory: {}",
                    ancestor.display()
                )));
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(io_error(source)),
        }
    }
    Ok(())
}

fn require_empty(path: &Path) -> Result<(), CompileError> {
    check_directories(path)?;
    match fs::read_dir(path) {
        Ok(mut entries) => {
            if entries.next().transpose().map_err(io_error)?.is_some() {
                return Err(error(format!(
                    "refusing nonempty compile destination: {}",
                    path.display()
                )));
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(io_error(source)),
    }
    Ok(())
}

fn create_directories(path: &Path) -> Result<(), CompileError> {
    check_directories(path)?;
    fs::create_dir_all(path).map_err(io_error)
}

fn read_regular(path: &Path) -> Result<Vec<u8>, CompileError> {
    check_directories(path.parent().ok_or_else(|| error("input has no parent"))?)?;
    let metadata = fs::symlink_metadata(path).map_err(io_error)?;
    if !metadata.file_type().is_file() {
        return Err(error(format!(
            "not a regular compiled input: {}",
            path.display()
        )));
    }
    fs::read(path).map_err(io_error)
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), CompileError> {
    create_directories(path.parent().ok_or_else(|| error("output has no parent"))?)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(io_error)
}

fn check_inventory(root: &Path, expected: &BTreeSet<String>) -> Result<(), CompileError> {
    fn visit(
        root: &Path,
        directory: &Path,
        expected: &BTreeSet<String>,
        found: &mut BTreeSet<String>,
    ) -> Result<(), CompileError> {
        for entry in fs::read_dir(directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|source| error(source.to_string()))?;
            let relative = relative
                .to_str()
                .ok_or_else(|| error("non-UTF-8 compiled path"))?;
            let kind = entry.file_type().map_err(io_error)?;
            if kind.is_dir() {
                if !expected
                    .iter()
                    .any(|file| file.starts_with(&format!("{relative}/")))
                {
                    return Err(error(format!("extra compiled directory: {relative}")));
                }
                visit(root, &path, expected, found)?;
            } else if kind.is_file() && expected.contains(relative) {
                found.insert(relative.to_owned());
            } else {
                return Err(error(format!(
                    "extra or nonregular compiled input: {relative}"
                )));
            }
        }
        Ok(())
    }
    check_directories(root)?;
    let mut found = BTreeSet::new();
    visit(root, root, expected, &mut found)?;
    if &found != expected {
        return Err(error("missing files in compiled inventory"));
    }
    Ok(())
}

struct Workspace(PathBuf);

impl Workspace {
    fn new(repository: &Path, destination: &Path) -> Result<Self, CompileError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temporary = std::env::temp_dir().canonicalize().map_err(io_error)?;
        let repository = safe_absolute(repository)?;
        if temporary.starts_with(&repository) || temporary.starts_with(destination) {
            return Err(error(
                "temporary directory must be outside the repository and review destination",
            ));
        }
        // gh-aw discovers Git roots by walking filesystem ancestors rather than
        // honoring Git's environment ceiling. An unrelated checkout around
        // TMPDIR would otherwise supply compiler settings/cache and receive
        // .gitattributes writes. Worktree marker files count too; do not read them.
        for ancestor in temporary.ancestors() {
            let marker = ancestor.join(".git");
            match fs::symlink_metadata(&marker) {
                Ok(_) => {
                    return Err(error(format!(
                        "temporary directory must not be inside any Git checkout: {}",
                        ancestor.display()
                    )));
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(io_error(source)),
            }
        }
        for _ in 0..100 {
            let path = temporary.join(format!(
                "acme-compile-private-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            // Cleanup owns this whole candidate. Never place caller-owned review
            // output inside it, even when that future path does not exist yet.
            if destination.starts_with(&path) || path.starts_with(destination) {
                continue;
            }
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(io_error(source)),
            }
        }
        Err(error("cannot allocate private compilation workspace"))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn json(value: &impl Serialize) -> Result<Vec<u8>, CompileError> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|source| error(source.to_string()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn error(message: impl Into<String>) -> CompileError {
    CompileError(message.into())
}

fn io_error(source: impl fmt::Display) -> CompileError {
    error(format!(
        "compile I/O failure: {source}; output may be incomplete"
    ))
}

#[cfg(test)]
mod module_tests;

#[cfg(test)]
mod tests {
    use super::supported_actionlint;

    #[test]
    fn review_capture_preserves_unselected_assets_and_excludes_on_demand_ruleset() {
        let source = format!(
            "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"owner/repo\"\n[acme.modules]\n",
            env!("CARGO_PKG_VERSION")
        );
        let config = crate::FactoryConfig::from_toml(&source).unwrap();
        let plan = super::AgentSourcePlan {
            acme_version: env!("CARGO_PKG_VERSION"),
            gh_aw_version: "1.4.8".into(),
            actionlint_minimum: semver::Version::new(1, 7, 12),
            modules: Vec::new(),
            failure_inventory: Vec::new(),
            outputs: Vec::new(),
            ownership: Vec::new(),
            runtime_tools: Vec::new(),
        };
        let baseline = super::make_record(&config, &plan, &[], &[]).unwrap();
        for settings in [
            "enabled = false",
            "enabled = false\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"",
        ] {
            let config = crate::FactoryConfig::from_toml(&format!(
                "{source}\n[acme.modules.review]\n{settings}\n"
            ))
            .unwrap();
            let record = super::make_record(&config, &plan, &[], &[]).unwrap();
            assert_eq!(record.assets, baseline.assets);
            assert!(!record.assets.contains_key("module:review"));
            assert!(
                !record
                    .assets
                    .contains_key(".github/rulesets/acme-review.json")
            );
        }
        for automatic in [false, true] {
            let config = crate::FactoryConfig::from_toml(&format!(
                "{source}\n[acme.modules.review]\nenabled = true\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\nautomatic = {automatic}\n"
            )).unwrap();
            let record = super::make_record(&config, &plan, &[], &[]).unwrap();
            assert!(record.assets.contains_key("module:review"));
            assert_eq!(
                record
                    .assets
                    .contains_key(".github/rulesets/acme-review.json"),
                automatic
            );
        }
    }

    #[test]
    fn actionlint_requires_a_parseable_stable_minimum_version() {
        let minimum = crate::agent_catalog::agent_modules()[0]
            .manifest()
            .unwrap()
            .dependencies["actionlint"]
            .clone();
        let at_minimum = format!("v{minimum}\n");
        let mut later = minimum.clone();
        later.patch += 1;
        let later = format!("v{later}\n");
        let earlier = (minimum.patch > 0).then(|| {
            format!(
                "v{}.{}.{}\n",
                minimum.major,
                minimum.minor,
                minimum.patch - 1
            )
        });
        for version in [&at_minimum, &later] {
            assert!(
                supported_actionlint(version.as_bytes(), &minimum),
                "{version:?}"
            );
        }
        for version in [
            "",
            "unknown",
            "v0.9.99\n",
            "vv1.7.12\n",
            "v1.7\n",
            "v1.7.12.1\n",
            "v1.7.12-beta\n",
            "v999999999999999999999.0.0\n",
        ] {
            assert!(
                !supported_actionlint(version.as_bytes(), &minimum),
                "{version:?}"
            );
        }
        if let Some(earlier) = earlier {
            assert!(!supported_actionlint(earlier.as_bytes(), &minimum));
        }
        assert!(!supported_actionlint(&[0xff], &minimum));
    }
}
