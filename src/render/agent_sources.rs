use super::{RenderPlanError, build_render_plan_with_agents, dependency_order};
use crate::agent_catalog::{
    AgentModule, AgentModuleDefinition, AgentOwnedPath, AgentPathKind, agent_modules,
};
use crate::presets;
use crate::{FactoryConfig, ModuleManifest};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const COMPILER_VERSION: &str = "v1.4.8";

/// Source bytes and future ownership only, not a compiled-input or checkout plan.
#[derive(Debug, Eq, PartialEq)]
pub struct AgentSourcePlan {
    pub acme_version: &'static str,
    pub gh_aw_version: String,
    pub actionlint_minimum: semver::Version,
    /// Includes M2 capability providers and human stages in dependency order.
    pub modules: Vec<ModuleManifest>,
    pub outputs: Vec<AgentSourceOutput>,
    pub failure_inventory: Vec<super::agent_failure::WatchedWorkflow>,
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
    build_agent_source_plan_with_modules(config, repository.as_ref(), agent_modules())
}

pub fn build_agent_source_plan_with_modules(
    config: &FactoryConfig,
    repository: &Path,
    agents: &[AgentModuleDefinition],
) -> Result<AgentSourcePlan, RenderPlanError> {
    let m2 = build_render_plan_with_agents(config, crate::builtin_modules(), agents)?;
    let failure_inventory = super::agent_failure::inventory(config, agents)?;
    validate_agent_config(config)?;
    preflight_agent_ci(config, repository)?;
    let mut manifests: BTreeMap<_, _> = m2
        .modules
        .into_iter()
        .chain(m2.external_stages)
        .map(|manifest| (manifest.name.clone(), manifest))
        .collect();
    let (gh_aw_version, actionlint_minimum) =
        compiler_versions(config, manifests.values(), agents)?;
    let mut plan = AgentSourcePlan {
        acme_version: m2.acme_version,
        gh_aw_version,
        actionlint_minimum,
        modules: Vec::new(),
        outputs: Vec::new(),
        failure_inventory: failure_inventory.clone(),
        ownership: Vec::new(),
        runtime_tools: Vec::new(),
    };
    let mut prerequisites = BTreeSet::new();
    let mut runtime_tools = BTreeSet::new();
    for module in agents {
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
    for prerequisite in prerequisites {
        read_authored(repository, prerequisite)?;
    }
    for name in order {
        let manifest = manifests
            .remove(&name)
            .ok_or_else(|| error(format!("missing planned module {name}")))?;
        if let Some(module) = agents.iter().find(|module| module.module.name() == name) {
            for asset in module.assets {
                let workflow = module.ownership.iter().any(|entry| {
                    entry.path == asset.output_path && entry.kind == AgentPathKind::WorkflowSource
                });
                let mut contents = if workflow {
                    (module.render_workflow)(config, repository, asset.contents)?
                } else {
                    (module.render_helper)(config, asset.output_path, asset.contents)
                };
                if let Some(entry) = failure_inventory
                    .iter()
                    .find(|entry| entry.source_path == asset.output_path)
                {
                    contents = super::agent_failure::source(&contents, entry)?;
                }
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

fn compiler_versions<'a>(
    config: &FactoryConfig,
    manifests: impl IntoIterator<Item = &'a ModuleManifest>,
    agents: &[AgentModuleDefinition],
) -> Result<(String, semver::Version), RenderPlanError> {
    let mut pins =
        crate::manifest::resolve_dependencies(config, manifests).map_err(RenderPlanError)?;
    if !pins.contains_key("gh-aw") || !pins.contains_key("actionlint") {
        let bundled = agents
            .iter()
            .map(|module| module.manifest().map_err(|e| error(e.to_string())))
            .collect::<Result<Vec<_>, _>>()?;
        let bundled =
            crate::manifest::resolve_dependencies(config, &bundled).map_err(RenderPlanError)?;
        for tool in ["gh-aw", "actionlint"] {
            if let Some(version) = bundled.get(tool) {
                pins.entry(tool.to_owned())
                    .or_insert_with(|| version.clone());
            }
        }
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
    let actionlint_minimum = pins
        .get("actionlint")
        .cloned()
        .ok_or_else(|| error("missing actionlint dependency"))?;
    Ok((tag, actionlint_minimum))
}

fn preflight_agent_ci(config: &FactoryConfig, repository: &Path) -> Result<(), RenderPlanError> {
    presets::preflight_ci_with_settings(config, repository, &BTreeMap::new())
        .map_err(|source| RenderPlanError(source.to_string()))?;
    Ok(())
}

fn validate_agent_config(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    config.validate_agent_settings().map_err(RenderPlanError)
}

fn read_authored(root: &Path, relative: &str) -> Result<String, RenderPlanError> {
    let path = root.join(relative);
    let guidance = || {
        format!(
            "author {relative} as a nonempty UTF-8 regular file before planning agent sources; acme never generates or overwrites it"
        )
    };
    let bytes = super::read_regular(&path)
        .map_err(|source| error(format!("{}: {source}", guidance())))?
        .ok_or_else(|| error(guidance()))?;
    let contents =
        String::from_utf8(bytes).map_err(|source| error(format!("{}: {source}", guidance())))?;
    if contents.trim().is_empty() {
        return Err(error(guidance()));
    }
    Ok(contents)
}

fn error(message: impl Into<String>) -> RenderPlanError {
    RenderPlanError(message.into())
}
