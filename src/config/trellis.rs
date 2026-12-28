use super::{ConfigError, FactoryConfig, Schema, SchemaGenerator};
use schemars::{JsonSchema, json_schema};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrellisReleaseConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "package_schema")]
    pub sbom_package: Option<String>,
}

impl TrellisReleaseConfig {
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.sbom_package.as_deref().is_some_and(|value| {
            !value.starts_with(|c: char| c.is_ascii_lowercase())
                || !value
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        }) {
            return Err(
                "release.trellis.sbom_package requires a literal root Gleam package name; native lifecycle and root-package qualification remain required",
            );
        }
        Ok(())
    }

    pub(super) fn validate_connection(config: &FactoryConfig) -> Result<(), &'static str> {
        if config
            .modules
            .release_intent
            .as_ref()
            .is_some_and(|intent| intent.enabled)
        {
            return Err(
                "enabled release.trellis selects the complete native pipeline; disable release_intent to avoid a second release-PR writer",
            );
        }
        Ok(())
    }
}

pub(super) fn reject_retired_settings(table: &toml::de::DeTable<'_>) -> Result<(), ConfigError> {
    for (field, guidance) in [
        ("base_branch", "use native [tools.trellis.ci].base"),
        (
            "release_branch",
            "the native generator fixes release/pending",
        ),
        ("runs_on", "the native generator fixes the runner"),
        (
            "hex_api_key_secret",
            "the native generator fixes HEXPM_API_KEY",
        ),
        (
            "publication_token_secret",
            "the native generator does not support a publication-token override",
        ),
        (
            "adopt_legacy_tags",
            "legacy adoption needs a separately qualified native migration",
        ),
        (
            "qualification_workflow",
            "use native [tools.trellis.ci.qualify].workflow",
        ),
        (
            "lockfile_refresh",
            "the native lockfile-follow-up connection remains unsupported until qualified",
        ),
        ("app_id_secret", "the native generator fixes RELEASE_APP_ID"),
        (
            "app_private_key_secret",
            "the native generator fixes RELEASE_APP_PRIVATE_KEY",
        ),
        (
            "release_mode",
            "remove it; native [tools.trellis.publish.lifecycle] settings determine package lifecycles",
        ),
        (
            "require_sbom_attestation",
            "replace it with sbom_package to select the complete qualified SBOM path",
        ),
        (
            "workspace",
            "remove it; native [tools.trellis] owns member discovery",
        ),
    ] {
        if table.contains_key(field) {
            return Err(ConfigError::Parse(serde::de::Error::custom(format!(
                "acme.modules.release.trellis.{field} is retired; {guidance}; review project-owned native configuration instead of duplicating it in Acme"
            ))));
        }
    }
    Ok(())
}

pub fn execution_unavailable(config: &FactoryConfig) -> Option<&'static str> {
    config
        .modules
        .release
        .as_ref()
        .filter(|module| module.enabled && module.trellis().is_some())
        .map(|_| {
            "canonical release.trellis execution is not available yet: spec 0032 task B requires human-merged local foundations (#377) and native generated-workflow qualification; retain the existing publisher until the complete replacement ships; do not activate a second publisher"
        })
}

fn package_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "string", "pattern": "^[a-z][a-z0-9_]*$"})
}
