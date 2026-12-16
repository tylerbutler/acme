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
    acme: RawFactoryConfig,
}

#[must_use]
pub fn factory_schema() -> schemars::schema::RootSchema {
    let mut schema = serde_json::to_value(schemars::schema_for!(FactoryDocument))
        .expect("generated JSON Schema should serialize");
    let release_intent = &mut schema["definitions"]["ReleaseIntentModuleConfig"];
    release_intent["oneOf"] = serde_json::json!([
        {
            "properties": { "implementation": { "const": "changie" } },
            "required": ["implementation", "changie"],
            "not": { "required": ["trellis"] }
        },
        {
            "properties": { "implementation": { "const": "trellis" } },
            "required": ["implementation", "trellis"],
            "not": { "required": ["changie"] }
        }
    ]);

    for field in ["app_id_secret", "app_private_key_secret"] {
        let secret = &mut release_intent["properties"][field];
        secret["pattern"] = serde_json::json!("^[A-Z][A-Z0-9_]*$");
        secret["not"] = serde_json::json!({ "pattern": "^GITHUB_" });
    }

    let changie = &mut schema["definitions"]["ChangieReleaseIntentConfig"]["properties"];
    changie["version_files"]["minItems"] = serde_json::json!(1);
    changie["version_files"]["items"]["pattern"] = serde_json::json!(
        "^[A-Za-z0-9._-][A-Za-z0-9._/-]*\\.toml:[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+)*$"
    );
    changie["version_files"]["items"]["not"] = serde_json::json!({
        "anyOf": [
            { "pattern": "(^|/)\\.\\.?(/|:)|//|/:" },
            { "pattern": "\\$\\{\\{" }
        ]
    });
    changie["pr_title_template"]["minLength"] = serde_json::json!(1);
    changie["pr_title_template"]["pattern"] =
        serde_json::json!("^(?:[^{}\\x00-\\x1f\\x7f]|\\{version\\})+$");
    changie["pr_title_template"]["not"] = serde_json::json!({ "pattern": "\\$\\{\\{" });
    changie["missing_entry_hint"]["pattern"] = serde_json::json!("^[^\\x00-\\x1f\\x7f]*$");
    changie["missing_entry_hint"]["not"] = serde_json::json!({ "pattern": "\\$\\{\\{" });

    let trellis = &mut schema["definitions"]["TrellisReleaseIntentConfig"]["properties"];
    for field in ["base_branch", "release_branch"] {
        let branch = &mut trellis[field];
        branch["pattern"] = serde_json::json!("^[^~^:?*\\\\[\\x00-\\x20\\x7f]+$");
        branch["not"] = serde_json::json!({
            "anyOf": [
                { "const": "@" },
                { "pattern": "(^/|/$|\\.$|\\.\\.|@\\{|//|(^|/)\\.|(^|/)[^/]*\\.lock(/|$))" },
                { "pattern": "\\$\\{\\{" }
            ]
        });
    }

    serde_json::from_value(schema).expect("augmented factory schema should remain valid")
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
            ("release", &config.modules.release),
            ("ops", &config.modules.ops),
        ] {
            if module.enabled {
                return Err(ConfigError::EnabledStubModule(name));
            }
        }
        if let Some(module) = &config.modules.release_intent {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }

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
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::UnsupportedSchemaVersion(_) | Self::EnabledStubModule(_) => None,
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
    pub release: DisabledModuleConfig,
    pub ops: DisabledModuleConfig,
    #[serde(default, skip_serializing_if = "release_intent_is_disabled")]
    pub release_intent: Option<ReleaseIntentModuleConfig>,
}

