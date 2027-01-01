use super::{
    BytePlan, CiManagement, build_render_plan_for_root_with_agents, init, m2_byte_plan_with_inputs,
    populate_homebrew_tap,
};
use crate::agent_catalog::{AgentModuleDefinition, agent_modules};
use crate::presets::{self, LibraryInputs, Preset};
use crate::settings::{self, Claim};
use crate::{FactoryConfig, builtin_modules};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const RECORD: &str = "factory/managed-files.json";
pub(super) mod recovery;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct SyncError(pub(crate) String);

impl fmt::Display for SyncError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SyncError {}

#[derive(Debug)]
pub struct SyncReport {
    /// All planned output paths, including exact-byte adoptions.
    pub outputs: Vec<String>,
    pub creates: Vec<String>,
    pub updates: Vec<String>,
    pub removals: Vec<String>,
    pub metadata_changed: bool,
    pub notes: Vec<String>,
    pub verify_mismatch: bool,
}

impl SyncReport {
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.creates.is_empty()
            && self.updates.is_empty()
            && self.removals.is_empty()
            && !self.metadata_changed
            && !self.verify_mismatch
    }
}

impl fmt::Display for SyncReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let changes: BTreeMap<_, _> = self
            .creates
            .iter()
            .map(|path| (path.as_str(), "create"))
            .chain(self.updates.iter().map(|path| (path.as_str(), "update")))
            .chain(self.removals.iter().map(|path| (path.as_str(), "remove")))
            .collect();
        for (path, action) in changes {
            writeln!(formatter, "{action} {path}")?;
        }
        if self.metadata_changed {
            writeln!(formatter, "update {RECORD}")?;
        }
        for note in &self.notes {
            writeln!(formatter, "{note}")?;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnershipRecord {
    format_version: u32,
    acme_version: String,
    entries: Vec<OwnedFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<Vec<Claim>>,
}

#[derive(Clone, Default)]
struct OwnershipState {
    entries: Vec<OwnedFile>,
    settings: Vec<Claim>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnedFile {
    module: String,
    path: String,
    sha256: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

/// Check all paths before writes. Do not run with concurrent checkout writers.
///
/// Missing owned outputs are recreated. Missing obsolete outputs need no deletion.
/// Enabled agents require `sync_repository_with_compiled_inputs` instead.
pub fn sync_repository(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
) -> Result<SyncReport, SyncError> {
    sync_repository_with_compiled_inputs(config, root, check, None)
}

/// Synchronize the full inventory from validated review bytes. Never compile.
///
/// `root` supplies authored prerequisites and output paths. The review directory
/// resolves against the process working directory, not `root`. Enabled agents
/// require inputs. Check mode reports drift without writes; I/O failures during
/// application may leave partial output changes with the old ownership record.
pub fn sync_repository_with_compiled_inputs(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
    compiled_inputs: Option<&Path>,
) -> Result<SyncReport, SyncError> {
    sync_repository_with_tools(
        config,
        root,
        check,
        compiled_inputs,
        &crate::external::SystemTools,
    )
}

/// Use the supplied runner for fixed external-tool checks.
///
/// Check mode never invokes the runner.
pub fn sync_repository_with_tools(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
    compiled_inputs: Option<&Path>,
    tools: &impl crate::external::ExternalToolRunner,
) -> Result<SyncReport, SyncError> {
    sync_repository_with_modules(config, root, check, compiled_inputs, tools, agent_modules())
}

pub(super) fn sync_repository_with_modules(
    config: &FactoryConfig,
    root: &Path,
    check: bool,
    compiled_inputs: Option<&Path>,
    tools: &impl crate::external::ExternalToolRunner,
    agents: &[AgentModuleDefinition],
) -> Result<SyncReport, SyncError> {
    let root = checked_root(root, "sync")?;
    crate::release::ownership_handoff(config, &root)?;
    let inventory = OwnershipInventory::from_modules(builtin_modules(), agents)?;
    reject_existing_ci_handoff(config, &root, &inventory)?;
    reject_existing_release_dist_handoff(config, &root, &inventory)?;
    let generates =
        config.modules.toolchain.enabled() && !crate::trellis::definitions(config).is_empty();
    let recovery = if !check && generates {
        crate::trellis::pending_managed(&root)?
    } else {
        None
    };
    let recovery_state = recovery
        .as_ref()
        .map(|journal| journal.state(config, &root, &inventory))
        .transpose()?;
    let settings = plan_settings_with_agents(
        config,
        &root,
        &inventory,
        None,
        agents,
        recovery_state.as_ref(),
    )?;
    let plan =
        super::final_byte_plan_with_agents(config, &root, compiled_inputs, &settings.after, agents)
            .map_err(|error| SyncError(error.to_string()))?;
    let mut changes = BTreeMap::new();
    if !check && generates {
        let planned_settings = settings.after.clone();
        let prepared = prepare_sync(
            &root,
            false,
            changes,
            plan,
            &inventory,
            settings,
            recovery_state.as_ref(),
        )?;
        let journal = if let Some(journal) = recovery {
            journal.validate_plan(&prepared)?;
            journal
        } else {
            recovery::ManagedRecovery::new(config, &prepared)?
        };
        let mut generation =
            crate::trellis::Generation::prepare(config, &root, &planned_settings, tools)?;
        if prepared.report.is_clean() && generation.is_clean() {
            return Ok(prepared.report);
        }
        generation.save_pending(&root, journal)?;
        let mut report = prepared.apply_outputs(&root)?;
        generation.finish(&root, tools, &mut report)?;
        if report.verify_mismatch {
            return Err(SyncError(report.to_string()));
        }
        return Ok(report);
    }
    if let Some(record) = crate::external::prepare(config, &root, check, tools, &settings.after)
        .map_err(|error| settings_error(error, &settings))?
    {
        if record.before.as_ref() != Some(&record.after) {
            changes.insert(
                crate::external::RECORD.to_owned(),
                Change {
                    before: record.before,
                    after: Some(record.after),
                },
            );
        }
    }
    synchronize_with_inventory(&root, check, changes, plan, &inventory, settings)
}

fn settings_error(error: SyncError, plan: &settings::Plan) -> SyncError {
    let mut lines: Vec<_> = plan
        .checks
        .iter()
        .filter(|(clean, _)| !clean)
        .map(|(_, note)| note.clone())
        .collect();
    lines.push(error.0);
    SyncError(lines.join("\n"))
}

pub(super) fn settings_for_render(
    config: &FactoryConfig,
    root: &Path,
) -> Result<settings::Plan, SyncError> {
    plan_settings(config, root, &OwnershipInventory::builtin()?, None)
}

fn plan_settings(
    config: &FactoryConfig,
    root: &Path,
    inventory: &OwnershipInventory,
    init_source: Option<&Path>,
) -> Result<settings::Plan, SyncError> {
    plan_settings_with_agents(config, root, inventory, init_source, agent_modules(), None)
}

fn plan_settings_with_agents(
    config: &FactoryConfig,
    root: &Path,
    inventory: &OwnershipInventory,
    init_source: Option<&Path>,
    agents: &[AgentModuleDefinition],
    recovery: Option<&OwnershipState>,
) -> Result<settings::Plan, SyncError> {
    let old = match recovery {
        Some(state) => state.clone(),
        None => inventory.read_record(read_regular(&root.join(RECORD))?.as_deref())?,
    };
    let plan = super::build_render_plan_with_agents(config, builtin_modules(), agents)
        .map_err(|e| SyncError(e.to_string()))?;
    if old.settings.is_empty() && config.settings.is_empty() && plan.tool_versions.is_empty() {
        return Ok(settings::Plan::default());
    }
    let mut whole: BTreeSet<_> = old.entries.into_iter().map(|e| e.path).collect();
    whole.extend(plan.outputs.into_iter().map(|o| o.path.to_owned()));
    settings::plan(
        config,
        root,
        &old.settings,
        &whole,
        init_source,
        &plan.tool_versions,
    )
}

pub fn setting_checks(
    config: &FactoryConfig,
    root: &Path,
) -> Result<Vec<(bool, String)>, SyncError> {
    let root = checked_root(root, "doctor")?;
    Ok(plan_settings(config, &root, &OwnershipInventory::builtin()?, None)?.checks)
}

/// Initialize from explicitly approved bytes without replacing existing config.
///
/// Resolve relative config paths against the repository root.
/// I/O failures can leave partial changes. Init writes the record last.
pub fn init_repository(root: &Path, config_path: &Path) -> Result<SyncReport, SyncError> {
    let source = root.join(config_path);
    let path = std::path::absolute(&source).map_err(|error| io_error(&source, &error))?;
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(SyncError(
            "config path must not contain parent (..) components".to_owned(),
        ));
    }
    let path = super::resolve_os_root_alias(&path);
    let bytes = read_regular(&path)?
        .ok_or_else(|| SyncError(format!("missing approved config: {}", path.display())))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| SyncError(format!("approved config is not UTF-8: {error}")))?;
    let config = FactoryConfig::from_toml(text).map_err(|error| SyncError(error.to_string()))?;
    init::validate_config(&config)?;
    let root = checked_root(root, "sync")?;
    reject_initialized(&root)?;
    let mut changes = BTreeMap::new();
    crate::release::ownership_handoff(&config, &root)?;
    let inventory = OwnershipInventory::builtin()?;
    let settings = plan_settings(&config, &root, &inventory, Some(&path))?;
    let mut render_plan = build_render_plan_for_root_with_agents(&config, &root, agent_modules())
        .map_err(|error| SyncError(error.to_string()))?;
    populate_homebrew_tap(&config, &root, &settings.after, &mut render_plan)
        .map_err(|error| SyncError(error.to_string()))?;
    if config.modules.release.enabled() {
        crate::release::preflight_with_settings(&config, &root, &settings.after)?;
    }
    let (preset, library_inputs) =
        prepare_init(&config, &root, &bytes, &mut changes, &settings.after)?;
    let plan = m2_byte_plan_with_inputs(&render_plan, preset, library_inputs.as_ref())
        .map_err(|error| SyncError(error.to_string()))?;
    let mut report = synchronize_with_inventory(&root, false, changes, plan, &inventory, settings)?;
    report.outputs.extend(
        report
            .updates
            .iter()
            .chain(&report.creates)
            .filter(|path| {
                Path::new(path).extension().is_some_and(|ext| ext == "toml")
                    && *path != "factory/factory.toml"
            })
            .cloned(),
    );
    report.outputs.sort();
    report.outputs.dedup();
    if config.modules.release.enabled()
        && config.modules.release.implementation()
            == Some(crate::config::ReleaseImplementation::CargoDist)
    {
        report.notes.push(format!(
            "Cargo-dist config is project-owned except for cargo-dist-version and dispatch-releases. Run `{}`, then `acme sync` with cargo-dist {} installed to validate and record external-file hashes; review the config, generated .github/workflows/release.yml and factory/external-files.json before use. Acme never generates or owns cargo-dist workflows. Generated plan/build jobs inherit contents: write. Disabling Acme integration does not disable direct manual cargo-dist releases or cancel existing runs.",
            crate::release::generate(),
            crate::release::dist_version()
        ));
    }
    Ok(report)
}

pub fn checked_root(root: &Path, label: &str) -> Result<PathBuf, SyncError> {
    if root.as_os_str().is_empty() {
        return Err(SyncError(format!(
            "{label} root must be an existing directory"
        )));
    }
    if root.components().any(|part| part == Component::ParentDir) {
        return Err(SyncError(format!(
            "{label} root must not contain parent (..) components"
        )));
    }
    let root = std::path::absolute(root).map_err(|error| io_error(root, &error))?;
    if root.components().any(|part| part == Component::ParentDir) {
        return Err(SyncError(format!(
            "{label} root must not contain parent (..) components"
        )));
    }
    let root = super::resolve_os_root_alias(&root);
    check_directories(&root)?;
    if !root.is_dir() {
        return Err(SyncError(format!(
            "{label} root must be an existing directory"
        )));
    }
    Ok(root)
}

fn add_settings(
    changes: &mut BTreeMap<String, Change>,
    entries: &[OwnedFile],
    settings: &mut settings::Plan,
) -> Result<(), SyncError> {
    for (path, after) in std::mem::take(&mut settings.after) {
        let before = settings.before.remove(&path);
        if desired_path_collision(entries, &path) || changes.contains_key(&path) {
            return Err(SyncError(format!(
                "whole-file ownership and setting ownership overlap at {path}"
            )));
        }
        changes.insert(
            path,
            Change {
                before,
                after: Some(after),
            },
        );
    }
    Ok(())
}

fn synchronize_with_inventory(
    root: &Path,
    check: bool,
    changes: BTreeMap<String, Change>,
    plan: BytePlan,
    inventory: &OwnershipInventory,
    settings: settings::Plan,
) -> Result<SyncReport, SyncError> {
    let prepared = prepare_sync(root, check, changes, plan, inventory, settings, None)?;
    if check {
        Ok(prepared.report)
    } else {
        prepared.apply(root)
    }
}

struct PreparedSync {
    report: SyncReport,
    changes: BTreeMap<String, Change>,
    old_bytes: Option<Vec<u8>>,
    new_bytes: Vec<u8>,
}

impl PreparedSync {
    fn apply(self, root: &Path) -> Result<SyncReport, SyncError> {
        let report = self.apply_outputs(root)?;
        if report.verify_mismatch {
            return Err(SyncError(report.to_string()));
        }
        Ok(report)
    }

    fn apply_outputs(self, root: &Path) -> Result<SyncReport, SyncError> {
        apply_changes(
            root,
            &self.changes,
            self.old_bytes.as_deref(),
            self.report
                .metadata_changed
                .then_some(self.new_bytes.as_slice()),
        )?;
        Ok(self.report)
    }
}

fn prepare_sync(
    root: &Path,
    check: bool,
    mut changes: BTreeMap<String, Change>,
    plan: BytePlan,
    inventory: &OwnershipInventory,
    mut settings: settings::Plan,
    recovery: Option<&OwnershipState>,
) -> Result<PreparedSync, SyncError> {
    let record_path = root.join(RECORD);
    let old_bytes = read_regular(&record_path)?;
    let old = match recovery {
        Some(state) => state.clone(),
        None => inventory.read_record(old_bytes.as_deref())?,
    };
    let (mut desired, entries) = desired_outputs(plan.outputs, inventory)?;
    for entry in old.entries {
        let before = read_regular(&root.join(&entry.path))?;
        if entry.module == super::resources::OWNER
            && entry.path == super::resources::CHOOSER
            && desired.contains_key(&entry.path)
            && before.is_none()
        {
            return Err(SyncError("chooser ownership handoff requires the recorded regular file; restore it or complete a manual handoff".into()));
        }
        if let Some(bytes) = &before {
            if hash(bytes) != entry.sha256 {
                return Err(SyncError(format!("modified owned file: {}", entry.path)));
            }
        }
        let after = desired.remove(&entry.path);
        if before != after {
            changes.insert(entry.path, Change { before, after });
        }
    }
    for (path, after) in desired {
        let before = read_regular(&root.join(&path))?;
        if before.as_ref().is_some_and(|bytes| bytes != &after) {
            return Err(SyncError(format!("conflicting unowned file: {path}")));
        }
        if before.is_none() {
            changes.insert(
                path,
                Change {
                    before,
                    after: Some(after),
                },
            );
        }
    }
    add_settings(&mut changes, &entries, &mut settings)?;
    let record = OwnershipRecord {
        format_version: if settings.records.is_empty() { 1 } else { 2 },
        settings: (!settings.records.is_empty()).then_some(settings.records),
        acme_version: plan.acme_version.to_owned(),
        entries,
    };
    let mut new_bytes = serde_json::to_vec_pretty(&record)
        .map_err(|error| SyncError(format!("cannot encode ownership record: {error}")))?;
    new_bytes.push(b'\n');
    let outputs = record
        .entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let mut report = SyncReport {
        outputs,
        creates: Vec::new(),
        updates: Vec::new(),
        removals: Vec::new(),
        metadata_changed: old_bytes.as_ref() != Some(&new_bytes),
        notes: settings
            .checks
            .into_iter()
            .filter(|(clean, _)| check || !clean)
            .map(|(_, note)| note)
            .collect(),
        verify_mismatch: settings.mismatch,
    };
    for (path, change) in &changes {
        match (&change.before, &change.after) {
            (None, Some(_)) => report.creates.push(path.clone()),
            (Some(_), Some(_)) => report.updates.push(path.clone()),
            (Some(_), None) => report.removals.push(path.clone()),
            (None, None) => unreachable!("unchanged paths have no change"),
        }
    }
    Ok(PreparedSync {
        report,
        changes,
        old_bytes,
        new_bytes,
    })
}

type DesiredOutputs = (BTreeMap<String, Vec<u8>>, Vec<OwnedFile>);

fn desired_outputs(
    outputs: Vec<super::ByteOutput>,
    inventory: &OwnershipInventory,
) -> Result<DesiredOutputs, SyncError> {
    let mut desired = BTreeMap::new();
    let mut entries = Vec::new();
    super::validate_byte_outputs(&outputs).map_err(|error| SyncError(error.to_string()))?;
    for output in outputs {
        if inventory.current.get(output.path) != Some(&output.module) {
            return Err(SyncError(format!(
                "output {} is outside module {}'s current inventory",
                output.path, output.module
            )));
        }
        let path = output.path.to_owned();
        entries.push(OwnedFile {
            module: output.module,
            path: path.clone(),
            sha256: hash(&output.contents),
        });
        desired.insert(path, output.contents);
    }
    Ok((desired, entries))
}

fn desired_path_collision(entries: &[OwnedFile], path: &str) -> bool {
    entries.iter().any(|e| e.path.eq_ignore_ascii_case(path))
}

fn reject_existing_ci_handoff(
    config: &FactoryConfig,
    root: &Path,
    inventory: &OwnershipInventory,
) -> Result<(), SyncError> {
    if config.modules.ci.management() != CiManagement::Existing {
        return Ok(());
    }
    let record_path = root.join(RECORD);
    let old = inventory.read_record(read_regular(&record_path)?.as_deref())?;
    let owned_ci: Vec<&str> = old
        .entries
        .iter()
        .filter(|entry| entry.module == "ci")
        .map(|entry| entry.path.as_str())
        .collect();
    if !owned_ci.is_empty() {
        return Err(SyncError(format!(
            "cannot switch acme.modules.ci.management from generated to existing while ownership record owns generated CI files ({}); hand off or remove owned CI files and update {RECORD} manually before running acme sync",
            owned_ci.join(", ")
        )));
    }
    Ok(())
}

fn reject_existing_release_dist_handoff(
    config: &FactoryConfig,
    root: &Path,
    inventory: &OwnershipInventory,
) -> Result<(), SyncError> {
    if config.modules.release.implementation()
        == Some(crate::config::ReleaseImplementation::RustCoordinated)
    {
        return Ok(());
    }
    let record_path = root.join(RECORD);
    let old = inventory.read_record(read_regular(&record_path)?.as_deref())?;
    if old
        .entries
        .iter()
        .any(|entry| entry.path == "dist-workspace.toml")
    {
        return Err(SyncError(format!(
            "ownership handoff required: {RECORD} owns project-owned dist-workspace.toml; preserve its bytes and remove its ownership manually after owner review before running acme sync"
        )));
    }
    Ok(())
}

fn reject_initialized(root: &Path) -> Result<(), SyncError> {
    let record_path = root.join(RECORD);
    check_directories(record_path.parent().expect("record has a parent"))?;
    match fs::symlink_metadata(&record_path) {
        Ok(_) => {
            return Err(SyncError(
                "project already has an ownership record; use acme sync after review".to_owned(),
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error(&record_path, &error)),
    }
    Ok(())
}

fn prepare_init(
    config: &FactoryConfig,
    root: &Path,
    bytes: &[u8],
    changes: &mut BTreeMap<String, Change>,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(Preset, Option<LibraryInputs>), SyncError> {
    crate::release_intent::preflight_with_settings(config, root, settings).map_err(SyncError)?;
    let (preset, library_inputs) = presets::preflight_ci_with_settings(config, root, settings)?;
    if config.modules.ci.enabled()
        && config.modules.ci.management() == CiManagement::Generated
        && preset == Preset::RustCli
    {
        init::preflight(config, root, settings)?;
    }
    let before = read_regular(&root.join("factory/factory.toml"))?;
    if before.as_deref().is_some_and(|existing| existing != bytes) {
        return Err(SyncError(
            "conflicting approved config: factory/factory.toml".to_owned(),
        ));
    }
    if before.is_none() {
        changes.insert(
            "factory/factory.toml".to_owned(),
            Change {
                before,
                after: Some(bytes.to_vec()),
            },
        );
    }
    Ok((preset, library_inputs))
}

fn apply_changes(
    root: &Path,
    changes: &BTreeMap<String, Change>,
    record_before: Option<&[u8]>,
    record_after: Option<&[u8]>,
) -> Result<(), SyncError> {
    let mut applied = 0;
    let result = (|| {
        for (relative, change) in changes {
            let path = root.join(relative);
            verify_snapshot(&path, change.before.as_deref())?;
            if let Some(bytes) = &change.after {
                staged_replace(&path, bytes)?;
            } else {
                fs::remove_file(&path).map_err(|error| io_error(&path, &error))?;
            }
            applied += 1;
        }
        if let Some(bytes) = record_after {
            let record_path = root.join(RECORD);
            verify_snapshot(&record_path, record_before)?;
            staged_replace(&record_path, bytes)?;
        }
        Ok(())
    })();
    result.map_err(|error: SyncError| {
        SyncError(format!(
            "{error}; sync stopped after {applied} output changes; partial application is possible; ownership record was not advanced"
        ))
    })
}

struct OwnershipInventory {
    current: BTreeMap<String, String>,
    retired: BTreeMap<String, String>,
}

impl OwnershipInventory {
    fn new(
        current: Vec<(String, String)>,
        retired: Vec<(String, String)>,
    ) -> Result<Self, SyncError> {
        super::validate_output_paths(
            current
                .iter()
                .chain(&retired)
                .map(|(path, _)| path.as_str())
                .chain([RECORD]),
        )
        .map_err(|error| SyncError(error.to_string()))?;
        Ok(Self {
            current: current.into_iter().collect(),
            retired: retired.into_iter().collect(),
        })
    }

    fn builtin() -> Result<Self, SyncError> {
        Self::from_modules(builtin_modules(), agent_modules())
    }

    fn from_modules(
        modules: &[crate::BuiltinModule],
        agents: &[crate::agent_catalog::AgentModuleDefinition],
    ) -> Result<Self, SyncError> {
        crate::agent_catalog::validate(agents, modules)
            .map_err(|error| SyncError(error.to_string()))?;
        let mut current = vec![
            (
                super::resources::LABELS.into(),
                super::resources::OWNER.into(),
            ),
            (super::resources::CHOOSER.into(), "issue-forms".into()),
        ];
        let mut retired = Vec::new();
        for module in modules {
            let manifest = module
                .manifest()
                .map_err(|error| SyncError(error.to_string()))?;
            for asset in module.assets {
                current.push((asset.output_path.to_owned(), manifest.name.clone()));
            }
            for path in module.retired_paths {
                retired.push(((*path).to_owned(), manifest.name.clone()));
            }
        }
        for module in agents {
            for entry in module.ownership {
                current.push((entry.path.to_owned(), entry.module.name().to_owned()));
            }
            for path in module.retired_paths {
                retired.push(((*path).to_owned(), module.module.name().to_owned()));
            }
        }
        Self::new(current, retired)
    }

    fn read_record(&self, bytes: Option<&[u8]>) -> Result<OwnershipState, SyncError> {
        let Some(bytes) = bytes else {
            return Ok(OwnershipState::default());
        };
        let record: OwnershipRecord = serde_json::from_slice(bytes)
            .map_err(|error| SyncError(format!("malformed ownership record: {error}")))?;
        let settings = record.settings.unwrap_or_default();
        if record.format_version != if settings.is_empty() { 1 } else { 2 } {
            return Err(SyncError(format!(
                "unsupported ownership record format version: {}",
                record.format_version
            )));
        }
        if record.acme_version.is_empty()
            || record
                .acme_version
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(SyncError(
                "invalid ownership record acme version".to_owned(),
            ));
        }
        let mut paths = BTreeSet::new();
        for entry in &record.entries {
            let legacy_factory_owner = matches!(
                (entry.module.as_str(), entry.path.as_str()),
                ("labels", super::resources::LABELS)
                    | (super::resources::OWNER, super::resources::CHOOSER)
            );
            if !legacy_factory_owner
                && self
                    .current
                    .get(&entry.path)
                    .or_else(|| self.retired.get(&entry.path))
                    != Some(&entry.module)
            {
                return Err(SyncError(format!(
                    "ownership record path {:?} is outside module {:?}'s built-in inventory",
                    entry.path, entry.module
                )));
            }
            if !paths.insert(&entry.path) {
                return Err(SyncError(format!(
                    "duplicate ownership record entry: {}",
                    entry.path
                )));
            }
            if entry.sha256.len() != 64
                || !entry
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(SyncError(format!(
                    "invalid SHA256 in ownership record: {}",
                    entry.path
                )));
            }
        }
        settings::validate_claims(&settings)?;
        for claim in &settings {
            if desired_path_collision(&record.entries, &claim.path) {
                return Err(SyncError(format!(
                    "whole-file ownership and setting ownership overlap at {}",
                    claim.path
                )));
            }
        }
        Ok(OwnershipState {
            entries: record.entries,
            settings,
        })
    }
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn verified_managed_files(
    root: &Path,
    record: &[u8],
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    OwnershipInventory::builtin()?
        .read_record(Some(record))?
        .entries
        .into_iter()
        .map(|entry| {
            let bytes = read_regular(&root.join(&entry.path))?
                .filter(|bytes| hash(bytes) == entry.sha256)
                .ok_or_else(|| {
                    SyncError(format!("missing or modified owned file: {}", entry.path))
                })?;
            Ok((entry.path, bytes))
        })
        .collect()
}

pub fn check_directories(path: &Path) -> Result<(), SyncError> {
    let path = super::resolve_os_root_alias(path);
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_symlink() => {
                return Err(SyncError(format!(
                    "symlink directory component: {}",
                    ancestor.display()
                )));
            }
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(SyncError(format!(
                    "not a real directory: {}",
                    ancestor.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(ancestor, &error)),
        }
    }
    Ok(())
}

pub fn read_regular(path: &Path) -> Result<Option<Vec<u8>>, SyncError> {
    let path = super::resolve_os_root_alias(path);
    check_directories(path.parent().expect("sync file has a parent"))?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_symlink() => {
            Err(SyncError(format!("symlink file: {}", path.display())))
        }
        Ok(metadata) if metadata.is_file() => fs::read(&path)
            .map(Some)
            .map_err(|error| io_error(&path, &error)),
        Ok(_) => Err(SyncError(format!("not a regular file: {}", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(&path, &error)),
    }
}

pub fn verify_snapshot(path: &Path, expected: Option<&[u8]>) -> Result<(), SyncError> {
    if read_regular(path)?.as_deref() != expected {
        return Err(SyncError(format!(
            "file changed during sync: {}",
            path.display()
        )));
    }
    Ok(())
}

pub fn staged_replace(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().expect("sync file has a parent");
    let mut directory = std::path::PathBuf::new();
    for component in parent.components() {
        directory.push(component);
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                check_directories(&directory)?;
            }
            Err(error) => return Err(io_error(&directory, &error)),
        }
    }
    for _ in 0..128 {
        let temporary = parent.join(format!(
            ".acme-sync-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(io_error(&temporary, &error)),
        };
        let result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = result
            .and_then(|()| fs::rename(&temporary, path))
            .map_err(|error| io_error(path, &error));
        if let Err(error) = result {
            if let Err(cleanup) = fs::remove_file(&temporary) {
                return Err(SyncError(format!(
                    "{error}; cannot remove staged file {}: {cleanup}",
                    temporary.display()
                )));
            }
            return Err(error);
        }
        return Ok(());
    }
    Err(SyncError(format!(
        "cannot reserve a staged file for {}",
        path.display()
    )))
}

fn io_error(path: &Path, error: &io::Error) -> SyncError {
    SyncError(format!("sync I/O failure at {}: {error}", path.display()))
}
