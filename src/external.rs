//! Verify external outputs without taking file ownership.
use crate::config::ReleaseImplementation;
use crate::render::{SyncError, check_directories, read_regular};
use crate::{FactoryConfig, release, trellis};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const RECORD: &str = "factory/external-files.json";

/// Run a module's fixed tool command.
pub trait ExternalToolRunner {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String>;

    fn run_output(
        &self,
        root: &Path,
        executable: &str,
        arguments: &[&str],
    ) -> Result<ToolOutput, String> {
        self.run(root, executable, arguments)
            .map(|stdout| ToolOutput {
                code: Some(0),
                stdout,
                stderr: Vec::new(),
            })
    }
}

pub struct ToolOutput {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub(crate) struct SystemTools;

impl ExternalToolRunner for SystemTools {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
        let output = self.run_output(root, executable, arguments)?;
        if output.code != Some(0) {
            return Err(format!(
                "{executable} {} failed: {}",
                arguments.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(output.stdout)
    }

    fn run_output(
        &self,
        root: &Path,
        executable: &str,
        arguments: &[&str],
    ) -> Result<ToolOutput, String> {
        let output = Command::new(executable)
            .args(arguments)
            .current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run {executable}: {error}"))?;
        Ok(ToolOutput {
            code: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

#[derive(Clone)]
pub(crate) struct ToolDefinition {
    pub module: &'static str,
    pub tool: &'static str,
    pub executable: &'static str,
    pub version: &'static str,
    pub generation_options: Vec<String>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    format_version: u32,
    tools: Vec<ToolRecord>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolRecord {
    module: String,
    tool: String,
    version: String,
    generation_options: Vec<String>,
    inputs: BTreeMap<String, Option<String>>,
    outputs: BTreeMap<String, String>,
}

pub(crate) struct PendingRecord {
    pub before: Option<Vec<u8>>,
    pub after: Vec<u8>,
}

pub(crate) fn sync_recovery(tool: &str) -> String {
    let executable = std::env::current_exe()
        .map_err(|error| error.to_string())
        .and_then(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| "Acme executable path is not UTF-8".to_owned())
        });
    match executable {
        Ok(path) => format!(
            "run `mise exec {tool} -- '{}' sync`",
            path.replace('\'', "'\\''")
        ),
        Err(error) => format!(
            "cannot print a recovery command: {error}; rerun the same Acme binary with {tool} installed"
        ),
    }
}

fn error(message: impl std::fmt::Display) -> SyncError {
    SyncError(format!(
        "{RECORD}: {message}; review external inputs, run `{}`, then {} with the qualified tool installed",
        release::generate(),
        sync_recovery(&format!("cargo-dist@{}", release::dist_version()))
    ))
}

fn selected(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<ToolDefinition>, SyncError> {
    if config.modules.release.enabled()
        && config.modules.release.implementation() == Some(ReleaseImplementation::CargoDist)
    {
        release::external_tool(config, &release::inferred_binary_sources(root)?, |path| {
            if let Some(bytes) = settings.get(path) {
                return Ok(Some(bytes.clone()));
            }
            read_regular(&root.join(path))
        })
        .map(Some)
    } else {
        Ok(None)
    }
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn file_hash(path: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.windows(2).any(|pair| pair == b"\r\n") {
        return Err(format!(
            "LF line endings required for {path}; set `text eol=lf` for snapshot paths in .gitattributes and convert existing CRLF files before sync"
        ));
    }
    Ok(hash(bytes))
}

pub(crate) fn snapshot(root: &Path, definition: &ToolDefinition) -> Result<Record, SyncError> {
    snapshot_from(definition, |path| read_regular(&root.join(path)))
}

pub(crate) fn snapshot_from(
    definition: &ToolDefinition,
    read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Record, SyncError> {
    snapshot_tools(std::slice::from_ref(definition), read, |message| {
        error(message)
    })
}

pub(crate) fn snapshot_tools(
    definitions: &[ToolDefinition],
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
    error: impl Fn(String) -> SyncError,
) -> Result<Record, SyncError> {
    Ok(Record {
        format_version: 1,
        tools: definitions
            .iter()
            .map(|definition| tool_snapshot(definition, &mut read, &error))
            .collect::<Result<_, _>>()?,
    })
}

fn tool_snapshot(
    definition: &ToolDefinition,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
    error: impl Fn(String) -> SyncError,
) -> Result<ToolRecord, SyncError> {
    let inputs = definition
        .inputs
        .iter()
        .map(|path| {
            Ok((
                path.clone(),
                read(path)?
                    .map(|bytes| file_hash(path, &bytes).map_err(&error))
                    .transpose()?,
            ))
        })
        .collect::<Result<_, SyncError>>()?;
    let outputs = definition
        .outputs
        .iter()
        .map(|path| {
            let bytes = read(path)?
                .filter(|bytes| !bytes.is_empty())
                .ok_or_else(|| error(format!("missing or empty external output: {path}")))?;
            Ok((path.clone(), file_hash(path, &bytes).map_err(&error)?))
        })
        .collect::<Result<_, SyncError>>()?;
    Ok(ToolRecord {
        module: definition.module.into(),
        tool: definition.tool.into(),
        version: definition.version.into(),
        generation_options: definition.generation_options.clone(),
        inputs,
        outputs,
    })
}

pub(crate) fn parse(bytes: &[u8], definition: &ToolDefinition) -> Result<Record, SyncError> {
    let record: Record = serde_json::from_slice(bytes)
        .map_err(|source| error(format!("invalid record: {source}")))?;
    if record.format_version != 1 || record.tools.len() != 1 {
        return Err(error("unsupported record format or tool inventory"));
    }
    let tool = &record.tools[0];
    let valid_hash = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    if tool.module != definition.module
        || tool.tool != definition.tool
        || tool.version.is_empty()
        || tool.version.chars().any(char::is_whitespace)
        || tool.generation_options != definition.generation_options
        || !tool
            .inputs
            .keys()
            .map(String::as_str)
            .eq(definition.inputs.iter().map(String::as_str))
        || !tool
            .outputs
            .keys()
            .map(String::as_str)
            .eq(definition.outputs.iter().map(String::as_str))
        || !tool
            .inputs
            .values()
            .flatten()
            .all(|value| valid_hash(value))
        || !tool.outputs.values().all(|value| valid_hash(value))
    {
        return Err(error(
            "invalid external tool identity, path inventory or hash",
        ));
    }
    Ok(record)
}

pub(crate) fn verify(config: &FactoryConfig, root: &Path) -> Result<(), SyncError> {
    let trellis = trellis::definitions(config);
    if !trellis.is_empty() {
        return trellis::verify(root, &trellis);
    }
    let Some(definition) = selected(config, root, &BTreeMap::new())? else {
        return Ok(());
    };
    let bytes =
        read_regular(&root.join(RECORD))?.ok_or_else(|| error("missing external baseline"))?;
    let record = parse(&bytes, &definition)?;
    if record != snapshot(root, &definition)? {
        return Err(error(
            "external tool identity, inputs or outputs differ from the baseline",
        ));
    }
    Ok(())
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(root: &Path) -> Result<Self, SyncError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::temp_dir().canonicalize().map_err(error)?;
        if parent.starts_with(root.canonicalize().map_err(error)?) {
            return Err(error("temporary directory must be outside the project"));
        }
        // dist resolves the workflow relative to an enclosing Git checkout.
        // Never validate another repository's workflow instead of our copy.
        for ancestor in parent.ancestors() {
            match fs::symlink_metadata(ancestor.join(".git")) {
                Ok(_) => return Err(error("temporary directory must be outside Git checkouts")),
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(error(source)),
            }
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        for _ in 0..100 {
            let path = parent.join(format!(
                "acme-dist-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(error(source)),
            }
        }
        Err(error("cannot allocate private cargo-dist workspace"))
    }

    fn write(&self, relative: &Path, bytes: &[u8]) -> Result<(), SyncError> {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("scratch file has a parent")).map_err(error)?;
        fs::write(path, bytes).map_err(error)
    }

    // Cargo metadata discovers targets by filename. It doesn't compile them;
    // leave source contents, unrelated files and the Git checkout behind.
    fn mirror_targets(&self, root: &Path) -> Result<(), SyncError> {
        let mut paths = vec![PathBuf::from("src/main.rs"), PathBuf::from("src/lib.rs")];
        let bin = root.join("src/bin");
        check_directories(&bin)?;
        if bin.is_dir() {
            for entry in fs::read_dir(&bin).map_err(error)? {
                let entry = entry.map_err(error)?;
                let path = Path::new("src/bin").join(entry.file_name());
                let kind = entry.file_type().map_err(error)?;
                if kind.is_symlink() {
                    return Err(error("symlink in src/bin"));
                }
                if kind.is_dir() {
                    paths.push(path.join("main.rs"));
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    paths.push(path);
                }
            }
        }
        for path in paths {
            match fs::symlink_metadata(root.join(&path)) {
                Ok(metadata) if metadata.is_file() => self.write(&path, &[])?,
                Ok(_) => return Err(error(format!("not a regular target: {}", path.display()))),
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(error(source)),
            }
        }
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse_previous(
    bytes: &[u8],
    definition: &ToolDefinition,
    library: bool,
) -> Result<(), SyncError> {
    if !library {
        parse(bytes, definition)?;
        return Ok(());
    }
    let record: Record = serde_json::from_slice(bytes).map_err(error)?;
    let tool = record
        .tools
        .first()
        .ok_or_else(|| error("missing tool inventory"))?;
    let options = &tool.generation_options;
    let prefix = definition.generation_options[4]
        .rsplit_once("-v")
        .expect("validated library tag")
        .0;
    if options.len() != 5
        || options[..4] != definition.generation_options[..4]
        || !options[4]
            .strip_prefix(prefix)
            .and_then(|suffix| suffix.strip_prefix("-v"))
            .is_some_and(|version| {
                semver::Version::parse(version)
                    .is_ok_and(|version| version.pre.is_empty() && version.build.is_empty())
            })
    {
        return Err(error("invalid previous library generation tag"));
    }
    let mut previous = definition.clone();
    previous.generation_options.clone_from(options);
    // Validate the old inventory without reading paths from the record.
    let publishers: Vec<_> = tool
        .inputs
        .keys()
        .filter(|path| !release::EXTERNAL_TOOL.inputs.contains(path))
        .collect();
    let [publisher] = publishers.as_slice() else {
        return Err(error("library record requires one publisher input"));
    };
    let stem = publisher
        .strip_prefix(".github/workflows/")
        .and_then(|path| path.strip_suffix(".yml"))
        .ok_or_else(|| error("invalid previous library publisher path"))?;
    let path = release::library_publisher_path(&format!("./{stem}"))?;
    if path != **publisher || tool.inputs.get(*publisher).is_none_or(Option::is_none) {
        return Err(error("invalid previous library publisher input"));
    }
    previous.inputs.clone_from(&release::EXTERNAL_TOOL.inputs);
    previous.inputs.push(path);
    previous.inputs.sort();
    parse(bytes, &previous)?;
    Ok(())
}

/// Check the tool version and its generated files. Do not write files.
pub(crate) fn run_checks(
    root: &Path,
    definition: &ToolDefinition,
    tools: &impl ExternalToolRunner,
) -> Result<(), String> {
    let version = tools.run(root, definition.executable, &["--version"])?;
    // Trellis adds its Git revision after the version.
    if !String::from_utf8_lossy(&version)
        .split_whitespace()
        .take(2)
        .eq([definition.tool, definition.version])
    {
        return Err(format!(
            "requires {} {}",
            definition.tool, definition.version
        ));
    }
    let mut arguments: Vec<_> = definition
        .generation_options
        .iter()
        .map(String::as_str)
        .collect();
    arguments.push("--check");
    tools.run(root, definition.executable, &arguments)?;
    Ok(())
}

/// Name the planned cargo-dist settings that the checkout does not have.
/// The generator needs them, but sync writes them only after its check passes.
fn missing_settings(root: &Path, settings: &BTreeMap<String, Vec<u8>>) -> String {
    let path = "dist-workspace.toml";
    let table = |bytes: &[u8]| -> Option<toml::Table> {
        let document: toml::Table = toml::from_str(std::str::from_utf8(bytes).ok()?).ok()?;
        document.get("dist")?.as_table().cloned()
    };
    let current = read_regular(&root.join(path)).ok().flatten();
    let (Some(planned), Some(current)) = (
        settings.get(path).and_then(|bytes| table(bytes)),
        current.and_then(|bytes| table(&bytes)),
    ) else {
        return String::new();
    };
    let missing: String = planned
        .iter()
        .filter(|(key, value)| current.get(*key) != Some(value))
        .fold(String::new(), |lines, (key, value)| {
            lines + key + " = " + &value.to_string() + "\n"
        });
    if missing.is_empty() {
        return missing;
    }
    format!(
        "\nSync wrote no files. Before you run the generator, set these values in the [dist] table of {path}:\n{missing}"
    )
}

pub(crate) fn prepare(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
    tools: &impl ExternalToolRunner,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<PendingRecord>, SyncError> {
    let trellis = trellis::definitions(config);
    if !check && !trellis.is_empty() {
        return trellis::prepare(root, &trellis, tools).map(Some);
    }
    if check {
        verify(config, root)?;
        return Ok(None);
    }
    let Some(definition) = selected(config, root, settings)? else {
        return Ok(None);
    };
    let before = read_regular(&root.join(RECORD))?;
    if let Some(bytes) = &before {
        parse_previous(
            bytes,
            &definition,
            definition
                .generation_options
                .iter()
                .any(|argument| argument == "--tag"),
        )?;
    }
    let planned = |path: &str| {
        settings.get(path).filter(|_| {
            definition.inputs.iter().any(|input| input == path)
                && Path::new(path).extension().is_some_and(|ext| ext == "toml")
        })
    };
    let scratch = definition
        .inputs
        .iter()
        .any(|path| planned(path).is_some())
        .then(|| Scratch::new(root))
        .transpose()?;
    // Capture the checkout and populate scratch from the same reads.
    // Use only validated definition paths, not paths from the record.
    let original = snapshot_from(&definition, |path| {
        let bytes = read_regular(&root.join(path))?;
        if let Some(scratch) = &scratch {
            if let Some(bytes) = &bytes {
                scratch.write(Path::new(path), planned(path).unwrap_or(bytes))?;
            } else if planned(path).is_some() {
                return Err(error(format!("missing planned input: {path}")));
            }
        }
        Ok(bytes)
    })?;
    let candidate;
    let (tool_root, captured) = if let Some(scratch) = &scratch {
        scratch.mirror_targets(root)?;
        candidate = snapshot(&scratch.0, &definition)?;
        (scratch.0.as_path(), &candidate)
    } else {
        (root, &original)
    };
    run_checks(tool_root, &definition, tools)
        .map_err(|failure| SyncError(error(failure).0 + &missing_settings(root, settings)))?;
    if *captured != snapshot(tool_root, &definition)?
        || (scratch.is_some() && original != snapshot(root, &definition)?)
    {
        return Err(error(
            "external inputs or outputs changed during validation",
        ));
    }
    let mut after = serde_json::to_vec_pretty(captured).map_err(error)?;
    after.push(b'\n');
    Ok(Some(PendingRecord { before, after }))
}
