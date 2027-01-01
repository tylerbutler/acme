mod editor;
mod json;

use crate::FactoryConfig;
use crate::config::{SettingFormat, SettingMode};
use crate::release_intent::MISE_CONFIGS;
use crate::render::{SyncError, read_regular};
use crate::toolchain::{ACTIONLINT, GH_AW};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const TRELLIS: &str = "github:tylerbutler/trellis";
const DIST: &str = "dist-workspace.toml";
const CARGO: &str = "Cargo.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    setting: Option<String>,
    pub path: String,
    key: Vec<String>,
    last_value: Value,
    #[serde(skip)]
    format: Option<SettingFormat>,
}

impl PartialEq for Claim {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.setting == other.setting
            && self.path == other.path
            && self.key == other.key
            && self.last_value == other.last_value
    }
}

impl Eq for Claim {}

impl Claim {
    fn target(&self) -> (&str, &[String]) {
        (&self.path, &self.key)
    }

    fn marker(&self) -> String {
        let source = match self.setting.as_deref() {
            None => "the matching [[acme.settings]] entry".to_owned(),
            Some(crate::toolchain::ACME) => {
                return "# Managed by Acme. Set acme.version in the factory config.".to_owned();
            }
            Some("gh-aw") => {
                return "# Managed by Acme. The agent modules require this gh-aw version."
                    .to_owned();
            }
            Some(name)
                if self.owner == "release"
                    || self.owner == "toolchain"
                        && matches!(name, "cargo-dist" | "cargo-zigbuild" | "zig") =>
            {
                return format!("# Managed by Acme. The cargo-dist integration requires {name}.");
            }
            Some("actionlint") if self.owner == "toolchain" => {
                return "# Managed by Acme. The enabled agent modules require this version."
                    .to_owned();
            }
            Some(name) => {
                return format!(
                    "# Managed by Acme. The {name} release-intent integration requires this version."
                );
            }
        };
        format!(
            "# Managed by Acme. Edit {source} in the factory config (default: factory/factory.toml)."
        )
    }

    fn marker_for(&self, format: &str) -> String {
        let marker = self.marker();
        if format == "jsonc" {
            marker.strip_prefix('#').unwrap_or(&marker).to_owned()
        } else {
            marker
        }
    }

    fn location(&self, doc: &toml::Value) -> Vec<String> {
        let mut key = self.key.clone();
        if self.owner != "project"
            && MISE_CONFIGS.contains(&self.path.as_str())
            && lookup(doc, &key).is_some_and(toml::Value::is_table)
        {
            key.push("version".into());
        }
        key
    }

    fn validate(&self) -> Result<(), SyncError> {
        let path = self.path.as_str();
        if !crate::config::valid_setting_path(path)
            || crate::config::setting_format(path, self.format).is_err()
        {
            return Err(SyncError(format!("unsafe setting path {path:?}")));
        }
        let valid = match (self.owner.as_str(), self.setting.as_deref()) {
            ("project", None) => !self.key.is_empty() && valid_value(&self.last_value),
            ("release_intent", Some(name @ ("trellis" | "changie")))
            | ("release", Some(name @ "cargo-dist"))
            | (
                "toolchain",
                Some(
                    name @ ("actionlint"
                    | "trellis"
                    | "changie"
                    | "cargo-dist"
                    | "cargo-zigbuild"
                    | "zig"
                    | crate::toolchain::ACME),
                ),
            ) => {
                MISE_CONFIGS.contains(&path)
                    && (self.key == ["tools", name]
                        || name == "trellis" && self.key == ["tools", TRELLIS]
                        || name == "actionlint" && self.key == ["tools", ACTIONLINT])
                    && self
                        .last_value
                        .as_str()
                        .is_some_and(crate::release_intent::is_exact_tool_version)
            }
            ("toolchain", Some("gh-aw")) => {
                MISE_CONFIGS.contains(&path)
                    && self.key == ["tools", GH_AW]
                    && self
                        .last_value
                        .as_str()
                        .is_some_and(crate::release_intent::is_exact_tool_version)
            }
            ("release", Some(name)) => {
                path == DIST
                    && self.key == ["dist", name]
                    && match name {
                        "cargo-dist-version" => self.last_value.is_string(),
                        "dispatch-releases" => self.last_value == true,
                        "build-local-artifacts" => self.last_value == false,
                        "local-artifacts-jobs" => {
                            self.last_value == serde_json::json!([crate::release::ZIGBUILD_JOB])
                        }
                        _ => false,
                    }
            }
            _ => false,
        };
        if !valid {
            return Err(SyncError(format!(
                "invalid setting claim at {path}:{:?}",
                self.key
            )));
        }
        Ok(())
    }
}

