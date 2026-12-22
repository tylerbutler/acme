use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Eq, Serialize)]
pub struct FactoryConfig {
    // Keep the loaded path as runtime context, not configuration.
    #[serde(skip)]
    pub(crate) source_path: Option<PathBuf>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<BootstrapConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHubConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<ProjectSetting>,
}

impl PartialEq for FactoryConfig {
    fn eq(&self, other: &Self) -> bool {
        // The source path is runtime context. Compare only approved settings.
        self.schema_version == other.schema_version
            && self.repository == other.repository
            && self.coordinator == other.coordinator
            && self.profile == other.profile
            && self.languages == other.languages
            && self.autonomy == other.autonomy
            && self.solo == other.solo
            && self.toolchain == other.toolchain
            && self.budget == other.budget
            && self.engines == other.engines
            && self.modules == other.modules
            && self.risk == other.risk
            && self.bootstrap == other.bootstrap
            && self.github == other.github
            && self.settings == other.settings
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "BootstrapConfig")]
    bootstrap: Option<BootstrapConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubConfig")]
    github: Option<GitHubConfig>,
    #[serde(default)]
    settings: Vec<ProjectSetting>,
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
    let mut cargo_dist_cond = Schema::default();
    cargo_dist_cond.insert(
        "if".into(),
        serde_json::json!({
            "properties": {"modules": {"properties": {"release": {
                "required": ["enabled", "implementation"],
                "properties": {
                    "enabled": {"const": true},
                    "implementation": {"const": "cargo-dist"}
                }
            }}}}
        }),
    );
    cargo_dist_cond.insert(
        "then".into(),
        serde_json::json!({
            "properties": {
                "profile": {"const": "cli"},
                "languages": {"const": ["rust"]},
                "github": {
                    "properties": {
                        "ruleset": {
                            "properties": {
                                "bypass_actors": {"maxItems": 0}
                            }
                        }
                    }
                }
            }
        }),
    );
    let mut rust_coord_cond = Schema::default();
    rust_coord_cond.insert(
        "if".into(),
        serde_json::json!({
            "properties": {"modules": {"properties": {"release": {
                "required": ["enabled", "implementation"],
                "properties": {
                    "enabled": {"const": true},
                    "implementation": {"const": "rust_coordinated"}
                }
            }}}}
        }),
    );
    rust_coord_cond.insert(
        "then".into(),
        serde_json::json!({
            "properties": {
                "profile": {"enum": ["cli", "library"]},
                "languages": {"const": ["rust"]}
            }
        }),
    );
    let mut trellis_hex_cond = Schema::default();
    trellis_hex_cond.insert(
        "if".into(),
        serde_json::json!({
            "properties": {"modules": {"properties": {"release": {
                "required": ["enabled", "implementation"],
                "properties": {
                    "enabled": {"const": true},
                    "implementation": {"const": "trellis_hex"}
                }
            }}}}
        }),
    );
    trellis_hex_cond.insert(
        "then".into(),
        serde_json::json!({
            "properties": {
                "profile": {"const": "library"},
                "languages": {"contains": {"const": "gleam"}}
            }
        }),
    );
    json_schema!({
        "allOf": [
            generator.subschema_for::<RawFactoryConfig>(),
            cargo_dist_cond,
            rust_coord_cond,
            trellis_hex_cond
        ]
    })
}

