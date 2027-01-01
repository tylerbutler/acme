use super::{INTENT, RELEASE, definitions, error};
use crate::FactoryConfig;
use crate::external::{ExternalToolRunner, RECORD, ToolDefinition};
use crate::render::{ManagedRecovery, SyncError, SyncReport, read_regular, staged_replace};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const EXTRA: &str = "trellis";
const PATHS: [&str; 4] = [
    ".github/workflows/trellis-pr.yml",
    ".github/workflows/trellis-prepare.yml",
    ".github/workflows/trellis-publish.yml",
    ".github/workflows/trellis-release.yml",
];

type Files = BTreeMap<String, Option<Vec<u8>>>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    format_version: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    managed: Option<ManagedRecovery>,
    tools: Vec<Snapshot>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    module: String,
    tool: String,
    version: String,
    generation_options: Vec<String>,
    inputs: BTreeMap<String, Option<String>>,
    outputs: BTreeMap<String, String>,
}

impl Record {
    fn previous(bytes: &[u8]) -> Result<Option<Self>, SyncError> {
        let record: Self = serde_json::from_slice(bytes).map_err(error)?;
        if record.format_version == 1
            && !record.pending
            && record.tools.len() == 1
            && record.tools[0].module == RELEASE
            && record.tools[0].tool == "cargo-dist"
        {
            return Ok(None);
        }
        Self::parse(bytes).map(Some)
    }

    fn parse(bytes: &[u8]) -> Result<Self, SyncError> {
        let record: Self = serde_json::from_slice(bytes).map_err(error)?;
        let mut modules = BTreeSet::new();
        let mut paths = BTreeSet::new();
        if record.format_version != 1
            || record.tools.is_empty()
            || !record.pending && record.managed.is_some()
        {
            return Err(error("invalid Trellis record format or inventory"));
        }
        for tool in &record.tools {
            if !modules.insert(&tool.module)
                || tool.tool != "trellis"
                || semver::Version::parse(&tool.version).is_err()
                || tool.generation_options != ["ci", "generate"]
                || !tool.inputs.is_empty()
            {
                return Err(error("invalid Trellis tool record"));
            }
            let allowed = match tool.module.as_str() {
                INTENT => &PATHS[..2],
                RELEASE => &PATHS[2..3],
                EXTRA => &PATHS[..],
                _ => return Err(error("invalid Trellis module record")),
            };
            for (path, hash) in &tool.outputs {
                if !allowed.contains(&path.as_str())
                    || !paths.insert(path)
                    || hash.len() != 64
                    || !hash
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                {
                    return Err(error("invalid Trellis output path or hash"));
                }
            }
        }
        Ok(record)
    }

    pub(super) fn bytes(&self) -> Result<Vec<u8>, SyncError> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(error)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    fn baseline(&self, path: &str) -> Option<(&str, &str)> {
        self.tools.iter().find_map(|tool| {
            tool.outputs
                .get(path)
                .map(|hash| (tool.version.as_str(), hash.as_str()))
        })
    }
}

fn raw_hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn matches_legacy_history(
    root: &Path,
    path: &str,
    recorded: &str,
    normalized: &str,
    tools: &impl ExternalToolRunner,
) -> bool {
    let Ok(history) = tools.run(
        root,
        "git",
        &["log", "--format=%H", "--no-renames", "--", path],
    ) else {
        return false;
    };
    for revision in String::from_utf8_lossy(&history).lines() {
        if !matches!(revision.len(), 40 | 64)
            || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return false;
        }
        let object = format!("{revision}:{path}");
        let Ok(bytes) = tools.run(root, "git", &["show", "--no-textconv", &object]) else {
            continue;
        };
        if raw_hash(&bytes) == recorded {
            return hash(&bytes).is_ok_and(|hash| hash == normalized);
        }
    }
    false
}

fn hash(bytes: &[u8]) -> Result<String, SyncError> {
    let text = std::str::from_utf8(bytes).map_err(error)?;
    if text.contains('\r') {
        return Err(error(
            "LF line endings required for Trellis workflows; set `text eol=lf` for these paths in .gitattributes and convert existing carriage returns",
        ));
    }
    let mut normalized = String::new();
    for line in text.split_inclusive('\n') {
        if let Some((prefix, _)) = line.split_once("TRELLIS_VERSION:")
            && prefix.trim().is_empty()
        {
            normalized.push_str(prefix);
            normalized.push_str("TRELLIS_VERSION:\n");
            continue;
        }
        if let Some((prefix, reference)) = line.split_once("uses: ")
            && matches!(prefix.trim(), "" | "-")
            && let Some((action, _)) = reference.split_once('@')
        {
            normalized.push_str(prefix);
            normalized.push_str("uses: ");
            normalized.push_str(action);
            normalized.push_str("@\n");
            continue;
        }
        normalized.push_str(line);
    }
    Ok(raw_hash(normalized.as_bytes()))
}