fn valid_value(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Number(n) => n.is_i64() || n.is_f64(),
        Value::Array(items) => items.iter().all(valid_value),
        Value::Object(fields) => fields.values().all(valid_value),
        _ => true,
    }
}

pub fn validate_claims(claims: &[Claim]) -> Result<(), SyncError> {
    let mut formats = BTreeMap::new();
    for claim in claims {
        claim.validate()?;
        let format = crate::config::setting_format(&claim.path, claim.format).map_err(SyncError)?;
        if formats
            .insert(claim.path.as_str(), format)
            .is_some_and(|existing| existing != format)
        {
            return Err(SyncError(format!(
                "project setting claims for {} mix file formats",
                claim.path
            )));
        }
    }
    for pair in claims.windows(2) {
        let [left, right] = pair else { unreachable!() };
        if left.target() >= right.target()
            || left.path == right.path && right.key.starts_with(&left.key)
        {
            return Err(SyncError(format!(
                "overlapping or unsorted setting claims at {}:{:?}",
                right.path, right.key
            )));
        }
    }
    Ok(())
}

fn legacy_jsonc_claim_matches(text: &str, claim: &Claim) -> Result<bool, String> {
    json::marked(text, &claim.key, &claim.marker_for("jsonc"))
}

fn migrate_toolchain_pin_records(
    root: &Path,
    old: &[Claim],
    mode: crate::toolchain::MiseManagement,
) -> Result<Vec<Claim>, SyncError> {
    use crate::toolchain::MiseManagement;
    validate_claims(old)?;
    let mut records = Vec::new();
    let mut native = None;
    for claim in old {
        if !MISE_CONFIGS.contains(&claim.path.as_str())
            || mode == MiseManagement::Managed && claim.owner == "toolchain"
            || !matches!(
                claim.owner.as_str(),
                "release_intent" | "release" | "toolchain"
            )
        {
            records.push(claim.clone());
            continue;
        }
        let fail = || {
            SyncError(format!(
                "toolchain ownership at {}:{:?} changed or is missing; complete a manual handoff",
                claim.path, claim.key
            ))
        };
        if native.is_none() {
            native = crate::release_intent::read_optional_mise(root, &BTreeMap::new())
                .map_err(SyncError)?;
        }
        let Some((path, document)) = &native else {
            return Err(fail());
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if root.join(path).metadata().map_err(|_| fail())?.nlink() > 1 {
                return Err(fail());
            }
        }
        let key = claim.location(document);
        if path != &claim.path
            || lookup(document, &key)
                .and_then(|value| serde_json::to_value(value).ok())
                .as_ref()
                != Some(&claim.last_value)
        {
            return Err(fail());
        }
        // Without management, `plan` relinquishes this verified claim and removes its marker.
        let mut verified = claim.clone();
        if mode == MiseManagement::Managed {
            verified.owner = "toolchain".into();
        }
        records.push(verified);
    }
    Ok(records)
}

fn lookup<'a>(doc: &'a toml::Value, key: &[String]) -> Option<&'a toml::Value> {
    key.iter().try_fold(doc, |value, field| value.get(field))
}

fn document(path: &str, text: &str) -> Result<toml::Value, SyncError> {
    toml::from_str(text).map_err(|_| SyncError(format!("{path} must contain valid UTF-8 TOML")))
}

