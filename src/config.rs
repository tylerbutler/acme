use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

mod ci;
mod constraints;
mod review;
mod schema;
mod selection;
pub use ci::{
    CiModuleConfig, CiSettings, CiStep, ExistingCiConfig, ExistingCiManagement, GeneratedCiConfig,
    GeneratedCiManagement, GleamCiImplementation, GleamGeneratedCiConfig, RustCiImplementation,
    RustGeneratedCiConfig, TrellisCiImplementation, TrellisGeneratedCiConfig,
};
use constraints::{
    agent_secret_schema, cargo_dist_release_schema, changie_title_schema, close_flattened_variants,
    coordinated_release_schema, issue_inference_secret_schema, release_secret_schema,
    versions_schema,
};
pub use review::{
    CopilotCodeReviewConfig, ReviewEffort, ReviewImplementation, ReviewModuleConfig, ReviewSeverity,
};
pub use selection::{Module, ModuleSettings};

#[derive(Debug, Eq, Serialize)]
pub struct FactoryConfig {
    // Keep the loaded path as runtime context, not configuration.
    #[serde(skip)]
    pub(crate) source_path: Option<PathBuf>,
    pub schema_version: u32,
    pub version: String,
    pub repository: String,
    pub coordinator: CoordinatorConfig,
    pub modules: ModulesConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHubConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<ProjectSetting>,
}

impl PartialEq for FactoryConfig {
    fn eq(&self, other: &Self) -> bool {
        // The source path is runtime context. Compare only approved settings.
        self.schema_version == other.schema_version
            && self.version == other.version
            && self.repository == other.repository
            && self.coordinator == other.coordinator
            && self.modules == other.modules
            && self.github == other.github
            && self.settings == other.settings
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawFactoryConfig {
    #[schemars(range(min = 2, max = 2))]
    schema_version: u32,
    #[schemars(schema_with = "concrete_version_schema")]
    version: String,
    repository: String,
    #[serde(default)]
    coordinator: CoordinatorConfig,
    modules: ModulesConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubConfig")]
    github: Option<GitHubConfig>,
    #[serde(default)]
    settings: Vec<ProjectSetting>,
}

fn concrete_version_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "pattern": r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][A-Za-z0-9-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][A-Za-z0-9-]*))*)?(?:\+[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?$"
    })
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSetting {
    #[schemars(regex(
        pattern = r"^(?![Ff][Aa][Cc][Tt][Oo][Rr][Yy]/[Ff][Aa][Cc][Tt][Oo][Rr][Yy]\.toml$)(?!(?:[^/]+/)*(?:\.{1,2}|\.[Gg][Ii][Tt])/)(?:[^/:\\\x00-\x1f\x7f-\x9f]+/)*[^/:\\\x00-\x1f\x7f-\x9f]*\.toml$"
    ))]
    pub file: String,
    #[schemars(schema_with = "project_key_schema")]
    pub key: String,
    pub mode: SettingMode,
    #[schemars(schema_with = "project_value_schema")]
    pub value: serde_json::Value,
}

fn project_key_schema(_: &mut SchemaGenerator) -> Schema {
    let segment = r#"(?:[A-Za-z0-9_-]+|'[^'\x00-\x08\x0a-\x1f\x7f]*'|"(?:[^"\\\x00-\x08\x0a-\x1f\x7f]|\\(?:["\\btnfre]|x[\da-fA-F]{2}|u[\da-fA-F]{4}|U[\da-fA-F]{8}))*")"#;
    json_schema!({
        "type": "string",
        "pattern": format!(r"^[ \t]*{segment}(?:[ \t]*\.[ \t]*{segment})*[ \t]*$")
    })
}

fn project_value_schema(_: &mut SchemaGenerator) -> Schema {
    let nested = json_schema!({"$ref": "#/definitions/ProjectSetting/properties/value"});
    json_schema!({
        "type": ["string", "number", "boolean", "array", "object"],
        "items": nested,
        "additionalProperties": nested,
        "not": {"type": "object", "required": ["$__toml_private_datetime"]}
    })
}

pub(crate) fn valid_setting_path(path: &str) -> bool {
    path.as_bytes().ends_with(b".toml")
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !path.eq_ignore_ascii_case("factory/factory.toml")
        && !path
            .split('/')
            .any(|part| matches!(part, "" | "." | "..") || part.eq_ignore_ascii_case(".git"))
}

impl ProjectSetting {
    fn validate(&self) -> Result<(), String> {
        if !valid_setting_path(&self.file) {
            return Err(format!(
                "unsafe setting path {:?}: acme.settings requires a normalized repository-relative TOML path outside .git and not factory/factory.toml",
                self.file
            ));
        }
        toml_edit::Key::parse(&self.key)
            .map_err(|error| format!("invalid acme.settings TOML key {:?}: {error}", self.key))?;
        if !valid_project_value(&self.value) {
            return Err(format!(
                "acme.settings value for {}:{} cannot contain datetimes or non-finite floats",
                self.file, self.key
            ));
        }
        Ok(())
    }
}

