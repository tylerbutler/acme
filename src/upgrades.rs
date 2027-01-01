use crate::FactoryConfig;
use crate::render::{SyncError, read_regular, staged_replace, verify_snapshot};
use semver::Version;
use serde::Deserialize;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use toml_edit::{DocumentMut, Item, Key, Table};

mod source;

const MANUAL_GUIDE: &str = "docs/adoption.md#manual-migration-from-schema-1-to-2";
const BUNDLED: &[(&str, &str)] = &[
    (
        "0.14.0-release-intent.toml",
        include_str!("../migrations/0.14.0-release-intent.toml"),
    ),
    (
        "0.15.0-issue-coverage.toml",
        include_str!("../migrations/0.15.0-issue-coverage.toml"),
    ),
    (
        "0.16.0-issue-schedule.toml",
        include_str!("../migrations/0.16.0-issue-schedule.toml"),
    ),
    (
        "0.17.0-issue-workflow.toml",
        include_str!("../migrations/0.17.0-issue-workflow.toml"),
    ),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRecord {
    last_version: String,
    summary: String,
    change: Vec<RawChange>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChange {
    remove: Option<String>,
    rename: Option<String>,
    replace: Option<String>,
    ask: Option<String>,
    notice: Option<String>,
    when: Option<String>,
    from: Option<toml::Value>,
    to: Option<toml::Value>,
    message: Option<String>,
}

struct Record {
    name: String,
    last_version: Version,
    changes: Vec<Change>,
}

struct Change {
    when: Option<Vec<String>>,
    operation: Operation,
}

enum Operation {
    Remove(Vec<String>),
    Rename(Vec<String>, Vec<String>),
    Replace(Vec<String>, toml::Value, toml::Value),
    Ask(Vec<String>, String),
    Notice(String),
}

fn key(path: &str) -> Result<Vec<String>, String> {
    Key::parse(path)
        .map(|keys| keys.into_iter().map(|key| key.get().to_owned()).collect())
        .map_err(|_| format!("invalid upgrade path {path:?}"))
}

impl TryFrom<RawChange> for Change {
    type Error = String;

    fn try_from(raw: RawChange) -> Result<Self, String> {
        let count = [
            raw.remove.is_some(),
            raw.rename.is_some(),
            raw.replace.is_some(),
            raw.ask.is_some(),
            raw.notice.is_some(),
        ]
        .into_iter()
        .filter(|present| *present)
        .count();
        if count != 1 {
            return Err("each change must have exactly one operation".into());
        }
        let invalid = || "invalid fields for upgrade operation".to_owned();
        let operation = match raw {
            RawChange {
                remove: Some(path),
                from: None,
                to: None,
                message: None,
                ..
            } => Operation::Remove(key(&path)?),
            RawChange {
                rename: Some(path),
                from: None,
                to: Some(toml::Value::String(to)),
                message: None,
                ..
            } => {
                let path = key(&path)?;
                let to = key(&to)?;
                if path.starts_with(&to) || to.starts_with(&path) {
                    return Err("rename paths must not overlap".into());
                }
                Operation::Rename(path, to)
            }
            RawChange {
                replace: Some(path),
                from: Some(from),
                to: Some(to),
                message: None,
                ..
            } => Operation::Replace(key(&path)?, from, to),
            RawChange {
                ask: Some(path),
                from: None,
                to: None,
                message: Some(message),
                ..
            } if !message.trim().is_empty() => Operation::Ask(key(&path)?, message),
            RawChange {
                notice: Some(message),
                from: None,
                to: None,
                message: None,
                ..
            } if !message.trim().is_empty() => Operation::Notice(message),
            _ => return Err(invalid()),
        };
        Ok(Self {
            when: raw.when.as_deref().map(key).transpose()?,
            operation,
        })
    }
}

fn records(sources: &[(&str, &str)]) -> Result<Vec<Record>, String> {
    let mut records = sources
        .iter()
        .map(|(name, input)| {
            let raw: RawRecord = toml::from_str(input).map_err(|error| error.to_string())?;
            let version = Version::parse(&raw.last_version).map_err(|error| error.to_string())?;
            if !version.pre.is_empty()
                || !version.build.is_empty()
                || raw.summary.trim().is_empty()
                || raw.change.is_empty()
            {
                return Err(format!("invalid upgrade record {name}"));
            }
            Ok(Record {
                name: (*name).to_owned(),
                last_version: version,
                changes: raw
                    .change
                    .into_iter()
                    .map(Change::try_from)
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    records.sort_by(|left, right| {
        left.last_version
            .cmp_precedence(&right.last_version)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(records)
}

fn lookup<'a>(item: &'a Item, path: &[String]) -> Option<&'a Item> {
    path.iter().try_fold(item, |item, key| {
        item.as_table_like()?
            .get(key)
            .filter(|item| !item.is_none())
    })
}

fn parent_mut<'a>(
    item: &'a mut Item,
    path: &[String],
    create: bool,
) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    let mut item = item;
    for key in path {
        let table = item
            .as_table_like_mut()
            .ok_or("upgrade path crosses a value or array")?;
        if create && !table.contains_key(key) {
            let mut child = Table::new();
            child.set_implicit(true);
            table.insert(key, Item::Table(child));
        }
        item = table.get_mut(key).ok_or("missing upgrade parent")?;
    }
    item.as_table_like_mut()
        .ok_or_else(|| "upgrade path crosses a value or array".into())
}

fn location(path: &[String]) -> String {
    path.iter()
        .map(|part| Key::new(part).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

fn rendered_value(value: &toml::Value) -> Result<toml_edit::Value, String> {
    let document = format!("value = {value}")
        .parse::<DocumentMut>()
        .map_err(|error| error.to_string())?;
    document["value"]
        .as_value()
        .cloned()
        .ok_or_else(|| "upgrade replacement is not a value".into())
}

#[derive(Default)]
struct Conversion {
    text: String,
    lines: Vec<String>,
    missing: Vec<String>,
    notices: bool,
}

fn convert(
    input: &str,
    target: &Version,
    records: &[Record],
) -> Result<Option<Conversion>, String> {
    let mut document = input
        .parse::<DocumentMut>()
        .map_err(|_| "failed to parse factory TOML: invalid TOML document".to_owned())?;
    let namespace = document
        .get("acme")
        .filter(|item| item.is_table_like())
        .ok_or("missing [acme] configuration")?;
    if namespace.get("schema_version").and_then(Item::as_integer) != Some(2) {
        return Err(format!(
            "config upgrades require acme.schema_version = 2; use the manual guide at {MANUAL_GUIDE}"
        ));
    }
    let pin = namespace
        .get("version")
        .and_then(Item::as_str)
        .ok_or("acme.version requires a concrete SemVer pin")?;
    let version = Version::parse(pin).map_err(|_| "invalid acme.version SemVer pin")?;
    match version.cmp_precedence(target) {
        std::cmp::Ordering::Equal => return Ok(None),
        std::cmp::Ordering::Greater => {
            return Err(format!(
                "acme.version {version} is newer than running acme {target}; downgrades are not supported"
            ));
        }
        std::cmp::Ordering::Less => {}
    }
    if version.cmp_precedence(&Version::new(0, 14, 0)).is_lt() {
        let guidance = format!(
            "acme.version {version} is unsupported for upgrades; use the manual guide at {MANUAL_GUIDE}"
        );
        FactoryConfig::from_toml(input).map_err(|error| format!("{error}\n{guidance}"))?;
        return Err(guidance);
    }
    let mut result = Conversion::default();
    result.lines.push(format!("from {version} to {target}"));
    let mut base = version.clone();
    base.pre = semver::Prerelease::EMPTY;
    base.build = semver::BuildMetadata::EMPTY;
    let dev_boundary = (version.pre.as_str() == "dev" || version.pre.as_str().starts_with("dev."))
        .then(|| {
            records
                .iter()
                .filter(|record| record.last_version.cmp_precedence(&base).is_lt())
                .map(|record| &record.last_version)
                .max()
        })
        .flatten();
    for record in records.iter().filter(|record| {
        !record.last_version.cmp_precedence(&version).is_lt()
            || dev_boundary == Some(&record.last_version)
    }) {
        for change in &record.changes {
            apply_change(&mut document["acme"], change, &mut result)?;
        }
    }
    let old_decor = document["acme"]["version"]
        .as_value()
        .ok_or("invalid acme.version")?
        .decor()
        .clone();
    let mut pin = toml_edit::Value::from(target.to_string());
    *pin.decor_mut() = old_decor;
    document["acme"]["version"] = Item::Value(pin);
    result.text = source::preserve(input, &document.to_string())?;
    if result.missing.is_empty() {
        FactoryConfig::from_toml(&result.text)
            .map_err(|error| format!("upgraded config is invalid; no files changed: {error}"))?;
    }
    Ok(Some(result))
}

fn apply_change(
    namespace: &mut Item,
    change: &Change,
    result: &mut Conversion,
) -> Result<(), String> {
    if change
        .when
        .as_ref()
        .is_some_and(|path| lookup(namespace, path).is_none())
    {
        return Ok(());
    }
    match &change.operation {
        Operation::Remove(path) => {
            if lookup(namespace, path).is_some() {
                let (leaf, parents) = path.split_last().ok_or("empty upgrade path")?;
                parent_mut(namespace, parents, false)?.remove(leaf);
                result.lines.push(format!("removed  {}", location(path)));
            }
        }
        Operation::Rename(path, to) => {
            if lookup(namespace, path).is_some() {
                if lookup(namespace, to).is_some() {
                    return Err(format!(
                        "rename conflict: both {} and {} exist; no files changed",
                        location(path),
                        location(to)
                    ));
                }
                let (leaf, parents) = path.split_last().ok_or("empty upgrade path")?;
                let parent = parent_mut(namespace, parents, false)?;
                let old_key = parent.key(leaf).ok_or("missing rename key")?.clone();
                let value = parent.remove(leaf).ok_or("missing rename source")?;
                let (leaf, parents) = to.split_last().ok_or("empty upgrade path")?;
                let parent = parent_mut(namespace, parents, true)?;
                parent.insert(leaf, value);
                let mut new_key = parent.key_mut(leaf).ok_or("missing rename destination")?;
                *new_key.leaf_decor_mut() = old_key.leaf_decor().clone();
                *new_key.dotted_decor_mut() = old_key.dotted_decor().clone();
                result
                    .lines
                    .push(format!("renamed  {} -> {}", location(path), location(to)));
            }
        }
        Operation::Replace(path, from, to) => {
            if let Some(value) = lookup(namespace, path) {
                let mut wrapper = DocumentMut::new();
                wrapper["value"] = value.clone();
                let decoded: toml::Value = toml::from_str(&wrapper.to_string())
                    .map_err(|_| "replace requires a TOML value")?;
                if decoded.get("value") == Some(from) {
                    let mut replacement = rendered_value(to)?;
                    if let Some(old) = value.as_value() {
                        *replacement.decor_mut() = old.decor().clone();
                    }
                    let (leaf, parents) = path.split_last().ok_or("empty upgrade path")?;
                    *parent_mut(namespace, parents, false)?
                        .get_mut(leaf)
                        .ok_or("missing replacement setting")? = Item::Value(replacement);
                    result
                        .lines
                        .push(format!("replaced {}: {from} -> {to}", location(path)));
                }
            }
        }
        Operation::Ask(path, message) => {
            if lookup(namespace, path).is_none() {
                result
                    .missing
                    .push(format!("{}: {message}", location(path)));
            }
        }
        Operation::Notice(message) => {
            result.lines.push(format!("notice   {message}"));
            result.notices = true;
        }
    }
    Ok(())
}

/// Plan a config upgrade before normal sync validates generated outputs.
pub struct ConfigUpgrade {
    path: PathBuf,
    before: Vec<u8>,
    conversion: Option<Conversion>,
}

impl ConfigUpgrade {
    pub fn load(path: &Path) -> Result<Self, SyncError> {
        let path = std::path::absolute(path).map_err(|error| SyncError(error.to_string()))?;
        if path.components().any(|part| part == Component::ParentDir) {
            return Err(SyncError(
                "config path must not contain parent (..) components".into(),
            ));
        }
        let path = crate::render::resolve_os_root_alias(&path);
        if path.parent().is_none() {
            return Err(SyncError("config path must name a regular file".into()));
        }
        let before = read_regular(&path)?
            .ok_or_else(|| SyncError(format!("missing config file: {}", path.display())))?;
        let input = std::str::from_utf8(&before)
            .map_err(|_| SyncError("config file must be UTF-8".into()))?;
        let records = records(BUNDLED).map_err(SyncError)?;
        let target = Version::parse(env!("CARGO_PKG_VERSION")).expect("binary SemVer");
        let conversion = convert(input, &target, &records).map_err(SyncError)?;
        Ok(Self {
            path,
            before,
            conversion,
        })
    }

    #[must_use]
    pub const fn is_pending(&self) -> bool {
        self.conversion.is_some()
    }

    #[must_use]
    pub fn needs_input(&self) -> bool {
        self.conversion
            .as_ref()
            .is_some_and(|result| !result.missing.is_empty())
    }

    fn write(&self) -> Result<(), SyncError> {
        if let Some(result) = &self.conversion {
            verify_snapshot(&self.path, Some(&self.before))?;
            staged_replace(&self.path, result.text.as_bytes())?;
        }
        Ok(())
    }

    fn config(&self) -> Result<FactoryConfig, SyncError> {
        let text = self.conversion.as_ref().map_or_else(
            || std::str::from_utf8(&self.before).expect("validated UTF-8"),
            |result| &result.text,
        );
        let mut config =
            FactoryConfig::from_toml(text).map_err(|error| SyncError(error.to_string()))?;
        config.source_path = Some(self.path.clone());
        Ok(config)
    }

    pub fn apply(&self, check: bool) -> Result<FactoryConfig, SyncError> {
        if self.is_pending() {
            if check {
                return Err(SyncError(
                    "config upgrade pending; run acme sync after review.".into(),
                ));
            }
            self.write()?;
            if self.needs_input() {
                return Err(SyncError(
                    "add the missing settings, then run acme sync again.".into(),
                ));
            }
        }
        self.config()
    }
}

impl fmt::Display for ConfigUpgrade {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(result) = &self.conversion {
            writeln!(
                formatter,
                "Upgrading {} {}",
                self.path.display(),
                result.lines[0]
            )?;
            for line in &result.lines[1..] {
                writeln!(formatter, "  {line}")?;
            }
            if result.notices {
                writeln!(
                    formatter,
                    "Copy the notices into the PR description. The diff does not show them."
                )?;
            }
            for missing in &result.missing {
                writeln!(formatter, "  missing {missing}")?;
            }
        }
        Ok(())
    }
}

pub(crate) fn upgrade_hint(input: &str) -> bool {
    let Ok(document) = input.parse::<DocumentMut>() else {
        return false;
    };
    let Some(namespace) = document.get("acme") else {
        return false;
    };
    let Some(pin) = namespace.get("version").and_then(Item::as_str) else {
        return false;
    };
    namespace.get("schema_version").and_then(Item::as_integer) == Some(2) && is_upgradable_pin(pin)
}

pub(crate) fn is_upgradable_pin(pin: &str) -> bool {
    let target = Version::parse(env!("CARGO_PKG_VERSION")).expect("binary SemVer");
    Version::parse(pin).is_ok_and(|pin| {
        !pin.cmp_precedence(&Version::new(0, 14, 0)).is_lt() && pin.cmp_precedence(&target).is_lt()
    })
}

#[cfg(test)]
mod tests;
