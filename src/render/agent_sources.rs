use super::{RenderPlanError, build_render_plan, dependency_order};
use crate::agent_catalog::{AgentModule, AgentOwnedPath, AgentPathKind, agent_modules};
use crate::presets::{self, Preset};
use crate::{FactoryConfig, ModuleManifest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const COMPILER_VERSION: &str = "v1.4.8";
// gh-aw v1.4.8 threat_detection_helpers.go and copilot_engine_execution.go.
// Keep detection independent from the controller model.
const DETECTION_SELECTION: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'detection' }}";
// Preserve the pre-upgrade fallback when no detection model is set.
const DETECTION_FALLBACK_ENV: &str = "    engine:\n      id: copilot\n      env:\n        GH_AW_MODEL_FALLBACK: ${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}\n";

/// Source bytes and future ownership only, not a compiled-input or checkout plan.
#[derive(Debug, Eq, PartialEq)]
pub struct AgentSourcePlan {
    pub acme_version: &'static str,
    pub gh_aw_version: String,
    /// Includes M2 capability providers and human stages in dependency order.
    pub modules: Vec<ModuleManifest>,
    pub outputs: Vec<AgentSourceOutput>,
    /// Compiler outputs have ownership metadata, but never fabricated bytes.
    pub ownership: Vec<AgentOwnedPath>,
    /// Required on the workflow runner, not probed or executed during planning.
    pub runtime_tools: Vec<&'static str>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct AgentSourceOutput {
    pub module: AgentModule,
    pub path: &'static str,
    pub contents: Vec<u8>,
}

/// Plans bundled sources after read-only validation of authored prerequisites.
///
/// This API does not compile, publish, activate or synchronize agent workflows.
pub fn build_agent_source_plan(
    config: &FactoryConfig,
    repository: impl AsRef<Path>,
) -> Result<AgentSourcePlan, RenderPlanError> {
    let m2 = build_render_plan(config)?;
    validate_agent_config(config)?;
    preflight_agent_ci(config, repository.as_ref())?;
    let mut manifests: BTreeMap<_, _> = m2
        .modules
        .into_iter()
        .chain(m2.external_stages)
        .map(|manifest| (manifest.name.clone(), manifest))
        .collect();
    let mut plan = AgentSourcePlan {
        acme_version: m2.acme_version,
        gh_aw_version: compiler_version(config, manifests.values())?,
        modules: Vec::new(),
        outputs: Vec::new(),
        ownership: Vec::new(),
        runtime_tools: Vec::new(),
    };
    let mut prerequisites = BTreeSet::new();
    let mut runtime_tools = BTreeSet::new();
    for module in agent_modules() {
        let Some(manifest) = manifests.get_mut(module.module.name()) else {
            continue;
        };
        let declared = module
            .manifest()
            .map_err(|error| RenderPlanError(error.to_string()))?;
        if manifest.gate != declared.gate {
            return Err(error(format!(
                "unsupported {} gate: require {}",
                manifest.name, declared.gate
            )));
        }
        prerequisites.extend(module.authored_prerequisites.iter().copied());
        runtime_tools.extend(module.runtime_tools.iter().copied());
        plan.ownership.extend_from_slice(module.ownership);
    }

    let nodes = manifests
        .iter()
        .map(|(name, manifest)| (name.clone(), manifest))
        .collect();
    let order = dependency_order(&nodes)?;
    let mut example_type = "feat".to_owned();
    for prerequisite in prerequisites {
        let authored = read_authored(repository.as_ref(), prerequisite)?;
        if prerequisite == "commit-types.json" {
            example_type = validate_commit_types(&authored)?;
        }
    }
    for name in order {
        let manifest = manifests
            .remove(&name)
            .ok_or_else(|| error(format!("missing planned module {name}")))?;
        if let Some(module) = agent_modules()
            .iter()
            .find(|module| module.module.name() == name)
        {
            for asset in module.assets {
                let workflow = module.ownership.iter().any(|entry| {
                    entry.path == asset.output_path && entry.kind == AgentPathKind::WorkflowSource
                });
                let contents = if workflow {
                    render_workflow(config, module.module, asset.contents, &example_type)?
                } else {
                    asset.contents.to_vec()
                };
                plan.outputs.push(AgentSourceOutput {
                    module: module.module,
                    path: asset.output_path,
                    contents,
                });
            }
        }
        plan.modules.push(manifest);
    }
    plan.outputs.sort_by_key(|output| output.path);
    plan.ownership.sort_by_key(|entry| entry.path);
    plan.runtime_tools = runtime_tools.into_iter().collect();
    Ok(plan)
}