fn required(root: &Path, path: &str) -> Result<Vec<u8>, SyncError> {
    read_regular(&root.join(path))?
        .ok_or_else(|| SyncError(format!("missing required regular file {path}")))
}

fn module_claims(
    config: &FactoryConfig,
    root: &Path,
    init: bool,
    versions: &BTreeMap<String, semver::Version>,
) -> Result<Vec<Claim>, SyncError> {
    let version = |tool: &str| {
        versions
            .get(tool)
            .map(ToString::to_string)
            .ok_or_else(|| SyncError(format!("missing resolved dependency {tool}")))
    };
    let mut claims = Vec::new();
    if config.modules.toolchain.enabled() {
        let mise =
            crate::toolchain::plan_mise(root, crate::toolchain::MiseManagement::Managed, versions)?;
        if let Some(path) = mise.path {
            for (key, version) in mise.pins {
                let name = match key.as_str() {
                    TRELLIS => "trellis",
                    GH_AW => "gh-aw",
                    ACTIONLINT => "actionlint",
                    name => name,
                };
                claims.push(Claim {
                    owner: "toolchain".into(),
                    setting: Some(name.into()),
                    path: path.clone(),
                    key: vec!["tools".into(), key],
                    last_value: version.to_string().into(),
                    format: None,
                });
            }
        }
    }
    if versions.contains_key("cargo-dist") {
        if read_regular(&root.join(DIST))?.is_none() {
            let cargo = required(root, CARGO)?;
            let doc = document(
                CARGO,
                std::str::from_utf8(&cargo)
                    .map_err(|_| SyncError("invalid UTF-8 Cargo.toml".into()))?,
            )?;
            let has_metadata = doc
                .get("package")
                .and_then(|p| p.get("metadata"))
                .and_then(|m| m.get("dist"))
                .is_some();
            if has_metadata || !init {
                return Err(crate::release::missing_dist_workspace(has_metadata));
            }
        }
        let mut managed = vec![
            ("cargo-dist-version", Value::from(version("cargo-dist")?)),
            ("dispatch-releases", Value::Bool(true)),
        ];
        // The zigbuild macOS builder replaces the cargo-dist local build jobs.
        if versions.contains_key("cargo-zigbuild") {
            managed.push(("build-local-artifacts", Value::Bool(false)));
            managed.push((
                "local-artifacts-jobs",
                serde_json::json!([crate::release::ZIGBUILD_JOB]),
            ));
            managed.sort_by_key(|(name, _)| *name);
        }
        for (name, value) in managed {
            claims.push(Claim {
                owner: "release".into(),
                setting: Some(name.into()),
                path: DIST.into(),
                key: vec!["dist".into(), name.into()],
                last_value: value,
                format: None,
            });
        }
    }
    Ok(claims)
}

#[derive(Default)]
pub struct Plan {
    pub records: Vec<Claim>,
    pub before: BTreeMap<String, Vec<u8>>,
    pub after: BTreeMap<String, Vec<u8>>,
    pub checks: Vec<(bool, String)>,
    pub mismatch: bool,
}

fn shown(value: Option<&Value>) -> String {
    value.map_or_else(|| "<absent>".into(), ToString::to_string)
}

