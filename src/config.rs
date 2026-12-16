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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHubConfig>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubConfig")]
    github: Option<GitHubConfig>,
}

#[derive(Deserialize, JsonSchema)]
struct FactoryDocument {
    acme: RawFactoryConfig,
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
            github: parsed.github,
        };

        config
            .validate_github_settings()
            .map_err(ConfigError::InvalidGitHubSettings)?;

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
    InvalidGitHubSettings(String),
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
            Self::InvalidGitHubSettings(message) => {
                write!(f, "invalid factory config at acme.github: {message}")
            }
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

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GitHubRulesetConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    #[schemars(
        length(min = 1),
        regex(
            pattern = r"^(?![\s\S]*[\u0000-\u001f\u007f-\u009f])[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000](?:[\s\S]*[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000])?$"
        )
    )]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub required_linear_history: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub required_review_thread_resolution: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<RequiredStatusCheckConfig>")]
    #[schemars(length(min = 1))]
    pub required_status_checks: Option<Vec<RequiredStatusCheckConfig>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<BypassActorConfig>")]
    pub bypass_actors: Option<Vec<BypassActorConfig>>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredStatusCheckConfig {
    #[schemars(
        length(min = 1),
        regex(
            pattern = r"^(?![\s\S]*[\u0000-\u001f\u007f-\u009f])[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000](?:[\s\S]*[^\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028-\u2029\u202f\u205f\u3000])?$"
        )
    )]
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
    pub(crate) required_linear_history: bool,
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
            required_linear_history: configured
                .and_then(|ruleset| ruleset.required_linear_history)
                .unwrap_or(false),
            required_review_thread_resolution: configured
                .and_then(|ruleset| ruleset.required_review_thread_resolution)
                .unwrap_or(true),
            required_status_checks: configured
                .and_then(|ruleset| ruleset.required_status_checks.clone())
                .unwrap_or_else(|| {
                    self.modules
                        .ci
                        .required_checks
                        .iter()
                        .map(|context| RequiredStatusCheckConfig {
                            context: context.clone(),
                            integration_id: Some(15368),
                        })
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
        if let Some(checks) = &ruleset.required_status_checks {
            if checks.is_empty() {
                return Err(
                    "ruleset.required_status_checks must not be empty when specified".to_owned(),
                );
            }
            let mut contexts = std::collections::BTreeSet::new();
            for check in checks {
                if !valid_setting_name(&check.context) {
                    return Err("ruleset.required_status_checks contexts must be nonempty and contain no control characters or leading/trailing whitespace".to_owned());
                }
                if check
                    .integration_id
                    .is_some_and(|integration_id| integration_id <= 0)
                {
                    return Err(
                        "ruleset.required_status_checks integration_id must be positive".to_owned(),
                    );
                }
                if !contexts.insert(check.context.as_str()) {
                    return Err(format!(
                        "duplicate required status check context {:?}",
                        check.context
                    ));
                }
            }
            let configured_contexts: Vec<_> =
                checks.iter().map(|check| check.context.as_str()).collect();
            let ci_contexts: Vec<_> = self
                .modules
                .ci
                .required_checks
                .iter()
                .map(String::as_str)
                .collect();
            if configured_contexts != ci_contexts {
                return Err(
                    "ruleset.required_status_checks contexts must match modules.ci.required_checks in order"
                        .to_owned(),
                );
            }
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

fn positive_i64_schema(
    generator: &mut schemars::r#gen::SchemaGenerator,
) -> schemars::schema::Schema {
    let mut schema = i64::json_schema(generator).into_object();
    schema.number().minimum = Some(1.0);
    // Excluding 2^63 exactly caps IDs at i64::MAX without f64 rounding it up.
    schema.extensions.insert(
        "exclusiveMaximum".to_owned(),
        serde_json::json!(1_u64 << 63),
    );
    schema.into()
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
