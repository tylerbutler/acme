use super::AgentSettings;
use super::workflow::{render_engine, replace, source};
use crate::FactoryConfig;
use crate::config::ReviewTrigger;
use crate::manifest::ModuleMap;
use crate::render::RenderPlanError;
use std::fmt::Write as _;
use std::path::Path;

pub(super) fn settings(config: &FactoryConfig) -> Option<AgentSettings<'_>> {
    config.modules.review.active().map(|review| AgentSettings {
        engine: &review.engine,
        extra_secrets: Vec::new(),
        extra_models: Vec::new(),
    })
}

pub(super) fn configure_map(config: &FactoryConfig, map: &mut ModuleMap) {
    let review = config.modules.review.active().expect("selected review");
    let triggers = review
        .triggers
        .iter()
        .map(|trigger| match trigger {
            ReviewTrigger::PrOpened => "PR opened or marked ready",
            ReviewTrigger::OnDemand => "authorized /acme-review comment",
        })
        .collect::<Vec<_>>()
        .join(", ");
    let _ = write!(map.trigger, ": {triggers}");
}

pub(super) fn render(
    config: &FactoryConfig,
    _: &Path,
    template: &[u8],
) -> Result<Vec<u8>, RenderPlanError> {
    let review = config.modules.review.active().expect("selected review");
    let mut source = source(template)?;
    let events = review
        .triggers
        .iter()
        .map(|trigger| match trigger {
            ReviewTrigger::PrOpened => {
                "  pull_request_target:\n    types: [opened, ready_for_review]\n"
            }
            ReviewTrigger::OnDemand => "  issue_comment:\n    types: [created]\n",
        })
        .collect::<String>();
    replace(&mut source, "@@ACME_REVIEW_TRIGGER_EVENTS@@\n", &events)?;
    replace(
        &mut source,
        "@@ACME_REVIEW_MAX_FINDINGS@@",
        &review.max_findings.to_string(),
    )?;
    replace(
        &mut source,
        "@@ACME_REVIEW_TIMEOUT_MINUTES@@",
        &review.timeout_minutes.to_string(),
    )?;
    replace(
        &mut source,
        "@@ACME_REVIEW_PROMPT_MAX_FINDINGS@@",
        &review.max_findings.to_string(),
    )?;
    replace(
        &mut source,
        "@@ACME_REVIEW_JOB_TIMEOUT@@",
        &review.timeout_minutes.to_string(),
    )?;
    render_engine(source, &review.engine)
}