impl Plan {
    fn reconcile(
        &mut self,
        text: &mut String,
        claim: &Claim,
        old: Option<&Claim>,
        mode: &str,
    ) -> Result<(), String> {
        let format = crate::config::setting_format(&claim.path, claim.format)?;
        let key = if format == "toml" {
            let doc = document(&claim.path, text).map_err(|e| e.to_string())?;
            claim.location(&doc)
        } else {
            claim.key.clone()
        };
        let legacy_jsonc_marker = match (format, old) {
            ("json", Some(old)) if old.format.is_none() => legacy_jsonc_claim_matches(text, old)?,
            _ => false,
        };
        let old_jsonc = old.is_some_and(|claim| {
            crate::config::setting_format(&claim.path, claim.format)
                .is_ok_and(|old_format| old_format == "jsonc")
        }) || legacy_jsonc_marker;
        let preserve_unmarked_legacy_json = mode == "relinquish"
            && format == "json"
            && old.is_some_and(|claim| claim.format.is_none())
            && !legacy_jsonc_marker;
        let current_format = if format == "json" && old_jsonc {
            "jsonc"
        } else {
            format
        };
        let current = if preserve_unmarked_legacy_json {
            None
        } else if current_format == "toml" {
            let doc = document(&claim.path, text).map_err(|e| e.to_string())?;
            lookup(&doc, &key)
                .map(serde_json::to_value)
                .transpose()
                .map_err(|e| e.to_string())?
        } else {
            let (doc, _) = json::parse(text, current_format == "jsonc")?;
            json::lookup(&doc, &key).map(|node| node.value.clone())
        };
        let recorded = old.map(|c| &c.last_value);
        let configured = (mode != "relinquish").then_some(&claim.last_value);
        let differs = current.as_ref() != configured;
        // Without `bin`, mise installs an executable with a different name.
        let needs_bin =
            mode == "managed" && claim.owner == "toolchain" && claim.key[1..] == [GH_AW];
        let missing_bin =
            needs_bin && lookup(&doc, &claim.key).is_some_and(|pin| pin.get("bin").is_none());
        let status = match mode {
            "relinquish" => "relinquishment",
            "verify" if differs => {
                self.mismatch = true;
                "verify mismatch"
            }
            "verify" => "verified",
            _ if old.is_none() => "new claim",
            _ if missing_bin && !differs && recorded == configured => "local drift",
            _ if differs && current.as_ref() != recorded && recorded != configured => {
                "local drift and approved update"
            }
            _ if differs && current.as_ref() != recorded => "local drift",
            _ if recorded != configured => "approved update",
            _ => "current",
        };
        let mut marker_changed = false;
        let record_changed = mode != "verify" && (mode == "relinquish" || old != Some(claim));
        if mode != "verify" && !preserve_unmarked_legacy_json {
            let edit_format = if mode == "relinquish" && old_jsonc {
                "jsonc"
            } else {
                format
            };
            let marker = claim.marker_for(edit_format);
            marker_changed = match edit_format {
                "toml" => editor::marked(text, &key, &marker)? != configured.is_some(),
                "jsonc" => json::marked(text, &key, &marker)? != configured.is_some(),
                _ => false,
            };
            let old_marker = old.map_or_else(
                || marker.clone(),
                |old| {
                    old.marker_for(if old_jsonc {
                        "jsonc"
                    } else {
                        crate::config::setting_format(&old.path, old.format).unwrap_or("toml")
                    })
                },
            );
            let next = match edit_format {
                "toml" => editor::edit(text, &key, configured, &marker)?,
                _ => json::edit(
                    text,
                    &key,
                    configured,
                    edit_format,
                    &marker,
                    &old_marker,
                    old_jsonc,
                )?,
            };
            marker_changed |= !differs && *text != next;
            *text = next;
            if needs_bin {
                *text = editor::add_missing_field(text, &claim.key, "bin", "gh-aw")?;
            }
        }
        let clean = !differs && !missing_bin && !marker_changed && !record_changed;
        self.checks.push((clean, format!(
            "{status}: {} {}:{:?} mode={mode} recorded={} current={} configured={} marker_changed={marker_changed} record_changed={record_changed}",
            claim.owner, claim.path, claim.key, shown(recorded), shown(current.as_ref()), shown(configured)
        )));
        Ok(())
    }
}

