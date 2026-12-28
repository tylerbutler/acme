use super::AgentSettings;
use super::workflow::{json, render_engine, replace, source};
use crate::FactoryConfig;
use crate::manifest::ModuleMap;
use crate::render::RenderPlanError;
use std::fmt::Write;
use std::path::Path;

pub(super) fn settings(config: &FactoryConfig) -> Option<AgentSettings<'_>> {
    config.modules.intake.active().map(|intake| AgentSettings {
        engine: &intake.engine,
        extra_secrets: Vec::new(),
        extra_models: Vec::new(),
    })
}

pub(super) fn configure_map(config: &FactoryConfig, map: &mut ModuleMap) {
    let intake = config.modules.intake.active().expect("selected intake");
    let roles = intake.roles.join(", ");
    if intake.roles.len() == 1 {
        let _ = write!(map.input, " by {roles}");
    }
    let _ = write!(map.trigger, ": {roles}");
}

pub(super) fn render(
    config: &FactoryConfig,
    _: &Path,
    template: &[u8],
) -> Result<Vec<u8>, RenderPlanError> {
    let intake = config.modules.intake.active().expect("selected intake");
    let mut source = source(template)?;
    if intake.roles != ["admin"] {
        replace(
            &mut source,
            "  roles: [admin]\n",
            &format!("  roles: {}\n", json(&intake.roles)?),
        )?;
    }
    render_engine(source, &intake.engine)
}
