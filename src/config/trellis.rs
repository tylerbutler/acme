use super::{
    FactoryConfig, ReleaseIntentImplementation, ReleaseRunner, Schema, SchemaGenerator,
    TrellisReleaseMode, branch_schema, default_base_branch, default_release_branch,
    release_secret_schema, validate_branch, validate_local_reusable_workflow, validate_secret_name,
};
use schemars::{JsonSchema, json_schema};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(transform = integration_schema)]
pub struct TrellisReleaseConfig {
    pub release_mode: TrellisReleaseMode,
    #[serde(default = "default_base_branch")]
    #[schemars(schema_with = "branch_schema")]
    pub base_branch: String,
    #[serde(default = "default_release_branch")]
    #[schemars(schema_with = "branch_schema")]
    pub release_branch: String,
    #[serde(default)]
    pub runs_on: ReleaseRunner,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub hex_api_key_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub publication_token_secret: Option<String>,
    #[serde(default)]
    pub adopt_legacy_tags: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "package_schema")]
    pub sbom_package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "qualification_schema")]
    pub qualification_workflow: Option<String>,
    #[serde(default)]
    pub lockfile_refresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub app_id_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "release_secret_schema")]
    pub app_private_key_secret: Option<String>,
}

impl TrellisReleaseConfig {
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if validate_branch("base_branch", &self.base_branch).is_err()
            || validate_branch("release_branch", &self.release_branch).is_err()
            || self.base_branch == self.release_branch
        {
            return Err("release.trellis requires distinct valid base_branch and release_branch");
        }
        for (field, value) in [
            ("hex_api_key_secret", &self.hex_api_key_secret),
            ("publication_token_secret", &self.publication_token_secret),
            ("app_id_secret", &self.app_id_secret),
            ("app_private_key_secret", &self.app_private_key_secret),
        ] {
            if value
                .as_deref()
                .is_some_and(|value| validate_secret_name(field, value).is_err())
            {
                return Err(
                    "release.trellis secret names must match [A-Z][A-Z0-9_]* without GITHUB_",
                );
            }
        }
        match self.release_mode {
            TrellisReleaseMode::GitOnly if self.hex_api_key_secret.is_some() => {
                return Err("release.trellis.hex_api_key_secret is not allowed in git_only mode");
            }
            TrellisReleaseMode::Hex | TrellisReleaseMode::Mixed
                if self.hex_api_key_secret.is_none() =>
            {
                return Err(
                    "release.trellis.hex_api_key_secret is required in hex and mixed modes",
                );
            }
            _ => {}
        }
        if !self.lockfile_refresh
            && (self.app_id_secret.is_some() || self.app_private_key_secret.is_some())
        {
            return Err(
                "release.trellis App secret fields require lockfile_refresh = true; preparation secrets belong in release_intent",
            );
        }
        if let Some(package) = &self.sbom_package {
            if self.release_mode != TrellisReleaseMode::Hex || !valid_package(package) {
                return Err(
                    "release.trellis.sbom_package requires hex mode and a literal root Gleam package name; mixed/workspace attestation is not qualified",
                );
            }
        }
        if self
            .qualification_workflow
            .as_deref()
            .is_some_and(|path| !valid_qualification(path))
        {
            return Err(
                "release.trellis.qualification_workflow requires ./.github/workflows/NAME.yml, distinct from Acme release callers",
            );
        }
        Ok(())
    }

    pub(super) fn validate_connection(&self, config: &FactoryConfig) -> Result<(), &'static str> {
        let Some(intent) = config.modules.release_intent.as_ref().filter(|m| m.enabled) else {
            return Ok(());
        };
        if intent.implementation() != ReleaseIntentImplementation::Trellis {
            return Err(
                "enabled release.trellis requires Trellis release_intent when both modules are enabled",
            );
        }
        let intent = intent.trellis().expect("Trellis intent variant");
        if self.base_branch != intent.base_branch
            || self.release_branch != intent.release_branch
            || self.release_mode != intent.release_mode
        {
            return Err(
                "release.trellis and release_intent.trellis must match effective base_branch, release_branch and release_mode",
            );
        }
        Ok(())
    }
}

pub fn execution_unavailable(config: &FactoryConfig) -> Option<&'static str> {
    config
        .modules
        .release
        .as_ref()
        .filter(|module| module.enabled && module.trellis().is_some())
        .map(|_| {
            "canonical release.trellis execution is not available yet: spec 0032 task B requires human-merged runtime qualification (#378) and local foundations (#377); retain the existing publisher until the complete replacement ships; do not activate a second publisher"
        })
}

fn valid_package(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_lowercase())
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn valid_qualification(path: &str) -> bool {
    validate_local_reusable_workflow(path).is_ok()
        && std::path::Path::new(path)
            .extension()
            .is_some_and(|extension| extension == "yml")
        && !matches!(
            path,
            "./.github/workflows/acme-release.yml"
                | "./.github/workflows/release-intent.yml"
                | "./.github/workflows/changelog-check.yml"
        )
}

fn package_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "string", "pattern": "^[a-z][a-z0-9_]*$"})
}

fn qualification_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "pattern": "^\\./\\.github/workflows/[A-Za-z0-9_-][A-Za-z0-9._-]*\\.yml$",
        "not": {"anyOf": [
            {"pattern": "\\.\\."},
            {"enum": [
                "./.github/workflows/acme-release.yml",
                "./.github/workflows/release-intent.yml",
                "./.github/workflows/changelog-check.yml"
            ]}
        ]}
    })
}

fn integration_schema(schema: &mut Schema) {
    schema.insert("allOf".into(), serde_json::json!([{
        "if": {"properties": {"release_mode": {"const": "git_only"}}, "required": ["release_mode"]},
        "then": {"not": {"required": ["hex_api_key_secret"]}},
        "else": {"required": ["hex_api_key_secret"]}
    }, {
        "if": {"properties": {"lockfile_refresh": {"const": true}}, "required": ["lockfile_refresh"]},
        "else": {"not": {"anyOf": [
            {"required": ["app_id_secret"]}, {"required": ["app_private_key_secret"]}
        ]}}
    }, {
        "if": {"required": ["sbom_package"]},
        "then": {"properties": {"release_mode": {"const": "hex"}}}
    }]));
}