#[must_use]
pub fn factory_schema() -> Schema {
    let mut schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<FactoryDocument>()
        .to_value();
    let management = &mut schema["definitions"]["IssueManagementConfig"];
    management["if"] = serde_json::json!({"properties": {"enabled": {"const": true}}});
    management["then"] = serde_json::json!({"required": ["report_issue"]});
    management["properties"]["coverage"]["propertyNames"] = serde_json::json!({
        "pattern": "^docs/specs/[A-Za-z0-9][A-Za-z0-9_.-]*\\.md$", "maxLength": 300
    });
    schema["definitions"]["ReleaseIntentModuleConfig"]["oneOf"] = serde_json::json!([
        release_intent_variant("changie", "trellis"),
        release_intent_variant("trellis", "changie")
    ]);
    schema["definitions"]["ModulesConfig"]["allOf"] = serde_json::json!([{
        "if": {
            "required": ["release_intent"],
            "properties": {
                "release": {
                    "required": ["enabled", "implementation"],
                    "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo-dist"}}
                },
                "release_intent": {
                    "required": ["enabled", "implementation"],
                    "properties": {"enabled": {"const": true}, "implementation": {"const": "changie"}}
                }
            }
        },
        "then": {"properties": {"release": {"properties": {"release_label": {"not": {"pattern": ","}}}}}}
    }]);

    for field in ["app_id_secret", "app_private_key_secret"] {
        let secret = &mut schema["definitions"]["ReleaseIntentModuleConfig"]["properties"][field];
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

    Schema::try_from(schema).expect("augmented factory schema should remain valid")
}

fn release_intent_variant(tool: &str, other: &str) -> Schema {
    json_schema!({
        "properties": {
            "implementation": {"const": tool},
            "settings": {"not": {"required": [other]}}
        },
        "required": ["implementation", tool],
        "not": {"required": [other]},
        "if": {"properties": {"enabled": {"const": true}}},
        "then": {
            "required": ["settings"],
            "properties": {"settings": {"required": [tool]}}
        }
    })
}

