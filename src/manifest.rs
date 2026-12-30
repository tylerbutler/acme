use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Eq, PartialEq)]
pub struct ModuleManifest {
    pub name: String,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
    pub gate: String,
    pub map: Option<ModuleMap>,
    pub labels: Vec<LabelDefinition>,
    pub dependencies: BTreeMap<String, semver::Version>,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModuleMap {
    pub input: String,
    pub output: String,
    pub trigger: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LabelDefinition {
    pub name: String,
    pub color: String,
    pub description: String,
}

impl LabelDefinition {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.name.is_empty()
            || self.name.chars().count() > 50
            || self.name.trim() != self.name
            || self.name.chars().any(char::is_control)
        {
            return Err(
                "name must contain 1..50 characters without edge whitespace or control characters",
            );
        }
        if self.color.len() != 6 || !self.color.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("color must contain exactly six hexadecimal digits");
        }
        if self.description.trim().is_empty()
            || self.description.chars().count() > 100
            || self.description.chars().any(char::is_control)
        {
            return Err("description must contain 1..100 characters without control characters");
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModuleManifest {
    name: String,
    needs: Vec<String>,
    provides: Vec<String>,
    gate: String,
    // Serde also accepts positional arrays for structs. Require a named table here.
    map: Option<toml::Table>,
    #[serde(default)]
    labels: Vec<LabelDefinition>,
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
}

impl ModuleManifest {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ManifestError> {
        let path = path.as_ref();
        let input = fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::from_toml(&input)
    }
}

pub fn resolve_dependencies<'a>(
    config: &crate::FactoryConfig,
    manifests: impl IntoIterator<Item = &'a ModuleManifest>,
) -> Result<BTreeMap<String, semver::Version>, String> {
    use crate::config::{ReleaseImplementation, ReleaseIntentImplementation};
    let mut requests: BTreeMap<&str, BTreeMap<&str, &semver::Version>> = BTreeMap::new();
    for manifest in manifests {
        let selected = match manifest.name.as_str() {
            "release_intent" => config
                .modules
                .release_intent
                .as_ref()
                .filter(|module| module.enabled)
                .map(|module| match module.implementation() {
                    ReleaseIntentImplementation::Changie => "changie",
                    ReleaseIntentImplementation::Trellis => "trellis",
                }),
            "github-release-execution" if config.modules.release.enabled() => {
                match config.modules.release.implementation() {
                    Some(ReleaseImplementation::CargoDist) => Some("cargo-dist"),
                    Some(ReleaseImplementation::Trellis) => Some("trellis"),
                    Some(ReleaseImplementation::RustCoordinated) | None => None,
                }
            }
            _ => None,
        };
        if let Some(tool) = selected {
            if !manifest.dependencies.contains_key(tool) {
                return Err(format!(
                    "module {} requires a {tool} dependency in =X.Y.Z syntax",
                    manifest.name
                ));
            }
        }
        if crate::agent_catalog::agent_modules()
            .iter()
            .any(|module| module.module.name() == manifest.name)
            && !manifest.dependencies.contains_key("gh-aw")
        {
            return Err(format!(
                "module {} requires a gh-aw dependency in =X.Y.Z syntax",
                manifest.name
            ));
        }
        for (tool, version) in &manifest.dependencies {
            if (manifest.name == "release_intent" && matches!(tool.as_str(), "changie" | "trellis")
                || manifest.name == "github-release-execution"
                    && matches!(tool.as_str(), "cargo-dist" | "trellis"))
                && selected != Some(tool.as_str())
                || manifest.name == "github-release-execution"
                    && matches!(tool.as_str(), "cargo-zigbuild" | "zig")
                    && !config.modules.release.zigbuild_selected()
            {
                continue;
            }
            requests
                .entry(tool)
                .or_default()
                .insert(&manifest.name, version);
        }
    }
    let mut resolved: BTreeMap<String, semver::Version> = requests
        .into_iter()
        .map(|(tool, consumers)| {
            let first = *consumers.values().next().expect("nonempty request group");
            if consumers.values().any(|version| *version != first) {
                let details = consumers
                    .iter()
                    .map(|(module, version)| format!("{module} ={version}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "conflicting dependencies for tool {tool}: {details}"
                ));
            }
            Ok((tool.to_owned(), first.clone()))
        })
        .collect::<Result<_, _>>()?;
    if crate::release_intent::preparation_enabled(config) {
        resolved.insert(
            crate::toolchain::ACME.into(),
            semver::Version::parse(&config.version).map_err(|error| {
                format!("invalid acme.version for release preparation: {error}")
            })?,
        );
    }
    Ok(resolved)
}

pub(crate) fn builtin_version(module: &str, tool: &str) -> &'static str {
    static VERSIONS: std::sync::LazyLock<BTreeMap<(String, String), String>> =
        std::sync::LazyLock::new(|| {
            crate::builtin_modules()
                .iter()
                .flat_map(|module| {
                    let manifest = module.manifest().expect("valid embedded module manifest");
                    manifest
                        .dependencies
                        .into_iter()
                        .map(move |(tool, version)| {
                            ((manifest.name.clone(), tool), version.to_string())
                        })
                })
                .collect()
        });
    VERSIONS
        .get(&(module.to_owned(), tool.to_owned()))
        .expect("required dependency is declared in the embedded module manifest")
}

impl ModuleManifest {
    pub fn from_toml(input: &str) -> Result<Self, ManifestError> {
        let parsed: RawModuleManifest = toml::from_str(input).map_err(ManifestError::Parse)?;
        let dependencies = parsed
            .dependencies
            .into_iter()
            .map(|(tool, requirement)| {
                let invalid = || ManifestError::Dependency {
                    module: parsed.name.clone(),
                    tool: tool.clone(),
                    requirement: requirement.to_string(),
                };
                let requirement = requirement.as_str().ok_or_else(invalid)?;
                if tool.trim().is_empty() || requirement.chars().any(char::is_whitespace) {
                    return Err(invalid());
                }
                let version = requirement
                    .strip_prefix('=')
                    .and_then(|version| semver::Version::parse(version).ok())
                    .ok_or_else(invalid)?;
                Ok((tool, version))
            })
            .collect::<Result<_, ManifestError>>()?;
        let manifest = Self {
            name: parsed.name,
            needs: parsed.needs,
            provides: parsed.provides,
            gate: parsed.gate,
            map: parsed
                .map
                .map(toml::Table::try_into)
                .transpose()
                .map_err(ManifestError::Parse)?,
            labels: parsed.labels,
            dependencies,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), ManifestError> {
        for (field, value) in [("name", self.name.as_str()), ("gate", self.gate.as_str())] {
            if value.trim().is_empty() {
                return Err(ManifestError::EmptyValue(field));
            }
        }

        for (field, values) in [("needs", &self.needs), ("provides", &self.provides)] {
            if values.iter().any(|value| value.trim().is_empty()) {
                return Err(ManifestError::EmptyValue(field));
            }
        }
        if let Some(map) = &self.map {
            for (field, value) in [
                ("map.input", &map.input),
                ("map.output", &map.output),
                ("map.trigger", &map.trigger),
            ] {
                if value.trim().is_empty()
                    || value.contains(char::is_control)
                    || value.contains(['\u{2028}', '\u{2029}'])
                {
                    return Err(ManifestError::InvalidMap(field));
                }
            }
        }
        for label in &self.labels {
            label
                .validate()
                .map_err(|reason| ManifestError::InvalidLabel {
                    module: self.name.clone(),
                    label: label.name.clone(),
                    reason,
                })?;
        }

        Ok(())
    }
}

#[derive(Debug)]
pub enum ManifestError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Parse(toml::de::Error),
    EmptyValue(&'static str),
    InvalidMap(&'static str),
    InvalidLabel {
        module: String,
        label: String,
        reason: &'static str,
    },
    Dependency {
        module: String,
        tool: String,
        requirement: String,
    },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(
                    f,
                    "failed to read module manifest {}: {source}",
                    path.display()
                )
            }
            Self::Parse(source) => write!(f, "failed to parse module manifest TOML: {source}"),
            Self::EmptyValue(field) => {
                write!(f, "module manifest field {field} must not be empty")
            }
            Self::InvalidMap(field) => {
                write!(
                    f,
                    "module manifest field {field} must be nonblank single-line text"
                )
            }
            Self::InvalidLabel {
                module,
                label,
                reason,
            } => {
                write!(f, "module {module} label {label:?}: {reason}")
            }
            Self::Dependency {
                module,
                tool,
                requirement,
            } => write!(
                f,
                "module {module} tool {tool:?}: expected =X.Y.Z (full exact SemVer), got {requirement:?}"
            ),
        }
    }
}

impl Error for ManifestError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::EmptyValue(_)
            | Self::InvalidMap(_)
            | Self::InvalidLabel { .. }
            | Self::Dependency { .. } => None,
        }
    }
}
