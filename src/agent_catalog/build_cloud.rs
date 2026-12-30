use super::workflow::{environment_selection, json, render_engine, replace, source};
use super::{AgentModel, AgentSettings};
use crate::FactoryConfig;
use crate::render::{RenderPlanError, read_regular};
use std::path::Path;

pub(super) fn settings(config: &FactoryConfig) -> Option<AgentSettings<'_>> {
    config
        .modules
        .build_cloud
        .active()
        .map(|build| AgentSettings {
            extra_secrets: vec![("assignment", &build.assignment_token_secret)],
            extra_models: vec![AgentModel {
                role: "builder",
                configured: &build.builder_model,
                runtime_selection: builder_selection,
            }],
            ..AgentSettings::from_engine(&build.engine)
        })
}

fn builder_selection(lock: &str) -> Option<String> {
    let encoded = environment_selection(lock, "safe_outputs", "GH_AW_SAFE_OUTPUTS_HANDLER_CONFIG")?;
    let decoded: String = serde_json::from_str(encoded).ok()?;
    let handler: serde_json::Value = serde_json::from_str(&decoded).ok()?;
    handler["assign_to_agent"]["model"]
        .as_str()
        .map(str::to_owned)
}

pub(super) fn render(
    config: &FactoryConfig,
    root: &Path,
    template: &[u8],
) -> Result<Vec<u8>, RenderPlanError> {
    let build = config
        .modules
        .build_cloud
        .active()
        .expect("selected build_cloud");
    let mut source = source(template)?;
    let authored = read_regular(&root.join("commit-types.json"))
        .map_err(|error| RenderPlanError(error.to_string()))?
        .ok_or_else(|| RenderPlanError("missing commit-types.json".into()))?;
    let example_type = validate_commit_types(&authored)?;
    let builder = build.builder_model.as_str();
    if builder != "gpt-6.1-sol" {
        replace(
            &mut source,
            "    model: gpt-6.1-sol\n",
            &format!("    model: {}\n", json(builder)?),
        )?;
    }
    replace(
        &mut source,
        "    github-token: ${{ secrets.GH_PAT }}\n",
        &format!(
            "    github-token: ${{{{ secrets.{} }}}}\n",
            build.assignment_token_secret
        ),
    )?;
    replace(
        &mut source,
        "\"feat: add module manifests\"",
        &format!("\"{example_type}: add module manifests\""),
    )?;
    render_engine(source, &build.engine)
}

fn validate_commit_types(input: &[u8]) -> Result<String, RenderPlanError> {
    let invalid = || {
        RenderPlanError(
            "author valid commit-types.json: a nonempty types object with safe lowercase type names, nonempty description strings and string-or-null changelog_group fields".into(),
        )
    };
    let value: serde_json::Value = serde_json::from_slice(input).map_err(|_| invalid())?;
    let types = value
        .get("types")
        .and_then(serde_json::Value::as_object)
        .filter(|types| !types.is_empty())
        .ok_or_else(invalid)?;
    for (name, definition) in types {
        if name.len() > 32
            || !name.starts_with(|character: char| character.is_ascii_lowercase())
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            || definition
                .get("description")
                .and_then(serde_json::Value::as_str)
                .is_none_or(|description| description.trim().is_empty())
            || !matches!(
                definition.get("changelog_group"),
                Some(serde_json::Value::Null)
            ) && definition
                .get("changelog_group")
                .and_then(serde_json::Value::as_str)
                .is_none_or(|group| group.trim().is_empty())
        {
            return Err(invalid());
        }
    }
    if types.contains_key("feat") {
        return Ok("feat".to_owned());
    }
    types.keys().next().cloned().ok_or_else(invalid)
}