fn verify_candidate(
    path: &str,
    text: &mut String,
    records: &[Claim],
    old: &[Claim],
) -> Result<bool, SyncError> {
    let original_len = text.len();
    let project = |c: &&Claim| c.path == path && c.owner == "project";
    let targets = records.iter().filter(project);
    if let Some(claim) = targets.clone().chain(old.iter().filter(project)).next() {
        let mut format = crate::config::setting_format(path, claim.format).map_err(SyncError)?;
        if format == "json" {
            for candidate in targets.clone().chain(old.iter().filter(project)) {
                if legacy_jsonc_claim_matches(text, candidate).map_err(SyncError)? {
                    format = "jsonc";
                    break;
                }
            }
            if format == "json" {
                *text = json::remove_orphans(
                    text,
                    targets.clone().map(|candidate| candidate.key.as_slice()),
                    &claim.marker_for("jsonc"),
                )
                .map_err(|error| SyncError(format!("{path}: {error}")))?;
            }
        }
        *text = match format {
            "toml" => {
                editor::remove_orphans(text, targets.map(|c| c.key.as_slice()), &claim.marker())
            }
            "jsonc" => json::remove_orphans(
                text,
                targets.map(|c| c.key.as_slice()),
                &claim.marker_for(format),
            ),
            _ => Ok(text.clone()),
        }
        .map_err(|e| SyncError(format!("{path}: {e}")))?;
    }
    let mut anchors = BTreeSet::new();
    for claim in records.iter().filter(|c| c.path == path) {
        let format = crate::config::setting_format(path, claim.format).map_err(SyncError)?;
        let key = if format == "toml" {
            claim.location(&document(path, text)?)
        } else {
            claim.key.clone()
        };
        let fail = |e: String| SyncError(format!("setting conflict at {path}:{key:?}: {e}"));
        let current = if format == "toml" {
            let doc = document(path, text)?;
            lookup(&doc, &key).and_then(|v| serde_json::to_value(v).ok())
        } else {
            let (doc, _) = json::parse(text, format == "jsonc")
                .map_err(|e| SyncError(format!("{path}: {e}")))?;
            json::lookup(&doc, &key).map(|node| node.value.clone())
        };
        let has_marker = match format {
            "toml" => editor::marked(text, &key, &claim.marker()).map_err(fail)?,
            "jsonc" => json::marked(text, &key, &claim.marker_for(format)).map_err(fail)?,
            _ => false,
        };
        if current.as_ref() != Some(&claim.last_value) || (format != "json" && !has_marker) {
            return Err(fail(
                "candidate did not preserve the managed value and marker".into(),
            ));
        }
        let anchor = match format {
            "toml" => editor::marker_offset(text, &key).map_err(fail)?,
            "jsonc" => json::marker_offset(text, &key).map_err(fail)?,
            _ => None,
        };
        if anchor.is_some() && !anchors.insert(anchor) {
            return Err(fail("multiple claims share an inline assignment".into()));
        }
    }
    Ok(original_len != text.len())
}

type Targets = BTreeSet<(String, Vec<String>)>;

fn add_project_claims(
    config: &FactoryConfig,
    claims: &mut Vec<Claim>,
) -> Result<Targets, SyncError> {
    let mut verify = Targets::new();
    for item in &config.settings {
        let key: Vec<_> = toml_edit::Key::parse(&item.key)
            .map_err(|_| SyncError(format!("invalid setting key {}", item.key)))?
            .iter()
            .map(|part| part.get().to_owned())
            .collect();
        if item.mode == SettingMode::Verify {
            verify.insert((item.file.clone(), key.clone()));
        }
        claims.push(Claim {
            owner: "project".into(),
            setting: None,
            path: item.file.clone(),
            key,
            last_value: item.value.clone(),
            format: if crate::config::setting_format(&item.file, None).map_err(SyncError)? == "json"
            {
                item.format
            } else {
                None
            },
        });
    }
    claims.sort_by(|a, b| a.target().cmp(&b.target()));
    validate_claims(claims)?;
    Ok(verify)
}