fn compiler_version<'a>(
    config: &FactoryConfig,
    manifests: impl IntoIterator<Item = &'a ModuleManifest>,
) -> Result<String, RenderPlanError> {
    let mut pins =
        crate::manifest::resolve_dependencies(config, manifests).map_err(RenderPlanError)?;
    if !pins.contains_key("gh-aw") {
        let bundled = agent_modules()
            .iter()
            .map(|module| module.manifest().map_err(|e| error(e.to_string())))
            .collect::<Result<Vec<_>, _>>()?;
        pins = crate::manifest::resolve_dependencies(config, &bundled).map_err(RenderPlanError)?;
    }
    let tag = format!(
        "v{}",
        pins.get("gh-aw")
            .ok_or_else(|| error("missing gh-aw compiler dependency"))?
    );
    if tag != COMPILER_VERSION {
        return Err(error(format!(
            "unqualified gh-aw compiler {tag}; use the bundled reviewed {COMPILER_VERSION} requirement"
        )));
    }
    Ok(tag)
}

fn preflight_agent_ci(config: &FactoryConfig, repository: &Path) -> Result<(), RenderPlanError> {
    if !config.modules.ci.enabled() {
        return Ok(());
    }
    match presets::select(config)? {
        Preset::RustLibrary => {
            presets::preflight_library(repository)
                .map_err(|source| RenderPlanError(source.to_string()))?;
        }
        Preset::GleamLibrary => {
            if config.modules.ci.management() == crate::config::CiManagement::Generated {
                presets::preflight_gleam_generated(
                    repository,
                    config.modules.ci.effective_implementation(),
                )
                .map_err(|source| RenderPlanError(source.to_string()))?;
            } else {
                presets::preflight_gleam(repository)
                    .map_err(|source| RenderPlanError(source.to_string()))?;
            }
        }
        Preset::Mixed => {
            presets::preflight_mixed(
                repository,
                &config.languages,
                config.modules.ci.management(),
            )
            .map_err(|source| RenderPlanError(source.to_string()))?;
            if config.modules.ci.management() == crate::config::CiManagement::Generated {
                presets::preflight_gleam_generated(
                    repository,
                    config.modules.ci.effective_implementation(),
                )
                .map_err(|source| RenderPlanError(source.to_string()))?;
            }
        }
        Preset::RustCli
            if config.modules.ci.management() == crate::config::CiManagement::Existing =>
        {
            presets::preflight_existing_cli(repository)
                .map_err(|source| RenderPlanError(source.to_string()))?;
        }
        Preset::RustCli => {}
    }
    Ok(())
}

fn validate_agent_config(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    config.validate_agent_settings().map_err(RenderPlanError)?;
    if !config.modules.intake.enabled() && !config.modules.build_cloud.enabled() {
        return Ok(());
    }
    if config.autonomy != "L3" || config.modules.review.enabled() {
        return Err(error(
            "agent sources require L3 autonomy and disabled review",
        ));
    }
    Ok(())
}

fn read_authored(root: &Path, relative: &str) -> Result<String, RenderPlanError> {
    let path = root.join(relative);
    let guidance = || {
        format!(
            "author {relative} as a nonempty UTF-8 regular file before planning agent sources; acme never generates or overwrites it"
        )
    };
    let metadata =
        fs::symlink_metadata(&path).map_err(|source| error(format!("{}: {source}", guidance())))?;
    if !metadata.file_type().is_file() {
        return Err(error(guidance()));
    }
    let contents =
        fs::read_to_string(path).map_err(|source| error(format!("{}: {source}", guidance())))?;
    if contents.trim().is_empty() {
        return Err(error(guidance()));
    }
    Ok(contents)
}

