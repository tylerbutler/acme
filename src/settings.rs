mod editor;

use crate::FactoryConfig;
use crate::config::{ReleaseImplementation, ReleaseIntentImplementation, SettingMode};
use crate::release_intent::MISE_CONFIGS;
use crate::render::{SyncError, read_regular};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const TRELLIS: &str = "github:tylerbutler/trellis";
const DIST: &str = "dist-workspace.toml";
const CARGO: &str = "Cargo.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    setting: Option<String>,
    pub path: String,
    key: Vec<String>,
    last_value: Value,
}

impl Claim {
    fn target(&self) -> (&str, &[String]) {
        (&self.path, &self.key)
    }

    fn marker(&self) -> String {
        let source = match self.setting.as_deref() {
            None => "the matching [[acme.settings]] entry".to_owned(),
            Some(name) if self.owner == "release" => {
                return format!("# Managed by Acme. The cargo-dist integration requires {name}.");
            }
            Some(name) => format!("acme.modules.{}.settings.{name}", self.owner),
        };
        format!(
            "# Managed by Acme. Edit {source} in the factory config (default: factory/factory.toml)."
        )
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
        if !crate::config::valid_setting_path(path) {
            return Err(SyncError(format!("unsafe setting path {path:?}")));
        }
        let valid = match (self.owner.as_str(), self.setting.as_deref()) {
            ("project", None) => !self.key.is_empty() && valid_value(&self.last_value),
            ("release_intent", Some(name @ ("trellis" | "changie")))
            | ("release", Some(name @ "cargo-dist")) => {
                MISE_CONFIGS.contains(&path)
                    && (self.key == ["tools", name]
                        || name == "trellis" && self.key == ["tools", TRELLIS])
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
    for claim in claims {
        claim.validate()?;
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

fn module_claims(config: &FactoryConfig, root: &Path, init: bool) -> Result<Vec<Claim>, SyncError> {
    let mut claims = Vec::new();
    let mut mise_path = None;
    if let Some(module) = config.modules.release_intent.as_ref().filter(|m| m.enabled) {
        let (path, doc) =
            crate::release_intent::read_mise(root, &BTreeMap::new()).map_err(SyncError)?;
        mise_path = Some(path);
        let (name, version) = match module.implementation {
            ReleaseIntentImplementation::Changie => ("changie", &module.settings.changie),
            ReleaseIntentImplementation::Trellis => ("trellis", &module.settings.trellis),
        };
        let key = if name == "trellis" && doc.get("tools").and_then(|v| v.get(TRELLIS)).is_some() {
            if doc["tools"].get(name).is_some() {
                return Err(SyncError(
                    "mise config must not define both trellis tool identifiers".into(),
                ));
            }
            TRELLIS
        } else {
            name
        };
        claims.push(Claim {
            owner: "release_intent".into(),
            setting: Some(name.into()),
            path: path.into(),
            key: vec!["tools".into(), key.into()],
            last_value: version
                .clone()
                .ok_or_else(|| {
                    SyncError(format!(
                        "missing acme.modules.release_intent.settings.{name}"
                    ))
                })?
                .into(),
        });
    }
    if config.modules.release.enabled
        && config.modules.release.implementation == Some(ReleaseImplementation::CargoDist)
    {
        if mise_path.is_none() {
            mise_path = crate::release_intent::read_optional_mise(root, &BTreeMap::new())
                .map_err(SyncError)?
                .map(|(path, _)| path);
        }
        if let Some(path) = mise_path {
            claims.push(Claim {
                owner: "release".into(),
                setting: Some("cargo-dist".into()),
                path: path.into(),
                key: vec!["tools".into(), "cargo-dist".into()],
                last_value: Value::from(crate::release::DIST_VERSION),
            });
        }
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
        for (name, value) in [
            (
                "cargo-dist-version",
                Value::from(crate::release::DIST_VERSION),
            ),
            ("dispatch-releases", Value::Bool(true)),
        ] {
            claims.push(Claim {
                owner: "release".into(),
                setting: Some(name.into()),
                path: DIST.into(),
                key: vec!["dist".into(), name.into()],
                last_value: value,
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
        let doc = document(&claim.path, text).map_err(|e| e.to_string())?;
        let key = claim.location(&doc);
        let current = lookup(&doc, &key)
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| e.to_string())?;
        let recorded = old.map(|c| &c.last_value);
        let configured = (mode != "relinquish").then_some(&claim.last_value);
        let differs = current.as_ref() != configured;
        let status = match mode {
            "relinquish" => "relinquishment",
            "verify" if differs => {
                self.mismatch = true;
                "verify mismatch"
            }
            "verify" => "verified",
            _ if old.is_none() => "new claim",
            _ if differs && current.as_ref() != recorded && recorded != configured => {
                "local drift and approved update"
            }
            _ if differs && current.as_ref() != recorded => "local drift",
            _ if recorded != configured => "approved update",
            _ => "current",
        };
        let mut marker_changed = false;
        let record_changed = mode != "verify" && (mode == "relinquish" || old != Some(claim));
        if mode != "verify" {
            let marker = claim.marker();
            marker_changed = editor::marked(text, &key, &marker)? != configured.is_some();
            let next = editor::edit(text, &key, configured, &marker)?;
            marker_changed |= !differs && *text != next;
            *text = next;
        }
        let clean = !differs && !marker_changed && !record_changed;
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
        *text = editor::remove_orphans(text, targets.map(|c| c.key.as_slice()), &claim.marker())
            .map_err(|e| SyncError(format!("{path}: {e}")))?;
    }
    let doc = document(path, text)?;
    let mut anchors = BTreeSet::new();
    for claim in records.iter().filter(|c| c.path == path) {
        let key = claim.location(&doc);
        let fail = |e: String| SyncError(format!("setting conflict at {path}:{key:?}: {e}"));
        if lookup(&doc, &key)
            .and_then(|v| serde_json::to_value(v).ok())
            .as_ref()
            != Some(&claim.last_value)
            || !editor::marked(text, &key, &claim.marker()).map_err(fail)?
        {
            return Err(fail(
                "candidate did not preserve the managed value and marker".into(),
            ));
        }
        if !anchors.insert(editor::marker_offset(text, &key).map_err(fail)?) {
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
) -> Result<Plan, SyncError> {
    let mut claims = module_claims(config, root, init_source.is_some())?;
    let verify = add_project_claims(config, &mut claims)?;
    let mut plan = Plan::default();
    let paths: BTreeSet<_> = claims.iter().chain(old).map(|c| c.path.as_str()).collect();
    let mut names = BTreeSet::new();
    let source = init_source.or(config.source_path.as_deref());
    let active = source.and_then(|p| p.canonicalize().ok());
    for path in paths {
        let file = root.join(path);
        if !names.insert(path.to_lowercase())
            || whole.iter().any(|name| name.eq_ignore_ascii_case(path))
            || source == Some(file.as_path())
            || active
                .as_ref()
                .is_some_and(|p| file.canonicalize().as_ref().is_ok_and(|f| f == p))
        {
            return Err(SyncError(format!(
                "conflicting setting ownership at {path}"
            )));
        }
        let before = read_regular(&file)?;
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
        let mut text = match &before {
            Some(bytes) => String::from_utf8(bytes.clone())
                .map_err(|_| SyncError(format!("invalid UTF-8 in {path}")))?,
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
    Ok(plan)
}