impl FactoryConfig {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let input = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_owned(),
            source,
        })?;
        let mut config = Self::from_toml(&input)?;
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
        reject_retired_cargo_dist_fields(document.get_ref())?;
        reject_retired_label_module(document.get_ref())?;
        let parsed = FactoryDocument::deserialize(toml::de::Deserializer::from(document))
            .map_err(ConfigError::Parse)?;
        let parsed = parsed.acme;
        if parsed.schema_version != 0 {
            return Err(ConfigError::UnsupportedSchemaVersion(parsed.schema_version));
        }
        let mut config = Self {
            source_path: None,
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
            settings: parsed.settings,
        };

        for setting in &config.settings {
            setting
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        config.modules.issue_management = config.modules.issue_management.filter(|m| m.enabled);
        if let Some(module) = &config.modules.issue_management {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        config
            .validate_github_settings()
            .map_err(ConfigError::InvalidGitHubSettings)?;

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
        config.validate_release_modules()?;
        config
            .modules
            .ci
            .validate()
            .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        Ok(config)
    }

    fn validate_release_modules(&self) -> Result<(), ConfigError> {
        let modules = &self.modules;
        modules
            .release
            .validate(
                &self.profile,
                &self.languages,
                &self.effective_ruleset_settings().bypass_actors,
            )
            .map_err(ConfigError::InvalidRelease)?;
        if let Some(module) = &modules.release_intent {
            module
                .validate()
                .map_err(|error| ConfigError::Parse(serde::de::Error::custom(error)))?;
        }
        let changie = modules.release_intent.as_ref().is_some_and(|module| {
            module.enabled && module.implementation == ReleaseIntentImplementation::Changie
        });
        if changie
            && modules.release.enabled
            && modules.release.implementation == Some(ReleaseImplementation::CargoDist)
            && modules
                .release
                .release_label
                .as_ref()
                .is_some_and(|label| label.as_str().contains(','))
        {
            return Err(ConfigError::InvalidRelease(
                "Changie release handoff requires a release_label without commas",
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

fn reject_retired_cargo_dist_fields(document: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    let mut value = document.get("acme");
    for key in ["modules", "release"] {
        value = value.and_then(|value| match value.get_ref() {
            toml::de::DeValue::Table(table) => table.get(key),
            _ => None,
        });
    }
    let Some(toml::de::DeValue::Table(release)) = value.map(toml::Spanned::get_ref) else {
        return Ok(());
    };
    let cargo_dist = release.get("implementation").is_some_and(|value| {
        matches!(value.get_ref(), toml::de::DeValue::String(value) if value.as_ref() == "cargo-dist")
    });
    if cargo_dist {
        if release.contains_key("publication_enabled") {
            return Err(ConfigError::InvalidRelease(
                "publication_enabled is retired for cargo-dist; remove it and set automatic_handoff_enabled explicitly (default false); this switch controls only Acme dispatch, not manual cargo-dist publication",
            ));
        }
        if ["dist_config", "targets", "binary", "include"]
            .iter()
            .any(|field| release.contains_key(*field))
        {
            return Err(ConfigError::InvalidRelease(
                "cargo-dist factory packaging fields are retired; remove dist_config, targets, binary and include and configure project-owned dist-workspace.toml",
            ));
        }
    }
    Ok(())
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GitHubIssueFormsConfig")]
    pub issue_forms: Option<GitHubIssueFormsConfig>,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GitHubIssueFormsConfig {
    pub blank_issues_enabled: bool,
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
pub struct ReviewEngineConfig {
    pub engine: String,
    pub enabled: bool,
    pub model_policy: String,
}

#[derive(Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModulesConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_forms: Option<ToggleModuleConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "IssueManagementConfig")]
    pub issue_management: Option<IssueManagementConfig>,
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
    #[serde(default, skip_serializing_if = "release_intent_is_disabled")]
    pub release_intent: Option<ReleaseIntentModuleConfig>,
}

impl ModulesConfig {
    #[must_use]
    pub fn issue_management_enabled(&self) -> bool {
        self.issue_management
            .as_ref()
            .is_some_and(|module| module.enabled)
    }

    #[must_use]
    pub fn issue_forms_enabled(&self) -> bool {
        self.issue_forms
            .as_ref()
            .is_some_and(|module| module.enabled)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToggleModuleConfig {
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IssueManagementConfig {
    pub enabled: bool,
    #[serde(default)]
    #[schemars(with = "std::num::NonZeroU32")]
    pub report_issue: Option<std::num::NonZeroU32>,
    #[serde(default)]
    pub coverage: std::collections::BTreeMap<String, std::num::NonZeroU32>,
    #[serde(default)]
    #[schemars(with = "WeeklySchedule")]
    pub schedule: Option<WeeklySchedule>,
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
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.report_issue.is_none() {
            return Err("enabled issue_management requires a positive report_issue".into());
        }
        if self
            .schedule
            .as_ref()
            .is_some_and(|s| s.day > 6 || s.hour > 23 || s.minute > 59)
        {
            return Err("issue_management.schedule requires a UTC weekday (0-6), hour (0-23) and minute (0-59)".into());
        }
        for path in self.coverage.keys() {
            let name = path
                .strip_prefix("docs/specs/")
                .and_then(|p| p.strip_suffix(".md"));
            if path.len() > 300
                || !name.is_some_and(|name| {
                    name.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
            {
                return Err(format!(
                    "invalid issue_management.coverage spec path: {path}"
                ));
            }
        }
        Ok(())
    }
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
    #[serde(default)]
    pub settings: ReleaseIntentSettings,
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

#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseIntentSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "exact_pin_schema")]
    pub changie: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "exact_pin_schema")]
    pub trellis: Option<String>,
}

fn exact_pin_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "pattern": r"^v?(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}(?:-[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?(?:\+[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?$"
    })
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare_command: Option<String>,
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
        let (tool, pin, other, unexpected) = match self.implementation {
            ReleaseIntentImplementation::Changie => (
                "changie",
                &self.settings.changie,
                "trellis",
                &self.settings.trellis,
            ),
            ReleaseIntentImplementation::Trellis => (
                "trellis",
                &self.settings.trellis,
                "changie",
                &self.settings.changie,
            ),
        };
        if unexpected.is_some() {
            return Err(format!(
                "release_intent implementation {tool} does not declare {other} in [acme.modules.release_intent.settings]"
            ));
        }
        if let Some(pin) = pin {
            if !crate::release_intent::is_exact_tool_version(pin) {
                return Err(format!(
                    "[acme.modules.release_intent.settings] {tool} requires an exact pinned version"
                ));
            }
        } else if self.enabled {
            return Err(format!(
                "enabled release_intent requires {tool}; add {tool} to [acme.modules.release_intent.settings]"
            ));
        }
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
        if let Some(command) = &self.prepare_command {
            validate_ci_plain_string("prepare_command", command)?;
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementation: Option<CiImplementation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msrv: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gleam: Option<GleamCiConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_checks: Vec<CiProjectCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<CiReusableWorkflowCall>,
    pub gate: String,
    pub required_checks: Vec<String>,
    pub commands: Vec<String>,
    pub step_names: Vec<String>,
    pub provides: Vec<String>,
}

impl CiModuleConfig {
    #[must_use]
    pub fn effective_implementation(&self) -> CiImplementation {
        self.implementation.unwrap_or(CiImplementation::Rust)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.management == CiManagement::Existing
            && (self.implementation.is_some()
                || self.msrv.is_some()
                || self.gleam.is_some()
                || !self.project_checks.is_empty()
                || !self.workflows.is_empty())
        {
            return Err(
                "existing CI must not set implementation, msrv, gleam, project_checks or workflows"
                    .to_owned(),
            );
        }
        let implementation = self.effective_implementation();
        if let Some(msrv) = &self.msrv {
            if implementation != CiImplementation::Rust {
                return Err("ci.msrv is valid only for Rust CI".to_owned());
            }
            if !is_pinned_rust_version(msrv) {
                return Err(
                    "ci.msrv must be a pinned Rust version such as 1.88 or 1.88.0".to_owned(),
                );
            }
        }
        if let Some(gleam) = &self.gleam {
            if !matches!(
                implementation,
                CiImplementation::Gleam | CiImplementation::TrellisWorkspace
            ) {
                return Err("ci.gleam is valid only for gleam or trellis_workspace CI".to_owned());
            }
            validate_version_list("ci.gleam.erlang_versions", &gleam.erlang_versions)?;
            validate_version_list("ci.gleam.node_versions", &gleam.node_versions)?;
        }
        for check in &self.project_checks {
            validate_ci_plain_string("ci.project_checks.name", &check.name)?;
            validate_ci_plain_string("ci.project_checks.command", &check.command)?;
        }
        for workflow in &self.workflows {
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
    pub erlang_versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(
        description = "Allow Acme-initiated cargo-dist dispatch. Defaults to false; does not control manual cargo-dist releases or cancel dispatched runs."
    )]
    pub automatic_handoff_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<ReleaseTarget>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub implementation: Option<ReleaseImplementation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_label: Option<ReleaseLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dist_config: Option<ReleaseDistConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<ReleaseBinaryName>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<ReleaseIncludePath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust_coordinated: Option<RustCoordinatedReleaseConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trellis_hex: Option<TrellisHexReleaseConfig>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "Serde requires a reference."
)]
const fn is_false(value: &bool) -> bool {
    !*value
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

fn release_module_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = ReleaseModuleConfig::json_schema(generator);
    schema.insert(
        "allOf".into(),
        serde_json::Value::Array(release_module_schema_rules(generator)),
    );
    schema
}

fn release_module_schema_rules(generator: &mut SchemaGenerator) -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "properties": {
                "targets": {
                    "type": "array",
                    "minItems": 1,
                    "uniqueItems": true,
                    "items": generator.subschema_for::<ReleaseTarget>()
                }
            }
        }),
        serde_json::json!({
            "if": {"anyOf": [
                {"required": ["targets"]},
                {"required": ["automatic_handoff_enabled"], "properties": {"automatic_handoff_enabled": {"const": true}}}
            ]},
            "then": {"required": ["implementation"], "properties": {"implementation": {"const": "cargo-dist"}}}
        }),
        serde_json::json!({
            "if": {"required": ["enabled"], "properties": {"enabled": {"const": true}}},
            "then": {
                "required": ["implementation"],
                "properties": {"implementation": generator.subschema_for::<ReleaseImplementation>()}
            }
        }),
        serde_json::json!({
            "if": {
                "required": ["enabled", "implementation"],
                "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo-dist"}}
            },
            "then": {
                "required": ["release_label"],
                "properties": {
                    "release_label": generator.subschema_for::<ReleaseLabel>()
                }
            }
        }),
        retired_cargo_dist_fields_schema(),
        serde_json::json!({
            "if": {
                "required": ["enabled", "implementation"],
                "properties": {"enabled": {"const": true}, "implementation": {"const": "rust_coordinated"}}
            },
            "then": {
                "required": ["rust_coordinated"],
                "properties": {"rust_coordinated": generator.subschema_for::<RustCoordinatedReleaseConfig>()}
            }
        }),
        serde_json::json!({
            "if": {
                "required": ["enabled", "implementation"],
                "properties": {"enabled": {"const": true}, "implementation": {"const": "trellis_hex"}}
            },
            "then": {
                "required": ["trellis_hex"],
                "properties": {"trellis_hex": generator.subschema_for::<TrellisHexReleaseConfig>()}
            }
        }),
        serde_json::json!({
            "if": {
                "required": ["enabled", "dist_config"],
                "properties": {"enabled": {"const": true}, "dist_config": {"const": "generated"}}
            },
            "then": {
                "required": ["binary", "include"],
                "properties": {
                    "binary": generator.subschema_for::<ReleaseBinaryName>(),
                    "include": {
                        "type": "array",
                        "minItems": 1,
                        "uniqueItems": true,
                        "items": generator.subschema_for::<ReleaseIncludePath>()
                    }
                }
            }
        }),
        serde_json::json!({
            "if": {
                "required": ["enabled", "dist_config"],
                "properties": {"enabled": {"const": true}, "dist_config": {"const": "existing"}}
            },
            "then": {
                "properties": {"binary": {"type": "null"}, "include": {"maxItems": 0}}
            }
        }),
    ]
}

