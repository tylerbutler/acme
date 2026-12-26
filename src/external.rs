//! Verify external outputs without taking file ownership.
use crate::config::ReleaseImplementation;
use crate::render::{SyncError, check_directories, read_regular};
use crate::{FactoryConfig, release};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const RECORD: &str = "factory/external-files.json";

/// Run a module's fixed tool command without installing tools.
pub trait ExternalToolRunner {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String>;
}

pub(crate) struct SystemTools;

impl ExternalToolRunner for SystemTools {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
        let output = Command::new(executable)
            .args(arguments)
            .current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run {executable}: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "{executable} {} failed: {}",
                arguments.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(output.stdout)
    }
}

pub(crate) struct ToolDefinition {
    pub module: &'static str,
    pub tool: &'static str,
    pub executable: &'static str,
    pub version: &'static str,
    pub generation_options: &'static [&'static str],
    pub inputs: &'static [&'static str],
    pub outputs: &'static [&'static str],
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

fn error(message: impl std::fmt::Display) -> SyncError {
    SyncError(format!(
        "{RECORD}: {message}; review external inputs, run `{}`, then run `mise exec cargo-dist@{} -- acme sync` with the qualified tool installed",
        release::generate(),
        release::dist_version()
    ))
}

fn selected(config: &FactoryConfig) -> Option<&'static ToolDefinition> {
    (config.modules.release.enabled()
        && config.modules.release.implementation() == Some(ReleaseImplementation::CargoDist))
    .then_some(&*release::EXTERNAL_TOOL)
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn file_hash(path: &str, bytes: &[u8]) -> Result<String, SyncError> {
    if bytes.windows(2).any(|pair| pair == b"\r\n") {
        return Err(error(format!(
            "LF line endings required for {path}; set `text eol=lf` for snapshot paths in .gitattributes and convert existing CRLF files before sync"
        )));
    }
    Ok(hash(bytes))
}

pub(crate) fn snapshot(root: &Path, definition: &ToolDefinition) -> Result<Record, SyncError> {
    snapshot_from(definition, |path| read_regular(&root.join(path)))
}

pub(crate) fn snapshot_from(
    definition: &ToolDefinition,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Record, SyncError> {
    let inputs = definition
        .inputs
        .iter()
        .map(|path| {
            Ok((
                (*path).to_owned(),
                read(path)?
                    .map(|bytes| file_hash(path, &bytes))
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
            Ok(((*path).to_owned(), file_hash(path, &bytes)?))
        })
        .collect::<Result<_, SyncError>>()?;
    Ok(Record {
        format_version: 1,
        tools: vec![ToolRecord {
            module: definition.module.into(),
            tool: definition.tool.into(),
            version: definition.version.into(),
            generation_options: definition
                .generation_options
                .iter()
                .map(|option| (*option).to_owned())
                .collect(),
            inputs,
            outputs,
        }],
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
            .eq(definition.inputs.iter().copied())
        || !tool
            .outputs
            .keys()
            .map(String::as_str)
            .eq(definition.outputs.iter().copied())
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
    let Some(definition) = selected(config) else {
        return Ok(());
    };
    let bytes =
        read_regular(&root.join(RECORD))?.ok_or_else(|| error("missing external baseline"))?;
    let record = parse(&bytes, definition)?;
    if record != snapshot(root, definition)? {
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

pub(crate) fn prepare(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
    tools: &impl ExternalToolRunner,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<PendingRecord>, SyncError> {
    let Some(definition) = selected(config) else {
        return Ok(None);
    };
    if check {
        verify(config, root)?;
        return Ok(None);
    }
    let before = read_regular(&root.join(RECORD))?;
    if let Some(bytes) = &before {
        parse(bytes, definition)?;
    }
    let planned = |path: &str| {
        settings.get(path).filter(|_| {
            definition.inputs.contains(&path)
                && Path::new(path).extension().is_some_and(|ext| ext == "toml")
        })
    };
    let scratch = definition
        .inputs
        .iter()
        .any(|path| planned(path).is_some())
        .then(|| Scratch::new(root))
        .transpose()?;
    // Capture the checkout and populate scratch from the same reads. Only the
    // fixed inventory can become a destination, never a project-supplied path.
    let original = snapshot_from(definition, |path| {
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
        candidate = snapshot(&scratch.0, definition)?;
        (scratch.0.as_path(), &candidate)
    } else {
        (root, &original)
    };
    let version = tools
        .run(tool_root, definition.executable, &["--version"])
        .map_err(error)?;
    if String::from_utf8_lossy(&version).trim()
        != format!("{} {}", definition.tool, definition.version)
    {
        return Err(error(format!(
            "requires {} {}",
            definition.tool, definition.version
        )));
    }
    let mut arguments = definition.generation_options.to_vec();
    arguments.push("--check");
    tools
        .run(tool_root, definition.executable, &arguments)
        .map_err(error)?;
    if *captured != snapshot(tool_root, definition)?
        || (scratch.is_some() && original != snapshot(root, definition)?)
    {
        return Err(error(
            "external inputs or outputs changed during validation",
        ));
    }
    let mut after = serde_json::to_vec_pretty(captured).map_err(error)?;
    after.push(b'\n');
    Ok(Some(PendingRecord { before, after }))
}