#[allow(clippy::ref_option)]
// Serde's `skip_serializing_if` callback receives a reference to the field.
fn release_intent_is_disabled(module: &Option<ReleaseIntentModuleConfig>) -> bool {
    module.as_ref().is_none_or(|module| !module.enabled)
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseIntentModuleConfig {
    pub enabled: bool,
    pub implementation: ReleaseIntentImplementation,
    #[serde(default = "default_release_app_id_secret")]
    pub app_id_secret: String,
    #[serde(default = "default_release_app_private_key_secret")]
    pub app_private_key_secret: String,
    #[serde(default)]
    pub runs_on: ReleaseRunner,
    #[serde(default)]
    pub changie: Option<ChangieReleaseIntentConfig>,
    #[serde(default)]
    pub trellis: Option<TrellisReleaseIntentConfig>,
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
    #[serde(rename = "ubuntu-22.04")]
    Ubuntu2204,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseVersionSource {
    #[default]
    Mise,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrellisReleaseMode {
    Hex,
    GitOnly,
    Mixed,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChangieReleaseIntentConfig {
    pub version_files: Vec<String>,
    #[serde(default = "default_true")]
    pub update_cargo_lock: bool,
    #[serde(default = "default_pr_title_template")]
    pub pr_title_template: String,
    #[serde(default)]
    pub missing_entry_hint: Option<String>,
    #[serde(default)]
    pub version_source: ReleaseVersionSource,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrellisReleaseIntentConfig {
    pub release_mode: TrellisReleaseMode,
    #[serde(default = "default_base_branch")]
    pub base_branch: String,
    #[serde(default = "default_release_branch")]
    pub release_branch: String,
    #[serde(default)]
    pub version_source: ReleaseVersionSource,
}

fn default_release_app_id_secret() -> String {
    "RELEASE_APP_ID".to_owned()
}

fn default_release_app_private_key_secret() -> String {
    "RELEASE_APP_PRIVATE_KEY".to_owned()
}

const fn default_true() -> bool {
    true
}

fn default_pr_title_template() -> String {
    "Release {version}".to_owned()
}

fn default_base_branch() -> String {
    "main".to_owned()
}

fn default_release_branch() -> String {
    "release/pending".to_owned()
}

impl ReleaseIntentModuleConfig {
    fn validate(&self) -> Result<(), String> {
        validate_secret_name("app_id_secret", &self.app_id_secret)?;
        validate_secret_name("app_private_key_secret", &self.app_private_key_secret)?;

        match self.implementation {
            ReleaseIntentImplementation::Changie => {
                if self.trellis.is_some() {
                    return Err("Changie release intent must not define a trellis table".to_owned());
                }
                let changie = self
                    .changie
                    .as_ref()
                    .ok_or_else(|| "Changie release intent requires a changie table".to_owned())?;
                changie.validate()
            }
            ReleaseIntentImplementation::Trellis => {
                if self.changie.is_some() {
                    return Err("Trellis release intent must not define a changie table".to_owned());
                }
                let trellis = self
                    .trellis
                    .as_ref()
                    .ok_or_else(|| "Trellis release intent requires a trellis table".to_owned())?;
                trellis.validate()
            }
        }
    }
}

impl ChangieReleaseIntentConfig {
    fn validate(&self) -> Result<(), String> {
        if self.version_files.is_empty() {
            return Err("Changie version_files must not be empty".to_owned());
        }
        for path in &self.version_files {
            validate_version_file(path)?;
        }
        validate_plain_string("pr_title_template", &self.pr_title_template)?;
        if self.pr_title_template.is_empty() || !valid_title_template(&self.pr_title_template) {
            return Err(
                "Changie pr_title_template may contain only the {version} placeholder".to_owned(),
            );
        }
        if let Some(hint) = &self.missing_entry_hint {
            validate_plain_string("missing_entry_hint", hint)?;
        }
        Ok(())
    }
}

impl TrellisReleaseIntentConfig {
    fn validate(&self) -> Result<(), String> {
        validate_branch("base_branch", &self.base_branch)?;
        validate_branch("release_branch", &self.release_branch)?;
        if self.base_branch == self.release_branch {
            return Err("Trellis base_branch and release_branch must be distinct".to_owned());
        }
        Ok(())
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

fn validate_version_file(value: &str) -> Result<(), String> {
    validate_plain_string("version_files", value)?;
    let Some((file, key)) = value.split_once(':') else {
        return Err(format!("invalid Changie version_files entry {value:?}"));
    };
    let valid_path_characters = file
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'/'));
    if file.is_empty()
        || key.is_empty()
        || value.matches(':').count() != 1
        || !file.as_bytes().ends_with(b".toml")
        || !valid_path_characters
        || Path::new(file).is_absolute()
        || file
            .split('/')
            .any(|component| component.is_empty() || matches!(component, "." | ".."))
        || file.contains(['\\', '*', '?', '[', ']'])
        || key
            .split('.')
            .any(|component| component.is_empty() || !is_toml_bare_key(component))
    {
        return Err(format!("invalid Changie version_files entry {value:?}"));
    }
    Ok(())
}

fn is_toml_bare_key(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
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

fn validate_branch(field: &str, value: &str) -> Result<(), String> {
    if value.contains("${{") {
        return Err(format!(
            "release-intent {field} must not contain GitHub Actions expressions"
        ));
    }
    let invalid = value.is_empty()
        || value == "@"
        || value.starts_with('/')
        || value.ends_with(['/', '.'])
        || value.contains("..")
        || value.contains("@{")
        || value.split('/').any(|part| {
            part.is_empty() || part.starts_with('.') || part.as_bytes().ends_with(b".lock")
        })
        || value.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        });
    if invalid {
        return Err(format!("invalid Trellis {field} Git branch name"));
    }
    Ok(())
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
