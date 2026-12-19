use super::{
    BytePlan, CiManagement, build_render_plan, final_byte_plan, init, m2_byte_plan_with_inputs,
};
use crate::agent_catalog::agent_modules;
use crate::presets::{self, LibraryInputs, Preset};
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
    pub settings: Vec<SettingPreview>,
}

impl SyncReport {
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.creates.is_empty()
            && self.updates.is_empty()
            && self.removals.is_empty()
            && !self.metadata_changed
            && self.settings.iter().all(|setting| !setting.pending)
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
        for setting in &self.settings {
            writeln!(
                formatter,
                "setting {} {} key={} form={} recorded={} current={} configured={} marker={} record={}",
                setting.module,
                setting.path,
                setting.key.join("."),
                setting.form,
                display_value(setting.recorded.as_deref()),
                display_value(setting.current.as_deref()),
                display_value(setting.configured.as_deref()),
                setting.marker_action,
                setting.record_action,
            )?;
        }
        if self.metadata_changed {
            writeln!(formatter, "update {RECORD}")?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct SettingPreview {
    pub module: String,
    pub path: String,
    pub key: Vec<String>,
    pub form: String,
    pub recorded: Option<String>,
    pub current: Option<String>,
    pub configured: Option<String>,
    pub marker_action: String,
    pub record_action: String,
    pub pending: bool,
}

fn display_value(value: Option<&str>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value:?}"))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnershipRecord {
    format_version: u32,
    acme_version: String,
    entries: Vec<OwnedFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settings: Option<Vec<OwnedSetting>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnedSetting {
    module: String,
    path: String,
    key: Vec<String>,
    form: crate::mise_pin::PinForm,
    last_value: String,
}

#[derive(Clone, Debug)]
pub struct SettingClaim {
    pub path: String,
    pub form: crate::mise_pin::PinForm,
    pub last_value: String,
}

#[derive(Debug, Default)]
struct OwnershipState {
    entries: Vec<OwnedFile>,
    settings: Vec<OwnedSetting>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnedFile {
    module: String,
    path: String,
    sha256: String,
}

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
    let root = checked_root(root, "sync")?;
    let inventory = OwnershipInventory::builtin()?;
    reject_existing_ci_handoff(config, &root, &inventory)?;
    reject_existing_release_dist_handoff(config, &root, &inventory)?;
    let plan = final_byte_plan(config, &root, compiled_inputs, false)
        .map_err(|error| SyncError(error.to_string()))?;
    synchronize_with_inventory(
        &root,
        check,
        BTreeMap::new(),
        plan,
        &inventory,
        Some(config),
    )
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
    let render_plan = build_render_plan(&config).map_err(|error| SyncError(error.to_string()))?;
    let preset = presets::select(&config).map_err(|error| SyncError(error.to_string()))?;
    let root = checked_root(root, "sync")?;
    if config.modules.release.enabled {
        crate::release::preflight(&config, &root)?;
    }
    let mut changes = BTreeMap::new();
    let library_inputs = prepare_init(&config, preset, &root, &bytes, &mut changes)?;
    let plan = m2_byte_plan_with_inputs(&render_plan, preset, library_inputs.as_ref())
        .map_err(|error| SyncError(error.to_string()))?;
    synchronize_with_changes(&root, false, changes, plan, &config)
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

pub fn release_intent_pin_claim(root: &Path) -> Result<Option<SettingClaim>, SyncError> {
    let inventory = OwnershipInventory::builtin()?;
    let bytes = read_regular(&root.join(RECORD))?;
    let state = inventory.read_record(bytes.as_deref())?;
    Ok(state
        .settings
        .into_iter()
        .find(|setting| setting.module == "release_intent")
        .map(|setting| SettingClaim {
            path: setting.path,
            form: setting.form,
            last_value: setting.last_value,
        }))
}

fn synchronize_with_changes(
    root: &Path,
    check: bool,
    changes: BTreeMap<String, Change>,
    plan: BytePlan,
    config: &FactoryConfig,
) -> Result<SyncReport, SyncError> {
    synchronize_with_inventory(
        root,
        check,
        changes,
        plan,
        &OwnershipInventory::builtin()?,
        Some(config),
    )
}

fn synchronize_with_inventory(
    root: &Path,
    check: bool,
    mut changes: BTreeMap<String, Change>,
    plan: BytePlan,
    inventory: &OwnershipInventory,
    config: Option<&FactoryConfig>,
) -> Result<SyncReport, SyncError> {
    let record_path = root.join(RECORD);
    let old_bytes = read_regular(&record_path)?;
    let old = inventory.read_record(old_bytes.as_deref())?;
    let settings = if let Some(config) = config {
        plan_settings(root, config, &old.entries, &old.settings, &mut changes)?
    } else {
        SettingPlan::default()
    };
    let mut desired = BTreeMap::new();
    let mut entries = Vec::new();
    super::validate_byte_outputs(&plan.outputs).map_err(|error| SyncError(error.to_string()))?;
    for output in plan.outputs {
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
    for entry in old.entries {
        let before = read_regular(&root.join(&entry.path))?;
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
    validate_setting_collisions(&entries, &settings.claims)?;
    let record = OwnershipRecord {
        format_version: if settings.claims.is_empty() { 1 } else { 2 },
        acme_version: plan.acme_version.to_owned(),
        entries,
        settings: (!settings.claims.is_empty()).then_some(settings.claims),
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
        settings: settings.previews,
    };
    for (path, change) in &changes {
        match (&change.before, &change.after) {
            (None, Some(_)) => report.creates.push(path.clone()),
            (Some(_), Some(_)) => report.updates.push(path.clone()),
            (Some(_), None) => report.removals.push(path.clone()),
            (None, None) => unreachable!("unchanged paths have no change"),
        }
    }
    if check {
        return Ok(report);
    }
    apply_changes(
        root,
        &changes,
        old_bytes.as_deref(),
        report.metadata_changed.then_some(new_bytes.as_slice()),
    )?;
    Ok(report)
}

#[derive(Default)]
struct SettingPlan {
    claims: Vec<OwnedSetting>,
    previews: Vec<SettingPreview>,
}

#[allow(clippy::too_many_lines)]
fn plan_settings(
    root: &Path,
    config: &FactoryConfig,
    previous_files: &[OwnedFile],
    previous: &[OwnedSetting],
    changes: &mut BTreeMap<String, Change>,
) -> Result<SettingPlan, SyncError> {
    let previous = previous
        .iter()
        .find(|setting| setting.module == "release_intent");
    let managed = config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
        .filter(|module| {
            module.implementation == crate::config::ReleaseIntentImplementation::Changie
        })
        .and_then(|module| module.changie.as_ref())
        .filter(|changie| changie.pin_management == crate::config::ChangiePinManagement::Managed);

    if let Some(changie) = managed {
        let configured = changie
            .pin_version
            .as_deref()
            .expect("managed pin configuration is validated");
        let (path, before) = crate::mise_pin::read_root(root).map_err(SyncError)?;
        if previous.is_some_and(|claim| claim.path != path) {
            return Err(SyncError(format!(
                "managed Changie pin root changed from {}; hand off the existing claim before changing the root mise filename",
                previous.unwrap().path
            )));
        }
        if previous_files.iter().any(|entry| entry.path == path) {
            return Err(SyncError(format!(
                "whole-file ownership and setting ownership overlap at {path}"
            )));
        }
        let after = crate::mise_pin::manage(&path, &before, configured).map_err(SyncError)?;
        crate::release_intent::preflight_with_mise(config, root, &after).map_err(SyncError)?;
        let current = crate::mise_pin::observe(&path, &before).map_err(SyncError)?;
        let updated = crate::mise_pin::observe(&path, &after).map_err(SyncError)?;
        let claim = OwnedSetting {
            module: "release_intent".to_owned(),
            path: path.clone(),
            key: vec!["tools".to_owned(), "changie".to_owned()],
            form: updated.form.unwrap_or(crate::mise_pin::PinForm::String),
            last_value: configured.to_owned(),
        };
        let record_action = match previous {
            None => "claim",
            Some(previous) if previous == &claim => "keep",
            Some(_) => "update",
        };
        let pending = before != after || previous != Some(&claim);
        if before != after {
            changes.insert(
                path.clone(),
                Change {
                    before: Some(before),
                    after: Some(after),
                },
            );
        }
        return Ok(SettingPlan {
            claims: vec![claim.clone()],
            previews: vec![SettingPreview {
                module: claim.module,
                path,
                key: claim.key,
                form: format!("{:?}", claim.form).to_lowercase(),
                recorded: previous.map(|setting| setting.last_value.clone()),
                current: current.value,
                configured: Some(configured.to_owned()),
                marker_action: if current.marker { "keep" } else { "restore" }.to_owned(),
                record_action: record_action.to_owned(),
                pending,
            }],
        });
    }

    crate::release_intent::preflight(config, root).map_err(SyncError)?;
    let Some(previous) = previous else {
        return Ok(SettingPlan::default());
    };
    let (path, before) = crate::mise_pin::read_root(root).map_err(SyncError)?;
    if previous.path != path {
        return Err(SyncError(format!(
            "managed Changie pin root changed from {}; hand off the existing claim before changing the root mise filename",
            previous.path
        )));
    }
    let after = crate::mise_pin::relinquish(&path, &before).map_err(SyncError)?;
    let current = crate::mise_pin::observe(&path, &before).map_err(SyncError)?;
    if before != after {
        changes.insert(
            path.clone(),
            Change {
                before: Some(before),
                after: Some(after),
            },
        );
    }
    Ok(SettingPlan {
        claims: Vec::new(),
        previews: vec![SettingPreview {
            module: previous.module.clone(),
            path,
            key: previous.key.clone(),
            form: format!("{:?}", previous.form).to_lowercase(),
            recorded: Some(previous.last_value.clone()),
            current: current.value,
            configured: None,
            marker_action: if current.marker { "remove" } else { "none" }.to_owned(),
            record_action: "relinquish".to_owned(),
            pending: true,
        }],
    })
}

fn validate_setting_collisions(
    entries: &[OwnedFile],
    settings: &[OwnedSetting],
) -> Result<(), SyncError> {
    for setting in settings {
        if entries.iter().any(|entry| entry.path == setting.path) {
            return Err(SyncError(format!(
                "whole-file ownership and setting ownership overlap at {}",
                setting.path
            )));
        }
    }
    for (index, setting) in settings.iter().enumerate() {
        for other in settings.iter().skip(index + 1) {
            if setting.path == other.path && setting_keys_overlap(&setting.key, &other.key) {
                return Err(SyncError(format!(
                    "overlapping setting ownership claims at {}:{}",
                    setting.path,
                    setting.key.join(".")
                )));
            }
        }
    }
    Ok(())
}

fn setting_keys_overlap(left: &[String], right: &[String]) -> bool {
    left.iter()
        .zip(right)
        .all(|(left_part, right_part)| left_part == right_part)
}

fn reject_existing_ci_handoff(
    config: &FactoryConfig,
    root: &Path,
    inventory: &OwnershipInventory,
) -> Result<(), SyncError> {
    if config.modules.ci.management != CiManagement::Existing {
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
    if !config.modules.release.enabled
        || config.modules.release.dist_config != Some(crate::config::ReleaseDistConfig::Existing)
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
            "cannot switch acme.modules.release.dist_config from generated to existing while ownership record owns dist-workspace.toml; hand off or remove dist-workspace.toml and update {RECORD} manually before running acme sync"
        )));
    }
    Ok(())
}

fn prepare_init(
    config: &FactoryConfig,
    preset: Preset,
    root: &Path,
    bytes: &[u8],
    changes: &mut BTreeMap<String, Change>,
) -> Result<Option<LibraryInputs>, SyncError> {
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
    let library_inputs = if config.modules.ci.enabled {
        match preset {
            Preset::RustCli => {
                if config.modules.ci.management == CiManagement::Existing {
                    presets::preflight_existing_cli(root)?;
                } else {
                    init::preflight(config, root)?;
                }
                None
            }
            Preset::RustLibrary => Some(presets::preflight_library(root)?),
            Preset::GleamLibrary => {
                if config.modules.ci.management == CiManagement::Generated {
                    presets::preflight_gleam_generated(
                        root,
                        config.modules.ci.effective_implementation(),
                    )?;
                } else {
                    presets::preflight_gleam(root)?;
                }
                None
            }
            Preset::Mixed => {
                presets::preflight_mixed(root, &config.languages, config.modules.ci.management)?;
                if config.modules.ci.management == CiManagement::Generated {
                    presets::preflight_gleam_generated(
                        root,
                        config.modules.ci.effective_implementation(),
                    )?;
                }
                None
            }
        }
    } else {
        None
    };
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
    Ok(library_inputs)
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
        let mut current = Vec::new();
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
        match record.format_version {
            1 if !settings.is_empty() => {
                return Err(SyncError(
                    "format 1 ownership record must not contain setting claims".to_owned(),
                ));
            }
            2 if settings.is_empty() => {
                return Err(SyncError(
                    "format 2 ownership record requires setting claims".to_owned(),
                ));
            }
            1 | 2 => {}
            version => {
                return Err(SyncError(format!(
                    "unsupported ownership record format version: {version}"
                )));
            }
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
            if self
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
        validate_record_settings(&record.entries, &settings)?;
        Ok(OwnershipState {
            entries: record.entries,
            settings,
        })
    }
}

fn validate_record_settings(
    entries: &[OwnedFile],
    settings: &[OwnedSetting],
) -> Result<(), SyncError> {
    let mut previous: Option<(&str, &[String])> = None;
    for setting in settings {
        if setting.module != "release_intent"
            || !matches!(setting.path.as_str(), ".mise.toml" | "mise.toml")
            || setting.key != ["tools", "changie"]
            || !crate::release_intent::is_exact_tool_version(&setting.last_value)
        {
            return Err(SyncError(format!(
                "unsupported setting ownership claim: {}:{}",
                setting.path,
                setting.key.join(".")
            )));
        }
        if entries.iter().any(|entry| entry.path == setting.path) {
            return Err(SyncError(format!(
                "whole-file ownership and setting ownership overlap at {}",
                setting.path
            )));
        }
        if previous.is_some_and(|(path, key)| {
            (path, key) > (setting.path.as_str(), setting.key.as_slice())
        }) {
            return Err(SyncError(
                "setting ownership claims must be sorted by path and key".to_owned(),
            ));
        }
        previous = Some((&setting.path, &setting.key));
    }
    for (index, setting) in settings.iter().enumerate() {
        for other in settings.iter().skip(index + 1) {
            if setting.path == other.path && setting_keys_overlap(&setting.key, &other.key) {
                return Err(SyncError(format!(
                    "duplicate or overlapping setting ownership claims at {}:{}",
                    setting.path,
                    setting.key.join(".")
                )));
            }
        }
    }
    Ok(())
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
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

fn verify_snapshot(path: &Path, expected: Option<&[u8]>) -> Result<(), SyncError> {
    if read_regular(path)?.as_deref() != expected {
        return Err(SyncError(format!(
            "file changed during sync: {}",
            path.display()
        )));
    }
    Ok(())
}

fn staged_replace(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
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