fn valid_project_value(value: &serde_json::Value) -> bool {
    // TOML datetimes deserialize as private marker maps; JSON represents
    // non-finite floats as null. Neither is a supported setting value.
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Object(table) => {
            !table.contains_key("$__toml_private_datetime")
                && table.values().all(valid_project_value)
        }
        serde_json::Value::Array(array) => array.iter().all(valid_project_value),
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingMode {
    Managed,
    Verify,
}

#[derive(Deserialize, JsonSchema)]
struct FactoryDocument {
    #[schemars(schema_with = "factory_config_schema")]
    acme: RawFactoryConfig,
}

fn factory_config_schema(generator: &mut SchemaGenerator) -> Schema {
    RawFactoryConfig::json_schema(generator)
}

#[must_use]
pub fn factory_schema() -> Schema {
    schema::generate()
}

impl FactoryConfig {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let input = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_owned(),
            source,
        })?;
        let mut config = Self::from_toml(&input).map_err(|error| {
            if crate::upgrades::upgrade_hint(&input) {
                ConfigError::UpgradeAvailable(Box::new(error))
            } else {
                error
            }
        })?;
        config.source_path = Some(std::path::absolute(path).map_err(|source| ConfigError::Io {
            path: path.to_owned(),
            source,
        })?);
        Ok(config)
    }

    pub fn from_toml(input: &str) -> Result<Self, ConfigError> {
        // Keep native TOML types without interpreting foreign serde marker keys.
        // Parser errors can contain foreign keys and source excerpts, so retain
        // only the byte location.
        let mut document = toml::de::DeTable::parse(input).map_err(|error: toml::de::Error| {
            let message = error.span().map_or_else(
                || "invalid TOML document".to_owned(),
                |span| format!("invalid TOML document at byte {}", span.start),
            );
            ConfigError::Parse(serde::de::Error::custom(message))
        })?;
        let namespace = match document.get_mut().remove_entry("acme") {
            None => {
                return Err(ConfigError::Parse(serde::de::Error::custom(
                    "missing [acme] configuration; move approved settings under [acme]",
                )));
            }
            Some(namespace) if matches!(namespace.1.get_ref(), toml::de::DeValue::Table(_)) => {
                namespace
            }
            Some(_) => {
                return Err(ConfigError::Parse(serde::de::Error::custom(
                    "acme must be a table",
                )));
            }
        };
        document.get_mut().clear();
        document.get_mut().insert(namespace.0, namespace.1);
        let version = document
            .get_ref()
            .get("acme")
            .and_then(|value| value.get_ref().as_table())
            .and_then(|table| table.get("schema_version"))
            .and_then(|value| value.get_ref().as_integer())
            .and_then(|value| value.as_str().parse::<i64>().ok())
            .ok_or_else(|| {
                ConfigError::Parse(serde::de::Error::custom(
                    "acme.schema_version is required; set the integer version to 2",
                ))
            })?;
        if version != 2 {
            return Err(ConfigError::Parse(serde::de::Error::custom(format!(
                "acme.schema_version {version} is unsupported; use version 2 and the manual migration guide at docs/adoption.md#schema-2-manual-migration"
            ))));
        }
        reject_retired_release_intent_settings(document.get_ref())?;
        reject_retired_release_settings(document.get_ref())?;
        validate_declared_variants(document.get_ref())?;
        reject_retired_label_module(document.get_ref())?;
        reject_retired_issue_coverage(document.get_ref())?;
        let parsed = FactoryDocument::deserialize(toml::de::Deserializer::from(document))
            .map_err(ConfigError::Parse)?;
        let parsed = parsed.acme;
        let config = Self {
            source_path: None,
            schema_version: parsed.schema_version,
            version: parsed.version,
            repository: parsed.repository,
            coordinator: parsed.coordinator,
            modules: parsed.modules,
            github: parsed.github,
            settings: parsed.settings,
        };

        config.validate_local()?;
        Ok(config)
    }

    pub(crate) fn validate_local(&self) -> Result<(), ConfigError> {
        if self.schema_version != 2 {
            return Err(ConfigError::UnsupportedSchemaVersion(self.schema_version));
        }
        semver::Version::parse(&self.version).map_err(|_| {
            ConfigError::Parse(serde::de::Error::custom(
                "acme.version requires a concrete SemVer pin matching the selected Acme release",
            ))
        })?;
        for setting in &self.settings {
            setting
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        if let Some(module) = self.modules.issue_management.as_ref() {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        if let Some(module) = self.modules.spec_issues.as_ref() {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        if self
            .modules
            .next_build
            .as_ref()
            .is_some_and(|module| module.max_active_builds == 0)
        {
            return Err(ConfigError::Parse(serde::de::Error::custom(
                "acme.modules.next_build.max_active_builds must be positive",
            )));
        }
        self.validate_github_settings()
            .map_err(ConfigError::InvalidGitHubSettings)?;

        self.validate_release_modules()?;
        self.modules
            .ci
            .as_ref()
            .map(CiModuleConfig::validate)
            .transpose()
            .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        self.validate_agent_settings()
            .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        if let Some(review) = self.modules.review.as_ref() {
            review
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        Ok(())
    }

    fn validate_release_modules(&self) -> Result<(), ConfigError> {
        let modules = &self.modules;
        if let Some(release) = modules.release.as_ref() {
            release
                .validate(&self.effective_ruleset_settings().bypass_actors)
                .map_err(ConfigError::InvalidRelease)?;
        }
        if let Some(module) = modules.release_intent.as_ref() {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        // Trellis publishes only the release PRs that Trellis prepares.
        if let (Some(release), Some(intent)) =
            (modules.release.active(), modules.release_intent.active())
            && (release.implementation() == ReleaseImplementation::Trellis)
                != (intent.implementation() == ReleaseIntentImplementation::Trellis)
        {
            return Err(ConfigError::InvalidRelease(
                "enabled release_intent and release must both use trellis, or neither",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorConfig {
    #[serde(default)]
    pub automatic_dispatch: bool,
    #[serde(default)]
    pub max_active_tasks: u32,
    #[serde(default)]
    pub max_assignments_per_reconciliation: u32,
    #[serde(default)]
    pub max_attempts: u32,
}

#[derive(Debug)]
pub enum ConfigError {
    UpgradeAvailable(Box<Self>),
    Io { path: PathBuf, source: io::Error },
    Parse(toml::de::Error),
    UnsupportedSchemaVersion(u32),
    EnabledStubModule(&'static str),
    InvalidRelease(&'static str),
    InvalidGitHubSettings(String),
}

fn reject_retired_label_module(document: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    let modules = document
        .get("acme")
        .and_then(|value| match value.get_ref() {
            toml::de::DeValue::Table(table) => table.get("modules"),
            _ => None,
        });
    if modules.is_some_and(|value| {
        matches!(value.get_ref(), toml::de::DeValue::Table(table) if table.contains_key("labels"))
    }) {
        return Err(ConfigError::Parse(serde::de::Error::custom(
            "acme.modules.labels is retired; remove the table; enabled modules declare their own labels; select acme.modules.issue_forms explicitly to keep forms",
        )));
    }
    Ok(())
}

fn reject_retired_issue_coverage(document: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    let module = document
        .get("acme")
        .and_then(|value| value.get_ref().as_table())
        .and_then(|table| table.get("modules"))
        .and_then(|value| value.get_ref().as_table())
        .and_then(|table| table.get("issue_management"))
        .and_then(|value| value.get_ref().as_table());
    if module.is_some_and(|table| table.contains_key("coverage")) {
        return Err(ConfigError::Parse(serde::de::Error::custom(
            "[acme.modules.issue_management.coverage] is retired; delete that table; issue management assesses open issues only and does not create issues for specs",
        )));
    }
    Ok(())
}

fn reject_retired_release_intent_settings(
    document: &toml::de::DeTable<'_>,
) -> Result<(), ConfigError> {
    let mut value = document.get("acme");
    for key in ["modules", "release_intent"] {
        value = value.and_then(|value| match value.get_ref() {
            toml::de::DeValue::Table(table) => table.get(key),
            _ => None,
        });
    }

    if matches!(value.map(toml::Spanned::get_ref), Some(toml::de::DeValue::Table(table)) if table.contains_key("settings"))
    {
        return Err(ConfigError::InvalidRelease(
            "[acme.modules.release_intent.settings] is retired; remove the entire settings table, retain the selected implementation and its implementation-specific table, then preview with `acme sync --check`; the integration now owns the tool version",
        ));
    }
    Ok(())
}

fn reject_retired_release_settings(document: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    let release = document
        .get("acme")
        .and_then(|value| value.get_ref().as_table())
        .and_then(|table| table.get("modules"))
        .and_then(|value| value.get_ref().as_table())
        .and_then(|table| table.get("release"))
        .and_then(|value| value.get_ref().as_table());
    if let Some(release) = release {
        for table in [
            Some(release),
            release
                .get("cargo_dist")
                .and_then(|value| value.get_ref().as_table()),
        ]
        .into_iter()
        .flatten()
        {
            for field in [
                "publication_enabled",
                "dist_config",
                "targets",
                "binary",
                "include",
            ] {
                if table.contains_key(field) {
                    let guidance = if field == "publication_enabled" {
                        "remove it; automatic_handoff_enabled belongs in cargo_dist; manual handoff remains available"
                    } else {
                        "remove it; packaging inputs are project-owned or belong in the selected rust_coordinated table"
                    };
                    return Err(ConfigError::Parse(serde::de::Error::custom(format!(
                        "acme.modules.release: retired {field}; {guidance}"
                    ))));
                }
            }
        }
    }
    Ok(())
}

fn validate_declared_variants(document: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    let modules = document
        .get("acme")
        .and_then(|value| value.get_ref().as_table())
        .and_then(|table| table.get("modules"))
        .and_then(|value| value.get_ref().as_table());
    if let Some(modules) = modules {
        if let Some(ci) = modules
            .get("ci")
            .and_then(|value| value.get_ref().as_table())
            && ci
                .get("management")
                .and_then(|value| value.get_ref().as_str())
                == Some("existing")
            && [
                "implementation",
                "rust",
                "gleam",
                "trellis_workspace",
                "project_checks",
                "workflows",
            ]
            .iter()
            .any(|field| ci.contains_key(*field))
        {
            return Err(ConfigError::Parse(serde::de::Error::custom(
                "acme.modules.ci: existing CI forbids generated implementation options, including empty declarations",
            )));
        }
        if let Some(coordinated) = modules
            .get("release")
            .and_then(|value| value.get_ref().as_table())
            .and_then(|table| table.get("rust_coordinated"))
            .and_then(|value| value.get_ref().as_table())
            && coordinated
                .get("cargo_dist")
                .and_then(|value| value.get_ref().as_str())
                != Some("generated")
            && ["binary", "include"]
                .iter()
                .any(|field| coordinated.contains_key(*field))
        {
            return Err(ConfigError::Parse(serde::de::Error::custom(
                "acme.modules.release.rust_coordinated: binary and include require generated cargo_dist",
            )));
        }
    }
    Ok(())
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UpgradeAvailable(source) => {
                write!(
                    f,
                    "{source}\nRun `acme sync` to upgrade the factory config."
                )
            }
            Self::Io { path, source } => {
                write!(
                    f,
                    "failed to read factory config {}: {source}",
                    path.display()
                )
            }
            Self::Parse(source) => write!(f, "failed to parse factory TOML: {source}"),
            Self::UnsupportedSchemaVersion(version) => {
                write!(
                    f,
                    "unsupported factory schema version {version} at acme.schema_version"
                )
            }
            Self::EnabledStubModule(name) => {
                write!(
                    f,
                    "module {name} has no enabled configuration at acme.modules.{name}.enabled"
                )
            }
            Self::InvalidRelease(message) => write!(f, "invalid acme.modules.release: {message}"),
            Self::InvalidGitHubSettings(message) => {
                write!(f, "invalid factory config at acme.github: {message}")
            }
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::UpgradeAvailable(source) => Some(source.as_ref()),
            Self::Io { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::UnsupportedSchemaVersion(_)
            | Self::EnabledStubModule(_)
            | Self::InvalidRelease(_)
            | Self::InvalidGitHubSettings(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GitHubConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubRepositoryConfig")]
    pub repository: Option<GitHubRepositoryConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubRulesetConfig")]
    pub ruleset: Option<GitHubRulesetConfig>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct GitHubRepositoryConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub allow_auto_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub has_wiki: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub has_projects: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub delete_branch_on_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub allow_merge_commit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub allow_squash_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub allow_rebase_merge: Option<bool>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum RulesetTargetRef {
    #[serde(rename = "refs/heads/main")]
    RefsHeadsMain,
    #[serde(rename = "~DEFAULT_BRANCH")]
    DefaultBranch,
}

impl RulesetTargetRef {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RefsHeadsMain => "refs/heads/main",
            Self::DefaultBranch => "~DEFAULT_BRANCH",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GitHubRulesetConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "setting_name_schema")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "RulesetTargetRef")]
    pub target_ref: Option<RulesetTargetRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub required_linear_history: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub dismiss_stale_reviews_on_push: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub required_review_thread_resolution: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<BypassActorConfig>")]
    pub bypass_actors: Option<Vec<BypassActorConfig>>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredStatusCheckConfig {
    #[schemars(schema_with = "setting_name_schema")]
    pub context: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_i64_schema")]
    pub integration_id: Option<i64>,
}

#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "PascalCase")]
pub enum BypassActorType {
    Integration,
    RepositoryRole,
    Team,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BypassMode {
    Always,
    PullRequest,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BypassActorConfig {
    pub actor_type: BypassActorType,
    #[schemars(schema_with = "positive_i64_schema")]
    pub actor_id: i64,
    pub bypass_mode: BypassMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EffectiveRulesetSettings {
    pub(crate) name: String,
    pub(crate) target_ref: RulesetTargetRef,
    pub(crate) required_linear_history: bool,
    pub(crate) dismiss_stale_reviews_on_push: bool,
    pub(crate) required_review_thread_resolution: bool,
    pub(crate) required_status_checks: Vec<RequiredStatusCheckConfig>,
    pub(crate) bypass_actors: Vec<BypassActorConfig>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct EffectiveRepositorySettings {
    pub(crate) allow_auto_merge: bool,
    pub(crate) has_wiki: bool,
    pub(crate) has_projects: Option<bool>,
    pub(crate) delete_branch_on_merge: bool,
    pub(crate) allow_merge_commit: bool,
    pub(crate) allow_squash_merge: bool,
    pub(crate) allow_rebase_merge: bool,
}

impl FactoryConfig {
    pub(crate) fn effective_ruleset_settings(&self) -> EffectiveRulesetSettings {
        let configured = self
            .github
            .as_ref()
            .and_then(|github| github.ruleset.as_ref());
        EffectiveRulesetSettings {
            name: configured
                .and_then(|ruleset| ruleset.name.clone())
                .unwrap_or_else(|| "main".to_owned()),
            target_ref: configured
                .and_then(|ruleset| ruleset.target_ref)
                .unwrap_or(RulesetTargetRef::RefsHeadsMain),
            required_linear_history: configured
                .and_then(|ruleset| ruleset.required_linear_history)
                .unwrap_or(false),
            dismiss_stale_reviews_on_push: configured
                .and_then(|ruleset| ruleset.dismiss_stale_reviews_on_push)
                .unwrap_or(true),
            required_review_thread_resolution: configured
                .and_then(|ruleset| ruleset.required_review_thread_resolution)
                .unwrap_or(true),
            required_status_checks: self.modules.ci.active().map_or_else(Vec::new, |ci| {
                ci.declared_checks()
                    .iter()
                    .map(RequiredCheck::effective)
                    .collect()
            }),
            bypass_actors: configured
                .and_then(|ruleset| ruleset.bypass_actors.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn effective_repository_settings(&self) -> EffectiveRepositorySettings {
        let configured = self
            .github
            .as_ref()
            .and_then(|github| github.repository.as_ref());
        EffectiveRepositorySettings {
            allow_auto_merge: configured
                .and_then(|repository| repository.allow_auto_merge)
                .unwrap_or(false),
            has_wiki: configured
                .and_then(|repository| repository.has_wiki)
                .unwrap_or(false),
            has_projects: configured.and_then(|repository| repository.has_projects),
            delete_branch_on_merge: configured
                .and_then(|repository| repository.delete_branch_on_merge)
                .unwrap_or(true),
            allow_merge_commit: configured
                .and_then(|repository| repository.allow_merge_commit)
                .unwrap_or(false),
            allow_squash_merge: configured
                .and_then(|repository| repository.allow_squash_merge)
                .unwrap_or(true),
            allow_rebase_merge: configured
                .and_then(|repository| repository.allow_rebase_merge)
                .unwrap_or(false),
        }
    }

    pub(crate) fn validate_github_settings(&self) -> Result<(), String> {
        let Some(github) = &self.github else {
            return Ok(());
        };
        let Some(ruleset) = &github.ruleset else {
            return Ok(());
        };
        if ruleset
            .name
            .as_deref()
            .is_some_and(|name| !valid_setting_name(name))
        {
            return Err("ruleset.name must be nonempty and contain no control characters or leading/trailing whitespace".to_owned());
        }
        if let Some(actors) = &ruleset.bypass_actors {
            let mut identities = std::collections::BTreeSet::new();
            for actor in actors {
                if actor.actor_id <= 0 {
                    return Err("ruleset.bypass_actors actor_id must be positive".to_owned());
                }
                if !identities.insert((actor.actor_type, actor.actor_id)) {
                    return Err(format!(
                        "duplicate ruleset bypass actor {:?} with ID {}",
                        actor.actor_type, actor.actor_id
                    ));
                }
            }
        }
        Ok(())
    }
}

fn valid_setting_name(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

fn setting_name_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = String::json_schema(generator);
    schema.insert("minLength".into(), 1.into());
    schema.insert(
        "pattern".into(),
        r"^(?![\s\S]*[\u0000-\u001f\u007f-\u009f])[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000](?:[\s\S]*[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000])?$".into());
    schema
}

fn positive_i64_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = i64::json_schema(generator);
    schema.insert("minimum".into(), 1.into());
    // Excluding 2^63 exactly caps IDs at i64::MAX without f64 rounding it up.
    schema.insert(
        "exclusiveMaximum".to_owned(),
        serde_json::json!(1_u64 << 63),
    );
    schema
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolchainModuleConfig {
    pub enabled: bool,
    pub implementation: ToolchainImplementation,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolchainImplementation {
    Mise,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConfig {
    pub provider: EngineProvider,
    #[schemars(range(min = 1, max = 4_294_967_295_u32))]
    pub max_ai_credits_per_run: u32,
    #[schemars(schema_with = "agent_secret_schema")]
    pub inference_token_secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ModelId")]
    pub controller_model: Option<ModelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ModelId")]
    pub detection_model: Option<ModelId>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineProvider {
    Copilot,
}

/// A literal model identifier, never a workflow expression or YAML fragment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ModelId(String);

impl JsonSchema for ModelId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ModelId".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = String::json_schema(generator);
        schema.insert("minLength".into(), 1.into());
        schema.insert("maxLength".into(), 128.into());
        schema.insert("pattern".into(), "^[A-Za-z0-9][A-Za-z0-9._-]*$".into());
        schema
    }
}

impl ModelId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn validate(value: &str) -> Result<(), &'static str> {
        if value.len() > 128
            || !value.starts_with(|character: char| character.is_ascii_alphanumeric())
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        {
            return Err(
                "model must be 1..128 ASCII letters, digits, dots, underscores or hyphens, starting with a letter or digit",
            );
        }
        Ok(())
    }
}

impl TryFrom<String> for ModelId {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::validate(&value)?;
        Ok(Self(value))
    }
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModulesConfig {
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub toolchain: Module<ToolchainModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub issue_forms: Module<IssueFormsModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub issue_management: Module<IssueManagementConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub spec_issues: Module<SpecIssuesModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub next_build: Module<NextBuildModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub agent_failure: Module<AgentFailureModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub intake: Module<IntakeModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub build_cloud: Module<BuildCloudModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub ci: Module<CiModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub merge: Module<MergeModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub release: Module<ReleaseModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub release_intent: Module<ReleaseIntentModuleConfig>,
    #[serde(default, skip_serializing_if = "Module::is_absent")]
    pub review: Module<ReviewModuleConfig>,
}

impl ModulesConfig {
    #[must_use]
    pub fn issue_management_enabled(&self) -> bool {
        self.issue_management.enabled()
    }

    /// Return whether a module installs a workflow that writes to issues outside gh-aw's safe outputs.
    pub(crate) fn issue_automation_enabled(&self) -> bool {
        self.issue_management.enabled() || self.spec_issues.enabled() || self.next_build.enabled()
    }

    #[must_use]
    pub fn issue_forms_enabled(&self) -> bool {
        self.issue_forms.enabled()
    }
}

impl FactoryConfig {
    /// Return whether selected workflows write issues outside gh-aw safe outputs.
    pub(crate) fn issue_automation_enabled(&self) -> bool {
        self.modules.issue_automation_enabled()
            || self.modules.agent_failure.enabled() && crate::agent_catalog::enabled(self)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IssueFormsModuleConfig {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub blank_issues_enabled: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpecIssuesModuleConfig {
    pub enabled: bool,
    #[serde(default)]
    pub comment_on_skip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<OutsideToolName>", extend("uniqueItems" = true))]
    pub outside_tools: Option<Vec<OutsideToolName>>,
}

impl SpecIssuesModuleConfig {
    fn validate(&self) -> Result<(), String> {
        let mut names = std::collections::BTreeSet::new();
        for name in self.outside_tools.iter().flatten() {
            if !names.insert(name.0.to_ascii_lowercase()) {
                return Err(
                    "acme.modules.spec_issues.outside_tools names must be unique ignoring case"
                        .to_owned(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct OutsideToolName(String);

impl TryFrom<String> for OutsideToolName {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || value.len() > 64
            || !value.as_bytes()[0].is_ascii_alphanumeric()
            || !value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b" ._-".contains(&byte))
        {
            return Err(
                "outside_tools names must be 1..64 ASCII letters, digits, spaces, dots, hyphens or underscores, starting and ending with a letter or digit",
            );
        }
        Ok(Self(value))
    }
}

impl JsonSchema for OutsideToolName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "OutsideToolName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "minLength": 1,
            "maxLength": 64,
            "pattern": "^[A-Za-z0-9](?:[A-Za-z0-9 ._-]*[A-Za-z0-9])?$"
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NextBuildModuleConfig {
    pub enabled: bool,
    #[serde(default = "default_max_active_builds")]
    #[schemars(range(min = 1, max = 4_294_967_295_u32))]
    pub max_active_builds: u32,
}

const fn default_max_active_builds() -> u32 {
    3
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AgentFailureModuleConfig {
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IssueManagementConfig {
    pub enabled: bool,
    pub report_issue: std::num::NonZeroU32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "WeeklySchedule")]
    pub schedule: Option<WeeklySchedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "issue_inference_secret_schema")]
    pub inference_token_secret: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeeklySchedule {
    #[schemars(range(max = 6))]
    pub day: u8,
    #[schemars(range(max = 23))]
    pub hour: u8,
    #[schemars(range(max = 59))]
    pub minute: u8,
}

impl IssueManagementConfig {
    /// Return the name of the repository secret that the assessment step uses.
    #[must_use]
    pub fn inference_token_secret(&self) -> &str {
        self.inference_token_secret
            .as_deref()
            .unwrap_or("ACME_ISSUE_COPILOT_TOKEN")
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        const SECRET_FIELD: &str = "acme.modules.issue_management.inference_token_secret";
        let secret = self.inference_token_secret();
        validate_agent_secret(SECRET_FIELD, secret)?;
        // GitHub ignores case in secret names.
        if secret.eq_ignore_ascii_case("ACME_ISSUE_JOURNAL_KEY") {
            return Err(format!(
                "{SECRET_FIELD} must not name ACME_ISSUE_JOURNAL_KEY; the signing key must never reach the model step"
            ));
        }
        if self
            .schedule
            .as_ref()
            .is_some_and(|s| s.day > 6 || s.hour > 23 || s.minute > 59)
        {
            return Err("issue_management.schedule requires a UTC weekday (0-6), hour (0-23) and minute (0-59)".into());
        }
        Ok(())
    }
}

#[allow(clippy::ref_option)]
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[schemars(transform = close_flattened_variants)]
pub struct ReleaseIntentModuleConfig {
    pub enabled: bool,
    #[serde(flatten)]
    pub settings: ReleaseIntentSettings,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "implementation", rename_all = "lowercase", deny_unknown_fields)]
pub enum ReleaseIntentSettings {
    Changie {
        #[serde(default = "default_release_app_id_secret")]
        #[schemars(schema_with = "release_secret_schema")]
        app_id_secret: String,
        #[serde(default = "default_release_app_private_key_secret")]
        #[schemars(schema_with = "release_secret_schema")]
        app_private_key_secret: String,
        #[serde(default)]
        runs_on: ReleaseRunner,
        #[serde(default = "default_pr_title_template")]
        #[schemars(schema_with = "changie_title_schema")]
        pr_title_template: String,
    },
    /// Trellis reads its settings from `gleam.toml`.
    Trellis {},
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseIntentImplementation {
    Changie,
    Trellis,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ReleaseRunner {
    #[serde(rename = "ubuntu-26.04")]
    Ubuntu2604,
    #[default]
    #[serde(rename = "ubuntu-24.04")]
    Ubuntu2404,
}

fn default_release_app_id_secret() -> String {
    "RELEASE_APP_ID".to_owned()
}

fn default_release_app_private_key_secret() -> String {
    "RELEASE_APP_PRIVATE_KEY".to_owned()
}

fn default_pr_title_template() -> String {
    "Release {version}".to_owned()
}

impl ReleaseIntentModuleConfig {
    #[must_use]
    pub const fn implementation(&self) -> ReleaseIntentImplementation {
        match self.settings {
            ReleaseIntentSettings::Changie { .. } => ReleaseIntentImplementation::Changie,
            ReleaseIntentSettings::Trellis { .. } => ReleaseIntentImplementation::Trellis,
        }
    }

    fn validate(&self) -> Result<(), String> {
        match &self.settings {
            ReleaseIntentSettings::Changie {
                app_id_secret,
                app_private_key_secret,
                pr_title_template,
                ..
            } => {
                validate_secret_name("app_id_secret", app_id_secret)?;
                validate_secret_name("app_private_key_secret", app_private_key_secret)?;
                validate_plain_string("pr_title_template", pr_title_template)?;
                if pr_title_template.is_empty() || !valid_title_template(pr_title_template) {
                    return Err(
                        "Changie pr_title_template may contain only the {version} placeholder"
                            .into(),
                    );
                }
                Ok(())
            }
            ReleaseIntentSettings::Trellis {} => Ok(()),
        }
    }
}

fn validate_secret_name(field: &str, value: &str) -> Result<(), String> {
    if value.starts_with("GITHUB_")
        || !value.starts_with(|character: char| character.is_ascii_uppercase())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(format!(
            "release-intent {field} must match [A-Z][A-Z0-9_]* and must not start with GITHUB_"
        ));
    }
    Ok(())
}

fn validate_plain_string(field: &str, value: &str) -> Result<(), String> {
    if value.chars().any(char::is_control) {
        return Err(format!(
            "release-intent {field} must not contain control characters"
        ));
    }
    if value.contains("${{") {
        return Err(format!(
            "release-intent {field} must not contain GitHub Actions expressions"
        ));
    }
    Ok(())
}

fn valid_title_template(value: &str) -> bool {
    let mut remaining = value;
    while let Some((_, after)) = remaining.split_once('{') {
        let Some(after) = after.strip_prefix("version}") else {
            return false;
        };
        remaining = after;
    }
    !remaining.contains('}')
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeModuleConfig {
    pub enabled: bool,
    #[schemars(with = "Vec<RepositoryRole>", length(min = 1, max = 50))]
    pub roles: Vec<String>,
    pub engine: EngineConfig,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum RepositoryRole {
    Admin,
    Maintainer,
    Maintain,
    Write,
    Triage,
    Read,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildCloudModuleConfig {
    pub enabled: bool,
    pub builder_model: ModelId,
    #[schemars(schema_with = "agent_secret_schema")]
    pub assignment_token_secret: String,
    pub engine: EngineConfig,
}

impl CiModuleConfig {
    #[must_use]
    pub fn effective_implementation(&self) -> CiImplementation {
        self.implementation().unwrap_or(CiImplementation::Rust)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let implementation = self.effective_implementation();
        let checks = self.declared_checks();
        if checks.is_empty() {
            return Err("acme.modules.ci.checks must be nonempty".into());
        }
        let mut contexts = std::collections::BTreeSet::new();
        for check in &checks {
            if !valid_setting_name(check.as_str()) {
                return Err("acme.modules.ci.checks.context must be nonempty without edge whitespace or controls".into());
            }
            if !contexts.insert(check.as_str()) {
                return Err("acme.modules.ci.checks contains a duplicate context".into());
            }
            if check.effective().integration_id.is_some_and(|id| id <= 0) {
                return Err("acme.modules.ci.checks.integration_id must be positive".into());
            }
            if self.management() == CiManagement::Generated && self.steps().is_empty() {
                return Err("acme.modules.ci.steps must be nonempty for generated CI".into());
            }
            for step in self.steps() {
                validate_ci_plain_string("acme.modules.ci.steps.name", &step.name)?;
                validate_ci_plain_string("acme.modules.ci.steps.command", &step.command)?;
            }
        }
        if let Some(msrv) = self.rust().and_then(|rust| rust.msrv.as_ref()) {
            if implementation != CiImplementation::Rust {
                return Err("ci.msrv is valid only for Rust CI".to_owned());
            }
            if !is_pinned_rust_version(msrv) {
                return Err(
                    "ci.msrv must be a pinned Rust version such as 1.88 or 1.88.0".to_owned(),
                );
            }
        }
        if let Some(gleam) = self.gleam() {
            if !matches!(
                implementation,
                CiImplementation::Gleam | CiImplementation::TrellisWorkspace
            ) {
                return Err("ci.gleam is valid only for gleam or trellis_workspace CI".to_owned());
            }
            validate_version_list("ci.gleam.erlang_versions", &gleam.erlang_versions)?;
            validate_version_list("ci.gleam.node_versions", &gleam.node_versions)?;
        }
        for check in self.project_checks() {
            validate_ci_plain_string("ci.project_checks.name", &check.name)?;
            validate_ci_plain_string("ci.project_checks.command", &check.command)?;
        }
        for workflow in self.workflows() {
            validate_ci_plain_string("ci.workflows.name", &workflow.name)?;
            validate_local_reusable_workflow(&workflow.path)?;
            if let Some(ref_input) = &workflow.ref_input {
                if !is_valid_input_name(ref_input) {
                    return Err(format!("invalid ci.workflows.ref_input {ref_input:?}"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RustCiConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    #[schemars(regex(pattern = r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:\.(0|[1-9][0-9]*))?$"))]
    pub msrv: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RequiredCheck {
    Name(String),
    Detailed(RequiredStatusCheckConfig),
}

impl RequiredCheck {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Name(name) => name,
            Self::Detailed(check) => &check.context,
        }
    }

    #[must_use]
    pub fn effective(&self) -> RequiredStatusCheckConfig {
        match self {
            Self::Name(name) => RequiredStatusCheckConfig {
                context: name.clone(),
                integration_id: (name == "CI").then_some(15368),
            },
            Self::Detailed(check) => check.clone(),
        }
    }
}

impl std::ops::Deref for RequiredCheck {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for RequiredCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl From<String> for RequiredCheck {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<&str> for RequiredCheck {
    fn from(name: &str) -> Self {
        Self::Name(name.into())
    }
}

impl JsonSchema for RequiredCheck {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RequiredCheck".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({"anyOf": [setting_name_schema(generator), generator.subschema_for::<RequiredStatusCheckConfig>()]})
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CiImplementation {
    Rust,
    Gleam,
    TrellisWorkspace,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GleamCiConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "versions_schema")]
    pub erlang_versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "versions_schema")]
    pub node_versions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CiProjectCheck {
    pub name: String,
    pub command: String,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CiReusableWorkflowCall {
    pub name: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub ref_input: Option<String>,
}

pub(crate) fn validate_local_reusable_workflow(path: &str) -> Result<(), String> {
    if path.contains("${{") || path.chars().any(char::is_control) {
        return Err(format!(
            "local reusable workflow path {path:?} must not contain control characters or expressions"
        ));
    }
    let Some(filename) = path.strip_prefix("./.github/workflows/") else {
        return Err(format!(
            "local reusable workflow path {path:?} must start with ./.github/workflows/"
        ));
    };
    let valid_ext = std::path::Path::new(filename)
        .extension()
        .is_some_and(|ext| ext == "yml" || ext == "yaml");
    let valid_chars = !filename.is_empty()
        && !filename.contains('/')
        && !filename.contains("..")
        && !filename.starts_with('.')
        && filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if !valid_ext || !valid_chars {
        return Err(format!("invalid local reusable workflow path {path:?}"));
    }
    Ok(())
}

fn validate_ci_plain_string(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().any(char::is_control) || value.contains("${{") {
        return Err(format!(
            "{field} must be nonempty without control characters or GitHub Actions expressions"
        ));
    }
    Ok(())
}

fn ci_step_string_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "allOf": [
            {"pattern": r"\S"},
            {"pattern": r"^[^\x00-\x1f\x7f-\x9f]*$"}
        ],
        "not": {"pattern": r"\$\{\{"}
    })
}

fn validate_version_list(field: &str, versions: &[String]) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for version in versions {
        if version.is_empty()
            || version.contains("${{")
            || !version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(format!("invalid version {version:?} in {field}"));
        }
        if !seen.insert(version.as_str()) {
            return Err(format!("duplicate version {version:?} in {field}"));
        }
    }
    Ok(())
}

fn is_pinned_rust_version(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
}

fn is_valid_input_name(value: &str) -> bool {
    !value.is_empty()
        && value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CiManagement {
    #[default]
    Generated,
    Existing,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MergeModuleConfig {
    pub enabled: bool,
    pub required_approvals: u32,
    pub require_extra_approval_for_unattributed_changes: bool,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DisabledModuleConfig {
    #[schemars(schema_with = "disabled_schema")]
    pub enabled: bool,
}

fn disabled_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"const": false})
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[schemars(transform = close_flattened_variants)]
pub struct ReleaseModuleConfig {
    pub enabled: bool,
    #[serde(flatten)]
    pub settings: ReleaseSettings,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "implementation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReleaseSettings {
    CargoDist {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cargo_dist: Option<CargoDistReleaseConfig>,
    },
    RustCoordinated {
        rust_coordinated: RustCoordinatedReleaseConfig,
    },
    /// Trellis reads its settings from `gleam.toml`.
    Trellis {},
}

/// Optional settings for the `cargo_dist` release implementation.
/// An empty table is rejected, so the table always states a choice.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(transform = cargo_dist_release_schema)]
pub struct CargoDistReleaseConfig {
    /// Select the tool that builds the macOS release archives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_builder: Option<MacosBuilder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homebrew_publisher: Option<HomebrewPublisher>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub app_id_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub app_private_key_secret: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum HomebrewPublisher {
    #[serde(rename = "cargo-dist")]
    CargoDist,
    #[serde(rename = "github-app")]
    GithubApp,
}

/// The builder for macOS release archives.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum MacosBuilder {
    /// cargo-dist builds the macOS targets on macOS runners.
    #[default]
    #[serde(rename = "cargo-dist")]
    CargoDist,
    /// An Acme build job cross-builds the macOS targets on Linux with cargo-zigbuild.
    #[serde(rename = "zigbuild")]
    Zigbuild,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ReleaseTarget {
    #[serde(rename = "x86_64-unknown-linux-gnu")]
    LinuxX64,
    #[serde(rename = "aarch64-unknown-linux-gnu")]
    LinuxArm64,
    #[serde(rename = "x86_64-apple-darwin")]
    MacosX64,
    #[serde(rename = "aarch64-apple-darwin")]
    MacosArm64,
    #[serde(rename = "x86_64-pc-windows-msvc")]
    WindowsX64,
}

impl ReleaseTarget {
    const ALL: [Self; 5] = [
        Self::LinuxX64,
        Self::LinuxArm64,
        Self::MacosX64,
        Self::MacosArm64,
        Self::WindowsX64,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LinuxX64 => "x86_64-unknown-linux-gnu",
            Self::LinuxArm64 => "aarch64-unknown-linux-gnu",
            Self::MacosX64 => "x86_64-apple-darwin",
            Self::MacosArm64 => "aarch64-apple-darwin",
            Self::WindowsX64 => "x86_64-pc-windows-msvc",
        }
    }
}

impl ReleaseModuleConfig {
    #[must_use]
    pub const fn implementation(&self) -> ReleaseImplementation {
        match self.settings {
            ReleaseSettings::CargoDist { .. } => ReleaseImplementation::CargoDist,
            ReleaseSettings::RustCoordinated { .. } => ReleaseImplementation::RustCoordinated,
            ReleaseSettings::Trellis { .. } => ReleaseImplementation::Trellis,
        }
    }

    #[must_use]
    pub const fn rust_coordinated(&self) -> Option<&RustCoordinatedReleaseConfig> {
        match &self.settings {
            ReleaseSettings::RustCoordinated { rust_coordinated } => Some(rust_coordinated),
            _ => None,
        }
    }

    #[must_use]
    pub fn effective_targets(&self) -> Vec<ReleaseTarget> {
        ReleaseTarget::ALL.to_vec()
    }

    pub(crate) fn validate(&self, bypass_actors: &[BypassActorConfig]) -> Result<(), &'static str> {
        match self.implementation() {
            ReleaseImplementation::CargoDist => self.validate_cargo_dist(bypass_actors),
            ReleaseImplementation::RustCoordinated => self.validate_rust_coordinated(),
            ReleaseImplementation::Trellis => Ok(()),
        }
    }

    fn validate_cargo_dist(&self, bypass_actors: &[BypassActorConfig]) -> Result<(), &'static str> {
        if self.enabled && !bypass_actors.is_empty() {
            return Err("enabled release requires empty acme.github.ruleset.bypass_actors");
        }
        if let ReleaseSettings::CargoDist {
            cargo_dist: Some(options),
        } = &self.settings
        {
            if options.macos_builder.is_none() && options.homebrew_publisher.is_none() {
                return Err("cargo_dist requires macos_builder or homebrew_publisher");
            }
            if options.homebrew_publisher == Some(HomebrewPublisher::GithubApp) {
                for secret in [&options.app_id_secret, &options.app_private_key_secret] {
                    if secret.as_deref().is_none_or(|value| {
                        validate_secret_name("Homebrew App secret", value).is_err()
                    }) {
                        return Err(
                            "github-app Homebrew publisher requires valid App secret names",
                        );
                    }
                }
            } else if options.app_id_secret.is_some() || options.app_private_key_secret.is_some() {
                return Err(
                    "Homebrew App secret names require homebrew_publisher = \"github-app\"",
                );
            }
        }
        Ok(())
    }

    fn validate_rust_coordinated(&self) -> Result<(), &'static str> {
        let coordinated = self
            .rust_coordinated()
            .ok_or("rust_coordinated release requires a rust_coordinated table")?;
        if !coordinated.crates_io && coordinated.cargo_dist.is_none() {
            return Err(
                "rust_coordinated release requires at least one of crates_io or cargo_dist",
            );
        }
        if coordinated.crates_io {
            let Some(secret) = coordinated.crates_io_token_secret.as_deref() else {
                return Err(
                    "rust_coordinated with crates_io = true requires crates_io_token_secret",
                );
            };
            if validate_secret_name("crates_io_token_secret", secret).is_err() {
                return Err("invalid rust_coordinated crates_io_token_secret");
            }
        }
        match coordinated.cargo_dist {
            Some(ReleaseDistConfig::Generated) => {
                if coordinated.binary.is_none() || coordinated.include.is_empty() {
                    return Err(
                        "rust_coordinated with cargo_dist = \"generated\" requires binary and nonempty include",
                    );
                }
            }
            Some(ReleaseDistConfig::Existing) | None => {
                if coordinated.binary.is_some() || !coordinated.include.is_empty() {
                    return Err(
                        "rust_coordinated must not set binary or include unless cargo_dist = \"generated\"",
                    );
                }
            }
        }
        if let Some(workflow) = coordinated.post_publish_workflow.as_deref() {
            if validate_local_reusable_workflow(workflow).is_err() {
                return Err("invalid rust_coordinated post_publish_workflow");
            }
        }
        Ok(())
    }
}

const fn default_crates_io_enabled() -> bool {
    true
}

#[allow(clippy::unnecessary_wraps)]
fn default_crates_io_token_secret() -> Option<String> {
    Some("CARGO_REGISTRY_TOKEN".to_owned())
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(transform = coordinated_release_schema)]
pub struct RustCoordinatedReleaseConfig {
    #[serde(default = "default_crates_io_enabled")]
    pub crates_io: bool,
    #[serde(
        default = "default_crates_io_token_secret",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(schema_with = "release_secret_schema")]
    pub crates_io_token_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ReleaseDistConfig")]
    pub cargo_dist: Option<ReleaseDistConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ReleaseBinaryName")]
    pub binary: Option<ReleaseBinaryName>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<ReleaseIncludePath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub post_publish_workflow: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseDistConfig {
    Generated,
    Existing,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ReleaseImplementation {
    #[serde(rename = "cargo_dist")]
    CargoDist,
    #[serde(rename = "rust_coordinated")]
    RustCoordinated,
    #[serde(rename = "trellis")]
    Trellis,
}

/// A Cargo binary target name used in generated cargo-dist configuration.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ReleaseBinaryName(String);

impl ReleaseBinaryName {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ReleaseBinaryName {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        {
            return Err("binary must contain only ASCII letters, digits, '-' or '_'");
        }
        Ok(Self(value))
    }
}

impl JsonSchema for ReleaseBinaryName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ReleaseBinaryName".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = String::json_schema(generator);
        schema.insert("minLength".into(), 1.into());
        schema.insert("pattern".into(), "^[A-Za-z0-9_-]+$".into());
        schema
    }
}

/// A safe relative file path included in generated cargo-dist archives.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ReleaseIncludePath(String);

impl ReleaseIncludePath {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ReleaseIncludePath {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || value.contains(['\\', ':'])
            || value.chars().any(char::is_control)
            || value.split('/').any(|part| {
                part.is_empty()
                    || matches!(part, "." | "..")
                    || part.starts_with('.')
                    || part.eq_ignore_ascii_case(".git")
            })
        {
            return Err("include entries must be safe relative non-hidden file paths");
        }
        Ok(Self(value))
    }
}

impl JsonSchema for ReleaseIncludePath {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ReleaseIncludePath".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = String::json_schema(generator);
        schema.insert("minLength".into(), 1.into());
        schema.insert(
            "pattern".into(),
            r"^[^./\\:\x00-\x1f\x7f-\x9f][^/\\:\x00-\x1f\x7f-\x9f]*(/[^./\\:\x00-\x1f\x7f-\x9f][^/\\:\x00-\x1f\x7f-\x9f]*)*$"
                .into(),
        );
        schema
    }
}

/// A GitHub label carried as data, never an Actions expression or command.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ReleaseLabel(String);

impl ReleaseLabel {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ReleaseLabel {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || value.chars().count() > 50
            || value.trim() != value
            || value
                .chars()
                .any(|c| c.is_control() || matches!(c, '$' | '`' | '{' | '}'))
        {
            return Err(
                "release_label must be 1..50 literal characters without expressions or control characters",
            );
        }
        Ok(Self(value))
    }
}

impl JsonSchema for ReleaseLabel {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ReleaseLabel".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = String::json_schema(generator);
        schema.insert("minLength".into(), 1.into());
        schema.insert("maxLength".into(), 50.into());
        schema.insert(
            "pattern".into(),
            r"^[^\s${}`\x00-\x1f\x7f-\x9f]([^\r\n${}`\x00-\x1f\x7f-\x9f]*[^\s${}`\x00-\x1f\x7f-\x9f])?$"
                .into(),
        );
        schema
    }
}

macro_rules! module_settings {
    ($($settings:ty),+ $(,)?) => {$(
        impl ModuleSettings for $settings {
            fn enabled(&self) -> bool { self.enabled }
            fn set_enabled(&mut self, enabled: bool) { self.enabled = enabled; }
        }
    )+};
}

module_settings!(
    ToolchainModuleConfig,
    IssueManagementConfig,
    IntakeModuleConfig,
    BuildCloudModuleConfig,
    NextBuildModuleConfig,
    MergeModuleConfig,
    ReleaseModuleConfig,
    ReleaseIntentModuleConfig,
);

impl ModuleSettings for CiModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled()
    }
    fn set_enabled(&mut self, enabled: bool) {
        *self.enabled_mut() = enabled;
    }
}

impl ModuleSettings for IssueFormsModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    fn has_retained_settings(&self) -> bool {
        self.blank_issues_enabled.is_some()
    }
}

impl ModuleSettings for SpecIssuesModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    fn has_retained_settings(&self) -> bool {
        self.comment_on_skip || self.outside_tools.is_some()
    }
}

impl ModuleSettings for AgentFailureModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    fn has_retained_settings(&self) -> bool {
        false
    }
}

impl ModuleSettings for DisabledModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    fn has_retained_settings(&self) -> bool {
        false
    }
}

impl Module<CiModuleConfig> {
    #[must_use]
    pub fn management(&self) -> CiManagement {
        self.as_ref()
            .map_or(CiManagement::Generated, CiModuleConfig::management)
    }

    pub fn effective_implementation(&self) -> CiImplementation {
        self.as_ref().map_or(
            CiImplementation::Rust,
            CiModuleConfig::effective_implementation,
        )
    }
}

impl Module<ReleaseModuleConfig> {
    #[must_use]
    pub fn rust_coordinated(&self) -> Option<&RustCoordinatedReleaseConfig> {
        self.as_ref()
            .and_then(ReleaseModuleConfig::rust_coordinated)
    }

    #[must_use]
    pub fn implementation(&self) -> Option<ReleaseImplementation> {
        self.as_ref().map(ReleaseModuleConfig::implementation)
    }

    /// Return the macOS builder of an enabled `cargo_dist` release.
    #[must_use]
    pub fn macos_builder(&self) -> Option<MacosBuilder> {
        self.as_ref()
            .filter(|release| release.enabled)
            .and_then(|release| match &release.settings {
                ReleaseSettings::CargoDist { cargo_dist } => Some(
                    cargo_dist
                        .as_ref()
                        .and_then(|options| options.macos_builder)
                        .unwrap_or_default(),
                ),
                _ => None,
            })
    }

    #[must_use]
    pub fn zigbuild_selected(&self) -> bool {
        self.macos_builder() == Some(MacosBuilder::Zigbuild)
    }

    #[must_use]
    pub fn homebrew_app(&self) -> Option<&CargoDistReleaseConfig> {
        self.as_ref()
            .filter(|release| release.enabled)
            .and_then(|release| match &release.settings {
                ReleaseSettings::CargoDist {
                    cargo_dist: Some(options),
                } if options.homebrew_publisher == Some(HomebrewPublisher::GithubApp) => {
                    Some(options)
                }
                _ => None,
            })
    }

    #[must_use]
    pub fn release_label(&self) -> Option<ReleaseLabel> {
        (self.implementation() == Some(ReleaseImplementation::CargoDist))
            .then(|| ReleaseLabel("release".into()))
    }

    #[must_use]
    pub fn cargo_dist_handoff_enabled(&self) -> bool {
        self.enabled() && self.implementation() == Some(ReleaseImplementation::CargoDist)
    }
}

impl FactoryConfig {
    pub(crate) fn validate_agent_settings(&self) -> Result<(), String> {
        if let Some(intake) = self.modules.intake.as_ref() {
            intake.engine.validate("acme.modules.intake.engine")?;
            validate_agent_secret(
                "acme.modules.intake.engine.inference_token_secret",
                &intake.engine.inference_token_secret,
            )?;
            if intake.roles.is_empty()
                || intake.roles.len() > 50
                || intake.roles.iter().any(|role| {
                    !matches!(
                        role.as_str(),
                        "admin" | "maintainer" | "maintain" | "write" | "triage" | "read"
                    )
                })
            {
                return Err(
                    "acme.modules.intake.roles requires 1..50 supported repository roles".into(),
                );
            }
        }
        if let Some(build) = self.modules.build_cloud.as_ref() {
            build.engine.validate("acme.modules.build_cloud.engine")?;
            validate_agent_secret(
                "acme.modules.build_cloud.engine.inference_token_secret",
                &build.engine.inference_token_secret,
            )?;
            validate_agent_secret(
                "acme.modules.build_cloud.assignment_token_secret",
                &build.assignment_token_secret,
            )?;
        }
        Ok(())
    }
}

impl EngineConfig {
    fn validate(&self, field: &str) -> Result<(), String> {
        if self.max_ai_credits_per_run == 0 {
            return Err(format!("{field}.max_ai_credits_per_run must be positive"));
        }
        validate_agent_secret(
            &format!("{field}.inference_token_secret"),
            &self.inference_token_secret,
        )
    }
}

fn validate_agent_secret(field: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 255
        || value.starts_with(|character: char| character.is_ascii_digit())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || value.to_ascii_uppercase().starts_with("GITHUB_")
    {
        return Err(format!(
            "{field} requires a GitHub secret name, not a value: 1..255 ASCII letters, digits or underscores, no leading digit or GITHUB_ prefix"
        ));
    }
    Ok(())
}