pub(super) fn capture(root: &Path) -> Result<Files, SyncError> {
    PATHS
        .iter()
        .map(|path| {
            let bytes = read_regular(&root.join(path))?;
            if let Some(bytes) = &bytes {
                hash(bytes)?;
            }
            Ok(((*path).into(), bytes))
        })
        .collect()
}

pub(super) fn recorded_paths(root: &Path) -> Result<BTreeSet<String>, SyncError> {
    let bytes = read_regular(&root.join(RECORD))?.ok_or_else(|| error("missing record"))?;
    Ok(Record::parse(&bytes)?
        .tools
        .into_iter()
        .flat_map(|tool| tool.outputs.into_keys())
        .collect())
}

pub(super) fn pending_managed(root: &Path) -> Result<Option<ManagedRecovery>, SyncError> {
    Ok(read_regular(&root.join(RECORD))?
        .as_deref()
        .map(Record::previous)
        .transpose()?
        .flatten()
        .and_then(|record| record.managed))
}

pub(super) fn record(
    definitions: &[ToolDefinition],
    files: &Files,
    pending: bool,
) -> Result<Record, SyncError> {
    let mut tools = Vec::new();
    let mut remaining = files.clone();
    for definition in definitions {
        let mut outputs = BTreeMap::new();
        for path in &definition.outputs {
            if let Some(Some(bytes)) = remaining.remove(path) {
                if !pending && bytes.is_empty() {
                    return Err(error(format!("empty generated workflow: {path}")));
                }
                outputs.insert(path.clone(), hash(&bytes)?);
            } else if !pending {
                return Err(error(format!("missing generated workflow: {path}")));
            }
        }
        tools.push(Snapshot {
            module: definition.module.into(),
            tool: "trellis".into(),
            version: definition.version.into(),
            generation_options: definition.generation_options.clone(),
            inputs: BTreeMap::new(),
            outputs,
        });
    }
    let outputs = remaining
        .into_iter()
        .filter_map(|(path, bytes)| bytes.map(|bytes| (path, bytes)))
        .map(|(path, bytes)| Ok((path, hash(&bytes)?)))
        .collect::<Result<BTreeMap<_, _>, SyncError>>()?;
    if !outputs.is_empty() {
        tools.push(Snapshot {
            module: EXTRA.into(),
            tool: "trellis".into(),
            version: definitions[0].version.into(),
            generation_options: vec!["ci".into(), "generate".into()],
            inputs: BTreeMap::new(),
            outputs,
        });
    }
    Ok(Record {
        format_version: 1,
        pending,
        managed: None,
        tools,
    })
}

pub(super) fn verify(root: &Path, definitions: &[ToolDefinition]) -> Result<(), SyncError> {
    let bytes = read_regular(&root.join(RECORD))?.ok_or_else(|| error("missing record"))?;
    let previous = Record::parse(&bytes)?;
    if previous.pending
        || previous
            .tools
            .iter()
            .any(|tool| tool.version != definitions[0].version)
    {
        return Err(error("pending Trellis update or outdated recorded version"));
    }
    let files = capture(root)?;
    let current = record(definitions, &files, false)?;
    if previous.tools.len() != current.tools.len() {
        return Err(error(
            "the generated workflow inventory differs from the record",
        ));
    }
    for tool in &current.tools {
        let Some(old) = previous.tools.iter().find(|old| old.module == tool.module) else {
            return Err(error(
                "the generated workflow modules differ from the record",
            ));
        };
        if old.outputs.len() != tool.outputs.len() {
            return Err(error(
                "the generated workflow inventory differs from the record",
            ));
        }
        for (path, normalized) in &tool.outputs {
            let raw = raw_hash(files[path].as_ref().expect("recorded file exists"));
            if old
                .outputs
                .get(path)
                .is_none_or(|old| old != normalized && *old != raw)
            {
                return Err(error(format!(
                    "generated workflow differs from the record: {path}"
                )));
            }
        }
    }
    Ok(())
}

