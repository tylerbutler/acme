use super::AgentSettings;
use super::workflow::{replace, source};
use crate::FactoryConfig;
use crate::manifest::ModuleMap;
use crate::render::RenderPlanError;
use std::path::Path;

pub(super) const SETTINGS: &str = ".github/acme/issue_management/settings.json";
// The bundled source and the Python runtime use the same fixed model.
const MODEL: &str = "gpt-6-luna";

pub(super) fn settings(config: &FactoryConfig) -> Option<AgentSettings<'_>> {
    config
        .modules
        .issue_management
        .active()
        .map(|module| AgentSettings {
            controller_model: Some(MODEL),
            detection_model: Some(MODEL),
            inference_secret: module.inference_token_secret(),
            extra_secrets: Vec::new(),
            extra_models: Vec::new(),
        })
}

pub(super) fn configure_map(config: &FactoryConfig, map: &mut ModuleMap) {
    if config
        .modules
        .issue_management
        .active()
        .is_some_and(|module| module.schedule.is_some())
    {
        map.trigger.push_str(" or weekly schedule");
    }
}

pub(super) fn render(
    config: &FactoryConfig,
    _: &Path,
    template: &[u8],
) -> Result<Vec<u8>, RenderPlanError> {
    let module = config
        .modules
        .issue_management
        .active()
        .expect("selected issue management");
    let mut source = source(template)?;
    replace(
        &mut source,
        "'example/repository'",
        &format!("'{}'", config.repository),
    )?;
    replace(
        &mut source,
        "secrets.ACME_ISSUE_COPILOT_TOKEN ",
        &format!("secrets.{} ", module.inference_token_secret()),
    )?;
    if let Some(schedule) = &module.schedule {
        const ROLES: &str = "  roles: [admin, maintainer]\n";
        replace(
            &mut source,
            ROLES,
            &format!(
                "  schedule:\n    - cron: '{} {} * * {}'\n{ROLES}",
                schedule.minute, schedule.hour, schedule.day
            ),
        )?;
    }
    Ok(source.into_bytes())
}

pub(super) fn render_helper(config: &FactoryConfig, path: &str, contents: &[u8]) -> Vec<u8> {
    if path != SETTINGS {
        return contents.to_vec();
    }
    let module = config
        .modules
        .issue_management
        .active()
        .expect("selected issue management");
    let mut settings = serde_json::json!({
        "repository": config.repository,
        "report_issue": module.report_issue,
        "schedule": module.schedule,
        "instructions": ["AGENTS.md"],
    })
    .to_string();
    settings.push('\n');
    settings.into_bytes()
}