pub fn plan(
    config: &FactoryConfig,
    root: &Path,
    old: &[Claim],
    whole: &BTreeSet<String>,
    init_source: Option<&Path>,
    versions: &BTreeMap<String, semver::Version>,
) -> Result<Plan, SyncError> {
    let mode = if config.modules.toolchain.enabled() {
        crate::toolchain::MiseManagement::Managed
    } else {
        crate::toolchain::MiseManagement::Unmanaged
    };
    let migrated = migrate_toolchain_pin_records(root, old, mode)?;
    let mut claims = module_claims(config, root, init_source.is_some(), versions)?;
    let verify = add_project_claims(config, &mut claims)?;
    if mode == crate::toolchain::MiseManagement::Unmanaged {
        reject_relinquished_overlaps(old, &claims, &verify)?;
    }
    let old = migrated.as_slice();
    let mut plan = Plan::default();
    let paths: BTreeSet<_> = claims.iter().chain(old).map(|c| c.path.as_str()).collect();
    let mut names = BTreeSet::new();
    let source = init_source.or(config.source_path.as_deref());
    let active = source.and_then(|p| p.canonicalize().ok());
    for path in paths {
        let file = root.join(path);
        let before = setting_input(&file, path, &mut names, whole, source, active.as_deref())?;
        let mut text = match &before {
            Some(bytes) => String::from_utf8(bytes.clone())
                .map_err(|_| SyncError(format!("invalid UTF-8 in {path}")))?,
            None if MISE_CONFIGS.contains(&path)
                && config.modules.toolchain.enabled()
                && claims
                    .iter()
                    .any(|claim| claim.path == path && claim.owner == "toolchain") =>
            {
                String::new()
            }
            None if path == DIST
                && init_source.is_some()
                && claims
                    .iter()
                    .any(|c| c.path == path && c.owner == "release")
                && !claims
                    .iter()
                    .any(|c| c.path == path && c.owner == "project") =>
            {
                include_str!("../modules/github-release-execution/assets/dist-workspace.toml")
                    .to_owned()
            }
            None if !claims.iter().any(|c| c.path == path) => {
                for prior in old.iter().filter(|c| c.path == path) {
                    plan.checks.push((
                        false,
                        format!(
                            "relinquishment: {} {path}:{:?} file absent; remove record",
                            prior.owner, prior.key
                        ),
                    ));
                }
                continue;
            }
            None => return Err(SyncError(format!("missing required regular file {path}"))),
        };
        let managed = |c: &Claim| !verify.contains(&(c.path.clone(), c.key.clone()));
        let same = |a: &Claim, b: &Claim| a.target() == b.target() && a.owner == b.owner;
        let fail = |c: &Claim, e: String| {
            SyncError(format!("setting conflict at {path}:{:?}: {e}", c.key))
        };
        for prior in old.iter().filter(|c| c.path == path) {
            if !claims.iter().any(|c| managed(c) && same(c, prior)) {
                plan.reconcile(&mut text, prior, Some(prior), "relinquish")
                    .map_err(|e| fail(prior, e))?;
            }
        }
        for claim in claims.iter().filter(|c| c.path == path) {
            let prior = old.iter().find(|c| same(c, claim));
            let mode = if managed(claim) { "managed" } else { "verify" };
            plan.reconcile(&mut text, claim, prior, mode)
                .map_err(|e| fail(claim, e))?;
            if managed(claim) {
                plan.records.push(claim.clone());
            }
        }
        if verify_candidate(path, &mut text, &plan.records, old)? {
            plan.checks.push((
                false,
                format!("local drift: {path} contains an orphan project marker"),
            ));
        }
        if before.as_deref() != Some(text.as_bytes()) {
            if let Some(bytes) = before {
                plan.before.insert(path.into(), bytes);
            }
            plan.after.insert(path.into(), text.into_bytes());
        }
    }
    crate::toolchain::plan_mise_with_settings(
        root,
        crate::toolchain::MiseManagement::Unmanaged,
        versions,
        &plan.after,
    )?;
    Ok(plan)
}

fn reject_relinquished_overlaps(
    old: &[Claim],
    claims: &[Claim],
    verify: &Targets,
) -> Result<(), SyncError> {
    for pin in old
        .iter()
        .filter(|claim| claim.owner != "project" && MISE_CONFIGS.contains(&claim.path.as_str()))
    {
        if claims.iter().any(|claim| {
            claim.owner == "project"
                && !verify.contains(&(claim.path.clone(), claim.key.clone()))
                && claim.path == pin.path
                && (claim.key.starts_with(&pin.key) || pin.key.starts_with(&claim.key))
        }) {
            return Err(SyncError(format!(
                "project setting overlaps relinquished pin {}:{:?}; complete a separate ownership handoff before managing this pin",
                pin.path, pin.key
            )));
        }
    }
    Ok(())
}

