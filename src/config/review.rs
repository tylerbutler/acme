use super::ModuleSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::json;
use std::collections::BTreeMap;

const fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReviewModuleConfig {
    pub enabled: bool,
    pub reviewers: BTreeMap<String, CopilotCodeReviewConfig>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReviewModuleInput {
    enabled: bool,
    #[serde(default)]
    reviewers: BTreeMap<String, CopilotCodeReviewConfig>,
}

impl<'de> Deserialize<'de> for ReviewModuleConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let input = ReviewModuleInput::deserialize(deserializer)?;
        let config = Self {
            enabled: input.enabled,
            reviewers: input.reviewers,
        };
        config.validate().map_err(D::Error::custom)?;
        Ok(config)
    }
}

impl ReviewModuleConfig {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.enabled && self.reviewers.is_empty() {
            return Err("acme.modules.review requires at least one reviewer when enabled".into());
        }
        if self.reviewers.len() > 1 {
            return Err(
                "acme.modules.review allows at most one copilot_code_review reviewer".into(),
            );
        }
        for (name, reviewer) in &self.reviewers {
            let valid_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            if name.is_empty()
                || name.len() > 32
                || !name.bytes().all(|byte| valid_edge(byte) || byte == b'-')
                || !valid_edge(name.as_bytes()[0])
                || !valid_edge(name.as_bytes()[name.len() - 1])
            {
                return Err(format!(
                    "invalid review reviewer name {name:?}; use 1 to 32 lowercase letters, digits or hyphens, with a letter or digit at each end"
                ));
            }
            reviewer.validate()?;
        }
        Ok(())
    }
}

impl ModuleSettings for ReviewModuleConfig {
    fn enabled(&self) -> bool {
        self.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn has_retained_settings(&self) -> bool {
        !self.reviewers.is_empty()
    }
}

impl JsonSchema for ReviewModuleConfig {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ReviewModuleConfig".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = ReviewModuleInput::json_schema(generator).to_value();
        schema["properties"]["reviewers"]["maxProperties"] = json!(1);
        schema["properties"]["reviewers"]["propertyNames"] = json!({
            "minLength": 1, "maxLength": 32,
            "pattern": "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$"
        });
        schema["allOf"] = json!([{
            "if": {"required": ["enabled"], "properties": {"enabled": {"const": true}}},
            "then": {"required": ["reviewers"], "properties": {"reviewers": {"minProperties": 1}}}
        }]);
        Schema::try_from(schema).expect("valid review module schema")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CopilotCodeReviewConfig {
    pub implementation: ReviewImplementation,
    pub automatic: bool,
    pub review_drafts: bool,
    pub review_on_push: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<ReviewEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_severity: Option<ReviewSeverity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_instructions_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cross_repo_context_enabled: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopilotCodeReviewInput {
    implementation: ReviewImplementation,
    #[serde(default = "default_true")]
    automatic: bool,
    #[serde(default)]
    review_drafts: bool,
    #[serde(default)]
    review_on_push: bool,
    #[serde(default)]
    #[schemars(with = "ReviewEffort")]
    effort: Option<ReviewEffort>,
    #[serde(default)]
    #[schemars(with = "ReviewSeverity")]
    min_severity: Option<ReviewSeverity>,
    #[serde(default)]
    #[schemars(with = "bool")]
    custom_instructions_enabled: Option<bool>,
    #[serde(default)]
    #[schemars(with = "bool")]
    mcp_enabled: Option<bool>,
    #[serde(default)]
    #[schemars(with = "bool")]
    cross_repo_context_enabled: Option<bool>,
}

impl<'de> Deserialize<'de> for CopilotCodeReviewConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        if value.as_table().is_some_and(|table| {
            table.contains_key("model")
                || table
                    .get("engine")
                    .and_then(toml::Value::as_table)
                    .is_some_and(|engine| engine.contains_key("model"))
        }) {
            return Err(D::Error::custom(
                "copilot_code_review does not support model selection; use effort instead",
            ));
        }
        let input = CopilotCodeReviewInput::deserialize(value).map_err(D::Error::custom)?;
        let config = Self {
            implementation: input.implementation,
            automatic: input.automatic,
            review_drafts: input.review_drafts,
            review_on_push: input.review_on_push,
            effort: input.effort,
            min_severity: input.min_severity,
            custom_instructions_enabled: input.custom_instructions_enabled,
            mcp_enabled: input.mcp_enabled,
            cross_repo_context_enabled: input.cross_repo_context_enabled,
        };
        config.validate().map_err(D::Error::custom)?;
        Ok(config)
    }
}

impl CopilotCodeReviewConfig {
    fn validate(&self) -> Result<(), String> {
        if !self.automatic && (self.review_drafts || self.review_on_push) {
            return Err("review_drafts and review_on_push require automatic = true".into());
        }
        Ok(())
    }
}

impl JsonSchema for CopilotCodeReviewConfig {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "CopilotCodeReviewConfig".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = CopilotCodeReviewInput::json_schema(generator);
        schema.insert(
            "allOf".into(),
            json!([{
                "if": {"required": ["automatic"], "properties": {"automatic": {"const": false}}},
                "then": {"properties": {
                    "review_drafts": {"const": false}, "review_on_push": {"const": false}
                }}
            }]),
        );
        schema
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewImplementation {
    CopilotCodeReview,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewEffort {
    Lite,
    Balanced,
    Max,
    Adaptive,
}

impl ReviewEffort {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lite => "lite",
            Self::Balanced => "balanced",
            Self::Max => "max",
            Self::Adaptive => "adaptive",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewSeverity {
    Low,
    Medium,
    High,
}

impl ReviewSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    #[must_use]
    pub const fn severity_filter(self) -> &'static str {
        match self {
            Self::Low => "no_filter",
            Self::Medium => "low",
            Self::High => "low_and_medium",
        }
    }
}