fn validate_commit_types(input: &str) -> Result<String, RenderPlanError> {
    let invalid = || {
        error(
            "author valid commit-types.json: a nonempty types object with safe lowercase type names, nonempty description strings and string-or-null changelog_group fields",
        )
    };
    let value: serde_json::Value = serde_json::from_str(input).map_err(|_| invalid())?;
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

fn render_workflow(
    config: &FactoryConfig,
    module: AgentModule,
    template: &[u8],
    example_type: &str,
) -> Result<Vec<u8>, RenderPlanError> {
    let mut source = std::str::from_utf8(template)
        .map_err(|source| error(format!("bundled agent source is not UTF-8: {source}")))?
        .to_owned();
    let (controller, detection, token, staged, enabled) = match module {
        AgentModule::Intake => {
            let intake = config.modules.intake.as_ref().unwrap();
            if intake.roles != ["admin"] {
                replace(
                    &mut source,
                    "  roles: [admin]\n",
                    &format!("  roles: {}\n", json(&intake.roles)?),
                )?;
            }
            (
                &intake.engine.controller_model,
                &intake.engine.detection_model,
                &intake.engine.inference_token_secret,
                intake.staged,
                intake.workflow_enabled,
            )
        }
        AgentModule::BuildCloud => {
            render_build_inputs(config, &mut source, example_type)?;
            let build = config.modules.build_cloud.as_ref().unwrap();
            (
                &build.engine.controller_model,
                &build.engine.detection_model,
                &build.engine.inference_token_secret,
                build.staged,
                build.workflow_enabled && build.assignment_enabled,
            )
        }
    };
    replace(
        &mut source,
        "    COPILOT_GITHUB_TOKEN: ${{ secrets.GH_PAT }}\n",
        &format!("    COPILOT_GITHUB_TOKEN: ${{{{ secrets.{token} }}}}\n"),
    )?;
    replace(
        &mut source,
        "max-ai-credits: 5000\n",
        &format!(
            "max-ai-credits: {}\n",
            config.budget.as_ref().unwrap().max_ai_credits_per_run
        ),
    )?;
    replace(
        &mut source,
        "  staged: false\n",
        &format!("  staged: {staged}\n"),
    )?;
    if !enabled {
        match module {
            AgentModule::Intake => replace(
                &mut source,
                "if: vars.ACME_AGENT_WORKFLOWS_ENABLED",
                "if: false && vars.ACME_AGENT_WORKFLOWS_ENABLED",
            )?,
            AgentModule::BuildCloud => {
                replace(&mut source, "if: >-\n", "if: >-\n  false &&\n")?;
            }
        }
    }
    if let Some(model) = controller {
        replace(
            &mut source,
            "engine:\n  id: copilot\n",
            &format!(
                "engine:\n  id: copilot\n  model: {}\n",
                json(model.as_str())?
            ),
        )?;
    }
    let detection_selection = match detection {
        Some(model) => Some(json(model.as_str())?),
        None if controller.is_some() => Some(DETECTION_SELECTION.to_owned()),
        None => None,
    };
    if let Some(model) = detection_selection {
        replace(
            &mut source,
            "  threat-detection:\n",
            &format!("  threat-detection:\n    model: {model}\n"),
        )?;
    }
    if detection.is_some() {
        replace(&mut source, DETECTION_FALLBACK_ENV, "")?;
    }
    Ok(source.into_bytes())
}

fn render_build_inputs(
    config: &FactoryConfig,
    source: &mut String,
    example_type: &str,
) -> Result<(), RenderPlanError> {
    let builder = config
        .modules
        .build_cloud
        .as_ref()
        .unwrap()
        .engine
        .builder_model
        .as_str();
    if builder != "gpt-6.1-sol" {
        replace(
            source,
            "    model: gpt-6.1-sol\n",
            &format!("    model: {}\n", json(builder)?),
        )?;
    }
    replace(
        source,
        "    github-token: ${{ secrets.GH_PAT }}\n",
        &format!(
            "    github-token: ${{{{ secrets.{} }}}}\n",
            config
                .modules
                .build_cloud
                .as_ref()
                .unwrap()
                .assignment_token_secret
        ),
    )?;
    replace(
        source,
        "under 59 minutes",
        &format!(
            "under {} minutes",
            config.modules.build_cloud.as_ref().unwrap().target_minutes
        ),
    )?;
    replace(
        source,
        "\"feat: add module manifests\"",
        &format!("\"{example_type}: add module manifests\""),
    )
}

fn json(value: &(impl serde::Serialize + ?Sized)) -> Result<String, RenderPlanError> {
    serde_json::to_string(value)
        .map_err(|source| error(format!("cannot serialize agent source value: {source}")))
}

fn replace(source: &mut String, from: &str, to: &str) -> Result<(), RenderPlanError> {
    if source.matches(from).count() != 1 {
        return Err(error(format!("bundled agent source requires one {from:?}")));
    }
    *source = source.replacen(from, to, 1);
    Ok(())
}

fn error(message: impl Into<String>) -> RenderPlanError {
    RenderPlanError(message.into())
}