fn retired_cargo_dist_fields_schema() -> serde_json::Value {
    serde_json::json!({
        "if": {
            "required": ["implementation"],
            "properties": {"implementation": {"const": "cargo-dist"}}
        },
        "then": {
            "description": "Remove retired cargo-dist factory fields. Set automatic_handoff_enabled explicitly; move packaging settings to project-owned cargo-dist configuration.",
            "not": {"anyOf": [
                {"required": ["publication_enabled"]},
                {"required": ["dist_config"]},
                {"required": ["targets"]},
                {"required": ["binary"]},
                {"required": ["include"]}
            ]}
        }
    })
}

impl ReleaseModuleConfig {
    #[must_use]
    pub fn effective_targets(&self) -> Vec<ReleaseTarget> {
        ReleaseTarget::ALL
            .into_iter()
            .filter(|target| {
                self.targets
                    .as_ref()
                    .is_none_or(|targets| targets.contains(target))
            })
            .collect()
    }

    pub(crate) fn validate(
        &self,
        profile: &str,
        languages: &[String],
        bypass_actors: &[BypassActorConfig],
    ) -> Result<(), &'static str> {
        if (self.automatic_handoff_enabled || self.targets.is_some())
            && self.implementation != Some(ReleaseImplementation::CargoDist)
        {
            return Err("automatic_handoff_enabled and targets require implementation cargo-dist");
        }
        if self.implementation == Some(ReleaseImplementation::CargoDist)
            && (self.dist_config.is_some()
                || self.targets.is_some()
                || self.binary.is_some()
                || !self.include.is_empty())
        {
            return Err(
                "cargo-dist factory packaging fields are retired; remove dist_config, targets, binary and include and configure project-owned cargo-dist files",
            );
        }
        if let Some(targets) = &self.targets {
            if targets.is_empty()
                || targets
                    .iter()
                    .enumerate()
                    .any(|(index, target)| targets[..index].contains(target))
            {
                return Err("release targets must be nonempty and unique");
            }
        }
        if !self.enabled {
            return Ok(());
        }
        match self.implementation {
            Some(ReleaseImplementation::CargoDist) => {
                self.validate_cargo_dist(profile, languages, bypass_actors)
            }
            Some(ReleaseImplementation::RustCoordinated) => {
                self.validate_rust_coordinated(profile, languages)
            }
            Some(ReleaseImplementation::TrellisHex) => {
                self.validate_trellis_hex(profile, languages)
            }
            None => Err(
                "enabled release requires an implementation (cargo-dist, rust_coordinated, or trellis_hex)",
            ),
        }
    }

    fn validate_cargo_dist(
        &self,
        profile: &str,
        languages: &[String],
        bypass_actors: &[BypassActorConfig],
    ) -> Result<(), &'static str> {
        if self.rust_coordinated.is_some() || self.trellis_hex.is_some() {
            return Err("cargo-dist release must not set rust_coordinated or trellis_hex");
        }
        if profile != "cli"
            || !matches!(languages, [language] if language == "rust")
            || self.release_label.is_none()
        {
            return Err(
                "enabled release requires Rust CLI, implementation cargo-dist and a literal release_label",
            );
        }
        if !bypass_actors.is_empty() {
            return Err("enabled release requires empty acme.github.ruleset.bypass_actors");
        }
        Ok(())
    }

    fn validate_rust_coordinated(
        &self,
        profile: &str,
        languages: &[String],
    ) -> Result<(), &'static str> {
        if self.trellis_hex.is_some() || self.release_label.is_some() || self.dist_config.is_some()
        {
            return Err(
                "rust_coordinated release must not set trellis_hex, release_label, or top-level dist_config",
            );
        }
        if !matches!(profile, "cli" | "library")
            || !matches!(languages, [language] if language == "rust")
        {
            return Err("rust_coordinated release requires a Rust CLI or Rust library");
        }
        let coordinated = self
            .rust_coordinated
            .as_ref()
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
                if self.binary.is_none() || self.include.is_empty() {
                    return Err(
                        "rust_coordinated with cargo_dist = \"generated\" requires binary and nonempty include",
                    );
                }
            }
            Some(ReleaseDistConfig::Existing) | None => {
                if self.binary.is_some() || !self.include.is_empty() {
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

    fn validate_trellis_hex(
        &self,
        profile: &str,
        languages: &[String],
    ) -> Result<(), &'static str> {
        if self.rust_coordinated.is_some()
            || self.release_label.is_some()
            || self.dist_config.is_some()
            || self.binary.is_some()
            || !self.include.is_empty()
        {
            return Err("trellis_hex release must not set cargo-dist or rust_coordinated fields");
        }
        if profile != "library" || !languages.iter().any(|lang| lang == "gleam") {
            return Err("trellis_hex release requires a Gleam or mixed Gleam/Rust library");
        }
        let hex = self
            .trellis_hex
            .as_ref()
            .ok_or("trellis_hex release requires a trellis_hex table")?;
        if validate_secret_name("hex_api_key_secret", &hex.hex_api_key_secret).is_err()
            || validate_secret_name("app_id_secret", &hex.app_id_secret).is_err()
            || validate_secret_name("app_private_key_secret", &hex.app_private_key_secret).is_err()
        {
            return Err("invalid trellis_hex secret name");
        }
        if let Some(workflow) = hex.qualification_workflow.as_deref() {
            if validate_local_reusable_workflow(workflow).is_err() {
                return Err("invalid trellis_hex qualification_workflow");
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
pub struct RustCoordinatedReleaseConfig {
    #[serde(default = "default_crates_io_enabled")]
    pub crates_io: bool,
    #[serde(
        default = "default_crates_io_token_secret",
        skip_serializing_if = "Option::is_none"
    )]
    pub crates_io_token_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_dist: Option<ReleaseDistConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_publish_workflow: Option<String>,
}

fn default_hex_api_key_secret() -> String {
    "HEX_API_KEY".to_owned()
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrellisHexReleaseConfig {
    #[serde(default)]
    pub workspace: bool,
    #[serde(default = "default_hex_api_key_secret")]
    pub hex_api_key_secret: String,
    #[serde(default = "default_release_app_id_secret")]
    pub app_id_secret: String,
    #[serde(default = "default_release_app_private_key_secret")]
    pub app_private_key_secret: String,
    #[serde(default)]
    pub lockfile_refresh: bool,
    #[serde(default)]
    pub require_sbom_attestation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification_workflow: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseDistConfig {
    Generated,
    Existing,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ReleaseImplementation {
    #[serde(rename = "cargo-dist")]
    CargoDist,
    #[serde(rename = "rust_coordinated")]
    RustCoordinated,
    #[serde(rename = "trellis_hex")]
    TrellisHex,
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
