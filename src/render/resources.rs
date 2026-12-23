use super::{PlannedOutput, RenderPlanError, TemplateInputs};
use crate::{FactoryConfig, ModuleManifest};
use std::collections::{BTreeMap, BTreeSet};

pub const OWNER: &str = "factory";
pub const LABELS: &str = ".github/labels.yml";
pub const CHOOSER: &str = ".github/ISSUE_TEMPLATE/config.yml";
pub const PATHS: [&str; 2] = [LABELS, CHOOSER];

pub(super) fn instantiate_labels(
    config: &FactoryConfig,
    manifest: &mut ModuleManifest,
) -> Result<(), RenderPlanError> {
    if manifest.name != "github-release-execution" {
        return Ok(());
    }
    if config.modules.release.implementation
        != Some(crate::config::ReleaseImplementation::CargoDist)
    {
        manifest.labels.clear();
        return Ok(());
    }
    let label = manifest
        .labels
        .iter_mut()
        .find(|label| label.name == "release")
        .ok_or_else(|| RenderPlanError("release module is missing its label declaration".into()))?;
    let name = config
        .modules
        .release
        .release_label
        .as_ref()
        .ok_or_else(|| RenderPlanError("cargo-dist requires release_label".into()))?;
    name.as_str().clone_into(&mut label.name);
    Ok(())
}

pub(super) fn outputs(
    config: &FactoryConfig,
    modules: &[ModuleManifest],
    stages: &[ModuleManifest],
    tool_versions: &BTreeMap<String, semver::Version>,
) -> Result<Vec<PlannedOutput>, RenderPlanError> {
    let labels = crate::labels::compose(modules.iter().chain(stages)).map_err(RenderPlanError)?;
    let mut outputs = Vec::new();
    if !labels.is_empty() {
        outputs.push(PlannedOutput {
            tool_versions: tool_versions.clone(),
            module: OWNER.into(),
            path: LABELS,
            template: b"",
            inputs: TemplateInputs::Labels { labels },
        });
    }
    if let Some(policy) = config
        .github
        .as_ref()
        .and_then(|github| github.issue_forms.as_ref())
    {
        outputs.push(PlannedOutput {
            tool_versions: tool_versions.clone(),
            module: OWNER.into(),
            path: CHOOSER,
            template: b"",
            inputs: TemplateInputs::IssueFormPolicy {
                blank_issues_enabled: policy.blank_issues_enabled,
            },
        });
    }
    Ok(outputs)
}

pub(super) fn validate_forms(outputs: &[PlannedOutput]) -> Result<(), RenderPlanError> {
    #[derive(serde::Deserialize)]
    struct Form {
        labels: Vec<String>,
    }
    let labels: BTreeSet<_> = outputs
        .iter()
        .find_map(|output| {
            if let TemplateInputs::Labels { labels } = &output.inputs {
                Some(labels.iter().map(|label| label.name.as_str()).collect())
            } else {
                None
            }
        })
        .unwrap_or_default();
    for output in outputs.iter().filter(|output| {
        output.path.starts_with(".github/ISSUE_TEMPLATE/") && output.path != CHOOSER
    }) {
        let form: Form = serde_yaml_ng::from_slice(output.template)
            .map_err(|error| RenderPlanError(format!("invalid form {}: {error}", output.path)))?;
        for label in form.labels {
            if !labels.contains(label.as_str()) {
                return Err(RenderPlanError(format!(
                    "form {} references undeclared label {label:?}",
                    output.path
                )));
            }
        }
    }
    Ok(())
}