fn validate_selection(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeSet<String>, SyncError> {
    let bytes = match settings.get("gleam.toml") {
        Some(bytes) => bytes.clone(),
        None => {
            read_regular(&root.join("gleam.toml"))?.ok_or_else(|| error("missing gleam.toml"))?
        }
    };
    let gleam: toml::Value =
        toml::from_str(std::str::from_utf8(&bytes).map_err(error)?).map_err(error)?;
    let workflows = gleam
        .get("tools")
        .and_then(|value| value.get("trellis"))
        .and_then(|value| value.get("ci"))
        .and_then(|value| value.get("workflows"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| error("gleam.toml must select [tools.trellis.ci] workflows"))?;
    let has = |name| workflows.iter().any(|value| value.as_str() == Some(name));
    if super::selected(config, INTENT) && !(has("pr") && (has("prepare") || has("release")))
        || super::selected(config, RELEASE) && !(has("publish") || has("release"))
    {
        return Err(error(
            "gleam.toml does not select each enabled module's workflows",
        ));
    }
    Ok([
        (PATHS[0], has("pr")),
        (PATHS[1], has("prepare") || has("release")),
        (PATHS[2], has("publish") || has("release")),
    ]
    .into_iter()
    .filter_map(|(path, selected)| selected.then_some(path.to_owned()))
    .collect())
}

fn protect_generator_targets(root: &Path, files: &Files) -> Result<(), SyncError> {
    for (path, bytes) in files {
        let Some(bytes) = bytes else { continue };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if root.join(path).metadata().map_err(error)?.nlink() > 1 {
                return Err(error(format!("hard-linked Trellis workflow: {path}")));
            }
        }
        let mut actions = BTreeMap::new();
        for line in std::str::from_utf8(bytes).map_err(error)?.lines() {
            let Some((prefix, reference)) = line.split_once("uses: ") else {
                continue;
            };
            if !matches!(prefix.trim(), "" | "-") {
                continue;
            }
            let Some((action, pin)) = reference.split_once('@') else {
                continue;
            };
            if actions.insert(action, pin).is_some_and(|old| old != pin) {
                return Err(error(format!("divergent action pins in {path}: {action}")));
            }
        }
    }
    Ok(())
}

fn run(
    root: &Path,
    version: &str,
    check: bool,
    tools: &impl ExternalToolRunner,
) -> Result<BTreeSet<String>, SyncError> {
    let tool = format!("github:tylerbutler/trellis@{version}");
    let mut arguments = vec!["exec", &tool, "--", "trellis", "ci", "generate"];
    if check {
        arguments.push("--check");
    }
    let output = tools.run_output(root, "mise", &arguments).map_err(error)?;
    match output.code {
        Some(0) => Ok(BTreeSet::new()),
        Some(1) if check => {
            let mut drift = BTreeSet::new();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let Some((path, problem)) = line.split_once(": ") else {
                    return Err(error(format!("unexpected Trellis check output: {line}")));
                };
                if !PATHS.contains(&path)
                    || !matches!(
                        problem,
                        "missing"
                            | "out of date"
                            | "not generated by trellis"
                            | "no longer configured"
                    )
                {
                    return Err(error(format!("unexpected Trellis check output: {line}")));
                }
                drift.insert(path.into());
            }
            if !drift.is_empty() && !String::from_utf8_lossy(&output.stderr).contains("mise ERROR")
            {
                return Ok(drift);
            }
            Err(error(format!(
                "Trellis check failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )))
        }
        _ => Err(error(format!(
            "mise exec {tool} -- trellis ci generate failed (exit {:?}): {}{}",
            output.code,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))),
    }
}

fn check_version(
    root: &Path,
    version: &str,
    tools: &impl ExternalToolRunner,
) -> Result<(), SyncError> {
    let tool = format!("github:tylerbutler/trellis@{version}");
    let output = tools
        .run_output(root, "mise", &["exec", &tool, "--", "trellis", "--version"])
        .map_err(error)?;
    if output.code != Some(0) {
        return Err(error(format!(
            "cannot run required Trellis: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    if !String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .take(2)
        .eq(["trellis", version])
    {
        return Err(error(format!("requires trellis {version}")));
    }
    Ok(())
}

pub struct Generation {
    definitions: Vec<ToolDefinition>,
    before: Option<Vec<u8>>,
    files: Files,
    pending: Vec<u8>,
    clean: bool,
}

impl Generation {
    pub(crate) fn prepare(
        config: &FactoryConfig,
        root: &Path,
        settings: &BTreeMap<String, Vec<u8>>,
        tools: &impl ExternalToolRunner,
    ) -> Result<Self, SyncError> {
        let selected = validate_selection(config, root, settings)?;
        if let Some(planned) = settings.get("gleam.toml")
            && read_regular(&root.join("gleam.toml"))?.as_ref() != Some(planned)
        {
            return Err(error(
                "cannot validate planned gleam.toml changes with Trellis; manage and review those settings separately",
            ));
        }
        let definitions = definitions(config);
        let before = read_regular(&root.join(RECORD))?;
        let previous = before
            .as_deref()
            .map(Record::previous)
            .transpose()?
            .flatten();
        let files = capture(root)?;
        protect_generator_targets(root, &files)?;
        let repository = tools
            .run(root, "git", &["rev-parse", "--show-toplevel"])
            .map_err(error)?;
        let repository = std::str::from_utf8(&repository).map_err(error)?;
        if Path::new(repository.trim_end_matches(['\r', '\n']))
            .canonicalize()
            .map_err(error)?
            != root.canonicalize().map_err(error)?
        {
            return Err(error("Trellis generation requires the Git repository root"));
        }
        check_version(root, definitions[0].version, tools)?;
        let required = run(root, definitions[0].version, true, tools)?;
        let mut checks = BTreeMap::new();
        for (path, bytes) in &files {
            let Some(bytes) = bytes else { continue };
            let baseline = previous.as_ref().and_then(|record| record.baseline(path));
            let normalized = hash(bytes)?;
            if baseline.is_some_and(|(_, old)| old == normalized || old == raw_hash(bytes)) {
                continue;
            }
            if baseline
                .is_some_and(|(_, old)| matches_legacy_history(root, path, old, &normalized, tools))
            {
                continue;
            }
            if baseline.is_some() && !selected.contains(path) {
                return Err(error(format!(
                    "possible manual edit to unselected workflow: {path}"
                )));
            }
            if !required.contains(path) {
                continue;
            }
            if let Some((version, _)) = baseline {
                if !checks.contains_key(version) {
                    if version != definitions[0].version {
                        check_version(root, version, tools)?;
                    }
                    checks.insert(version, run(root, version, true, tools)?);
                }
                if !checks[version].contains(path) {
                    continue;
                }
            }
            return Err(error(format!(
                "possible manual edit to {path}; no matching recorded baseline or hash-matched Git history validates the changed bytes; a settings change and an edit cannot always be distinguished; move the edit into [tools.trellis.ci] or run the printed generation command"
            )));
        }
        if files != capture(root)? || before != read_regular(&root.join(RECORD))? {
            return Err(error("Trellis files changed during preflight"));
        }
        let clean = required.is_empty()
            && verify(root, &definitions).is_ok()
            && record(&definitions, &files, false).is_ok_and(|record| {
                record
                    .bytes()
                    .is_ok_and(|bytes| before.as_ref() == Some(&bytes))
            });
        let pending = record(&definitions, &files, true)?.bytes()?;
        Ok(Self {
            definitions,
            before,
            files,
            pending,
            clean,
        })
    }

    pub(crate) const fn is_clean(&self) -> bool {
        self.clean
    }

    pub(crate) fn save_pending(
        &mut self,
        root: &Path,
        managed: ManagedRecovery,
    ) -> Result<(), SyncError> {
        if self.files != capture(root)? || self.before != read_regular(&root.join(RECORD))? {
            return Err(error(
                "Trellis files changed before saving the pending record",
            ));
        }
        let mut record = Record::parse(&self.pending)?;
        record.managed = Some(managed);
        self.pending = record.bytes()?;
        staged_replace(&root.join(RECORD), &self.pending)
    }

    pub(crate) fn finish(
        &self,
        root: &Path,
        tools: &impl ExternalToolRunner,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let version = self.definitions[0].version;
        check_version(root, version, tools)?;
        if !run(root, version, true, tools)?.is_empty() {
            let stage = super::staging::Stage::new(root, tools)?;
            run(stage.root(), version, false, tools)?;
            if !run(stage.root(), version, true, tools)?.is_empty() {
                return Err(error("Trellis workflows still differ after generation"));
            }
            let generated = capture(stage.root())?;
            record(&self.definitions, &generated, false)?;
            if self.files != capture(root)?
                || read_regular(&root.join(RECORD))?.as_ref() != Some(&self.pending)
            {
                return Err(error("Trellis files changed during staged generation"));
            }
            for (path, bytes) in generated {
                if bytes == self.files[&path] {
                    continue;
                }
                if let Some(bytes) = bytes {
                    staged_replace(&root.join(path), &bytes)?;
                } else {
                    std::fs::remove_file(root.join(path)).map_err(error)?;
                }
            }
        }
        let files = capture(root)?;
        let after = record(&self.definitions, &files, false)?.bytes()?;
        if read_regular(&root.join(RECORD))?.as_ref() != Some(&self.pending) {
            return Err(error("pending Trellis record changed during generation"));
        }
        staged_replace(&root.join(RECORD), &after)?;
        if self.before.as_ref() != Some(&after) {
            if self.before.is_some() {
                report.updates.push(RECORD.into());
            } else {
                report.creates.push(RECORD.into());
            }
        }
        for (path, before) in &self.files {
            if *before != files[path] {
                match (before, &files[path]) {
                    (None, Some(_)) => report.creates.push(path.clone()),
                    (Some(_), None) => report.removals.push(path.clone()),
                    _ => report.updates.push(path.clone()),
                }
            }
        }
        Ok(())
    }
}
