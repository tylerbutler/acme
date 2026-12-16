use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct FactoryConfig {
    pub schema_version: u32,
    pub repository: String,
    pub coordinator: CoordinatorConfig,
    pub profile: String,
    pub languages: Vec<String>,
    pub autonomy: String,
    pub solo: bool,
    pub toolchain: ToolchainConfig,
    pub budget: BudgetConfig,
    pub engines: EnginesConfig,
    pub modules: ModulesConfig,
    pub risk: RiskConfig,
    pub bootstrap: BootstrapConfig,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawFactoryConfig {
    #[schemars(range(min = 0, max = 0))]
    schema_version: u32,
    repository: String,
    #[serde(default)]
    coordinator: CoordinatorConfig,
    profile: String,
    languages: Vec<String>,
    autonomy: String,
    solo: bool,
    toolchain: ToolchainConfig,
    budget: BudgetConfig,
    engines: EnginesConfig,
    modules: ModulesConfig,
    risk: RiskConfig,
    bootstrap: BootstrapConfig,
}

#[derive(Deserialize, JsonSchema)]
struct FactoryDocument {
    #[schemars(schema_with = "factory_config_schema")]
    acme: RawFactoryConfig,
}

fn factory_config_schema(
    generator: &mut schemars::r#gen::SchemaGenerator,
) -> schemars::schema::Schema {
    let mut conditional = schemars::schema::SchemaObject::default();
    conditional.extensions.insert(
        "if".into(),
        serde_json::json!({
            "properties": {"modules": {"properties": {"release": {
                "required": ["enabled"],
                "properties": {"enabled": {"const": true}}
            }}}}
        }),
    );
    conditional.extensions.insert(
        "then".into(),
        serde_json::json!({
            "properties": {
                "profile": {"const": "cli"},
                "languages": {"const": ["rust"]}
            }
        }),
    );
    let mut schema = schemars::schema::SchemaObject::default();
    schema.subschemas().all_of = Some(vec![
        generator.subschema_for::<RawFactoryConfig>(),
        conditional.into(),
    ]);
    schema.into()
}

#[must_use]
pub fn factory_schema() -> schemars::schema::RootSchema {
    schemars::schema_for!(FactoryDocument)
}

impl FactoryConfig {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let input = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::from_toml(&input)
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
        let parsed = FactoryDocument::deserialize(toml::de::Deserializer::from(document))
            .map_err(ConfigError::Parse)?;
        let parsed = parsed.acme;
        if parsed.schema_version != 0 {
            return Err(ConfigError::UnsupportedSchemaVersion(parsed.schema_version));
        }
        let config = Self {
            schema_version: parsed.schema_version,
            repository: parsed.repository,
            coordinator: parsed.coordinator,
            profile: parsed.profile,
            languages: parsed.languages,
            autonomy: parsed.autonomy,
            solo: parsed.solo,
            toolchain: parsed.toolchain,
            budget: parsed.budget,
            engines: parsed.engines,
            modules: parsed.modules,
            risk: parsed.risk,
            bootstrap: parsed.bootstrap,
        };

        for (name, module) in [
            ("review", &config.modules.review),
            ("holdout", &config.modules.holdout),
            ("build_local", &config.modules.build_local),
            ("ops", &config.modules.ops),
        ] {
            if module.enabled {
                return Err(ConfigError::EnabledStubModule(name));
            }
        }
        config
            .modules
            .release
            .validate(&config.profile, &config.languages)
            .map_err(ConfigError::InvalidRelease)?;

        Ok(config)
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
    Io { path: PathBuf, source: io::Error },
    Parse(toml::de::Error),
    UnsupportedSchemaVersion(u32),
    EnabledStubModule(&'static str),
    InvalidRelease(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::UnsupportedSchemaVersion(_)
            | Self::EnabledStubModule(_)
            | Self::InvalidRelease(_) => None,
        }
    }
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolchainConfig {
    pub acme: AcmeToolchainConfig,
    pub gh_aw: GhAwToolchainConfig,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AcmeToolchainConfig {
    pub bootstrap: bool,
    pub target_version: String,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GhAwToolchainConfig {
    pub version: String,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetConfig {
    pub enforce_monthly: bool,
    pub enforce_ai_credits: bool,
    pub max_ai_credits_per_run: u32,
    pub reason: String,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnginesConfig {
    pub intake: EngineConfig,
    pub build_cloud: BuildCloudEngineConfig,
    pub review: ReviewEngineConfig,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConfig {
    pub engine: String,
    pub token_secret: String,
    pub controller_model: Option<ModelId>,
    pub detection_model: Option<ModelId>,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildCloudEngineConfig {
    pub engine: String,
    pub model: String,
    pub token_secret: String,
    pub controller_model: Option<ModelId>,
    pub detection_model: Option<ModelId>,
}

/// A literal model identifier, never a workflow expression or YAML fragment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ModelId(String);

impl JsonSchema for ModelId {
    fn schema_name() -> String {
        "ModelId".to_owned()
    }

    fn json_schema(generator: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        let mut schema = String::json_schema(generator).into_object();
        let validation = schema.string();
        validation.min_length = Some(1);
        validation.max_length = Some(128);
        validation.pattern = Some("^[A-Za-z0-9][A-Za-z0-9._-]*$".to_owned());
        schema.into()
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
pub struct ReviewEngineConfig {
    pub engine: String,
    pub enabled: bool,
    pub model_policy: String,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModulesConfig {
    pub intake: IntakeModuleConfig,
    pub spec: SpecModuleConfig,
    pub build_cloud: BuildCloudModuleConfig,
    pub ci: CiModuleConfig,
    pub merge: MergeModuleConfig,
    pub review: DisabledModuleConfig,
    pub holdout: DisabledModuleConfig,
    pub build_local: DisabledModuleConfig,
    #[schemars(schema_with = "release_module_schema")]
    pub release: ReleaseModuleConfig,
    pub ops: DisabledModuleConfig,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeModuleConfig {
    pub enabled: bool,
    pub gate: String,
    pub staged: bool,
    pub workflow_enabled: bool,
    pub roles: Vec<String>,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpecModuleConfig {
    pub enabled: bool,
    pub implementation: String,
    pub gate: String,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct BuildCloudModuleConfig {
    pub enabled: bool,
    pub gate: String,
    pub staged: bool,
    pub workflow_enabled: bool,
    pub assignment_enabled: bool,
    pub token_secret: String,
    pub token_configured: bool,
    pub token_verified: bool,
    pub max_repositories: u32,
    pub max_pull_requests: u32,
    pub target_minutes: u32,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CiModuleConfig {
    pub enabled: bool,
    #[serde(default)]
    pub management: CiManagement,
    pub gate: String,
    pub required_checks: Vec<String>,
    pub commands: Vec<String>,
    pub step_names: Vec<String>,
    pub provides: Vec<String>,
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
    pub implementation: String,
    pub gate: String,
    pub required_approvals: u32,
    pub require_extra_approval_for_unattributed_changes: bool,
    pub auto_merge: bool,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DisabledModuleConfig {
    pub enabled: bool,
}

#[derive(Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseModuleConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub implementation: Option<ReleaseImplementation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_label: Option<ReleaseLabel>,
}

fn release_module_schema(
    generator: &mut schemars::r#gen::SchemaGenerator,
) -> schemars::schema::Schema {
    let mut schema = ReleaseModuleConfig::json_schema(generator).into_object();
    schema.extensions.insert(
        "if".into(),
        serde_json::json!({
            "required": ["enabled"],
            "properties": {"enabled": {"const": true}}
        }),
    );
    schema.extensions.insert(
        "then".into(),
        serde_json::json!({
            "required": ["implementation", "release_label"],
            "properties": {
                "implementation": generator.subschema_for::<ReleaseImplementation>(),
                "release_label": generator.subschema_for::<ReleaseLabel>()
            }
        }),
    );
    schema.into()
}

impl ReleaseModuleConfig {
    pub(crate) fn validate(&self, profile: &str, languages: &[String]) -> Result<(), &'static str> {
        if self.enabled
            && (profile != "cli"
                || !matches!(languages, [language] if language == "rust")
                || self.implementation != Some(ReleaseImplementation::CargoDist)
                || self.release_label.is_none())
        {
            return Err(
                "enabled release requires Rust CLI, implementation cargo-dist and a literal release_label",
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ReleaseImplementation {
    #[serde(rename = "cargo-dist")]
    CargoDist,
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
    fn schema_name() -> String {
        "ReleaseLabel".to_owned()
    }

    fn json_schema(generator: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        let mut schema = String::json_schema(generator).into_object();
        let validation = schema.string();
        validation.min_length = Some(1);
        validation.max_length = Some(50);
        validation.pattern = Some(
            r"^[^\s${}`\x00-\x1f\x7f-\x9f]([^\r\n${}`\x00-\x1f\x7f-\x9f]*[^\s${}`\x00-\x1f\x7f-\x9f])?$"
                .to_owned(),
        );
        schema.into()
    }
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RiskConfig {
    #[serde(rename = "default")]
    pub default_level: String,
    pub auto_merge: Vec<String>,
    pub human_merge: Vec<String>,
    pub never_agent: Vec<String>,
    pub path_gate_enforced: bool,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BootstrapConfig {
    pub milestone: String,
    pub golden_source: String,
    pub live_loop_verified: bool,
    pub deferred: Vec<String>,
}