fn setting_input(
    file: &Path,
    path: &str,
    names: &mut BTreeSet<String>,
    whole: &BTreeSet<String>,
    source: Option<&Path>,
    active: Option<&Path>,
) -> Result<Option<Vec<u8>>, SyncError> {
    if !names.insert(path.to_lowercase())
        || whole.iter().any(|name| name.eq_ignore_ascii_case(path))
        || source == Some(file)
        || active.is_some_and(|p| file.canonicalize().as_ref().is_ok_and(|f| f == p))
    {
        return Err(SyncError(format!(
            "conflicting setting ownership at {path}"
        )));
    }
    let before = read_regular(file)?;
    #[cfg(unix)]
    if before.is_some() {
        use std::os::unix::fs::MetadataExt;
        let metadata = file
            .metadata()
            .map_err(|e| SyncError(format!("{path}: {e}")))?;
        if metadata.nlink() > 1 {
            return Err(SyncError(format!(
                "alternate names for setting file {path}"
            )));
        }
    }
    Ok(before)
}

#[cfg(test)]
mod toolchain_tests {
    use super::*;
    use crate::toolchain::MiseManagement;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "acme-pin-ownership-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn pin(owner: &str) -> Claim {
        Claim {
            owner: owner.into(),
            setting: Some("changie".into()),
            path: "mise.toml".into(),
            key: vec!["tools".into(), "changie".into()],
            last_value: "1.27.0".into(),
            format: None,
        }
    }

    #[test]
    fn actionlint_claim_is_shared_and_requires_enabled_toolchain_management() {
        let root = Root::new();
        let source = include_str!("../tests/fixtures/factory-no-release.toml");
        let config = FactoryConfig::from_toml(source).unwrap();
        let versions = BTreeMap::from([("actionlint".to_owned(), semver::Version::new(1, 7, 12))]);

        let claims = module_claims(&config, &root.0, false, &versions).unwrap();
        let actionlint: Vec<_> = claims
            .iter()
            .filter(|claim| claim.key == ["tools", "actionlint"])
            .collect();
        assert_eq!(actionlint.len(), 1);
        assert_eq!(actionlint[0].owner, "toolchain");
        assert_eq!(actionlint[0].last_value, "1.7.12");
        assert_eq!(
            actionlint[0].marker(),
            "# Managed by Acme. The enabled agent modules require this version."
        );
        actionlint[0].validate().unwrap();

        let enabled_plan = plan(&config, &root.0, &[], &BTreeSet::new(), None, &versions).unwrap();
        assert_eq!(enabled_plan.records.len(), 1);
        assert!(enabled_plan.after.contains_key("mise.toml"));

        let disabled = FactoryConfig::from_toml(&source.replace(
            "[acme.modules.toolchain]\nenabled = true",
            "[acme.modules.toolchain]\nenabled = false",
        ))
        .unwrap();
        assert!(
            module_claims(&disabled, &root.0, false, &versions)
                .unwrap()
                .is_empty()
        );
        let disabled_plan =
            plan(&disabled, &root.0, &[], &BTreeSet::new(), None, &versions).unwrap();
        assert!(disabled_plan.after.is_empty());
        assert!(disabled_plan.records.is_empty());
    }

    #[test]
    fn toolchain_claim_transfer_preserves_native_bytes() {
        let root = Root::new();
        let source = "# Authored tools\n[tools]\n\
                      # Managed by Acme. The changie release-intent integration requires this version.\n\
                      changie = { version = \"1.27.0\", extra = true }\njust = \"1.0.0\"\n";
        fs::write(root.0.join("mise.toml"), source).unwrap();
        let publishing = Claim {
            owner: "release".into(),
            setting: Some("dispatch-releases".into()),
            path: "dist-workspace.toml".into(),
            key: vec!["dist".into(), "dispatch-releases".into()],
            last_value: true.into(),
            format: None,
        };
        let records = vec![publishing.clone(), pin("release_intent")];
        let migrated =
            migrate_toolchain_pin_records(&root.0, &records, MiseManagement::Managed).unwrap();
        assert_eq!(migrated[0], publishing);
        assert_eq!(migrated[1].owner, "toolchain");
        assert_eq!(migrated[1].marker(), records[1].marker());
        assert_eq!(
            fs::read_to_string(root.0.join("mise.toml")).unwrap(),
            source
        );
    }

    #[test]
    fn disabled_toolchain_removes_only_the_record_and_marker() {
        let root = Root::new();
        let marker = pin("toolchain").marker();
        let expected = "# Keep native pins and comments\n[tools]\n# Mine\n\
                        changie = { version = \"1.27.0\", extra = true } # keep\njust = \"1\"\n";
        let source = expected.replace("changie =", &format!("{marker}\nchangie ="));
        let config = FactoryConfig::from_toml(&format!(
            "[acme]\nschema_version = 2\nversion = '{}'\nrepository = 'owner/project'\n[acme.modules]\n",
            env!("CARGO_PKG_VERSION")
        ))
        .unwrap();
        for owner in ["toolchain", "release_intent"] {
            fs::write(root.0.join("mise.toml"), &source).unwrap();
            let plan = plan(
                &config,
                &root.0,
                &[pin(owner)],
                &BTreeSet::new(),
                None,
                &BTreeMap::new(),
            )
            .unwrap();
            assert!(plan.records.is_empty());
            assert_eq!(plan.after["mise.toml"], expected.as_bytes(), "{owner}");
        }
    }

    #[test]
    fn toolchain_relinquishment_rejects_changed_or_missing_owned_pins() {
        let root = Root::new();
        let records = vec![pin("toolchain")];
        for source in ["[tools]\n", "[tools]\nchangie = \"1.26.0\"\n"] {
            fs::write(root.0.join("mise.toml"), source).unwrap();
            let error = migrate_toolchain_pin_records(&root.0, &records, MiseManagement::Unmanaged)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("mise.toml") && error.contains("handoff"),
                "{error}"
            );
            assert_eq!(
                fs::read_to_string(root.0.join("mise.toml")).unwrap(),
                source
            );
        }
        fs::remove_file(root.0.join("mise.toml")).unwrap();
        assert!(
            migrate_toolchain_pin_records(&root.0, &records, MiseManagement::Unmanaged).is_err()
        );
    }

    #[test]
    fn toolchain_disable_rejects_overlapping_project_pin_claims() {
        let root = Root::new();
        let source = "# Keep native pins and comments\n[tools]\nchangie = \"1.27.0\"\n";
        fs::write(root.0.join("mise.toml"), source).unwrap();
        for (key, value) in [
            ("tools.changie", "'1.27.0'"),
            ("tools", "{ changie = '1.27.0' }"),
        ] {
            let config = FactoryConfig::from_toml(&format!(
                "[acme]\nschema_version = 2\nversion = '{}'\nrepository = 'owner/project'\n\
                 [acme.modules]\n[[acme.settings]]\nfile = 'mise.toml'\nkey = '{key}'\nmode = 'managed'\nvalue = {value}\n",
                env!("CARGO_PKG_VERSION")
            )).unwrap();
            let error = plan(
                &config,
                &root.0,
                &[pin("toolchain")],
                &BTreeSet::new(),
                None,
                &BTreeMap::new(),
            )
            .err()
            .expect("project pin claim must require a separate handoff")
            .to_string();
            assert!(
                error.contains("overlap") && error.contains("handoff"),
                "{error}"
            );
            assert_eq!(
                fs::read_to_string(root.0.join("mise.toml")).unwrap(),
                source
            );
        }
    }

    #[test]
    fn toolchain_migration_rejects_unsafe_records() {
        let root = Root::new();
        let mut record = pin("toolchain");
        record.path = "../mise.toml".into();
        assert!(
            migrate_toolchain_pin_records(&root.0, &[record], MiseManagement::Managed).is_err()
        );
    }
}
