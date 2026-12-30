//! Agent source assets and exact full-render ownership.

use crate::config::{EngineConfig, ModelId};
use crate::manifest::ModuleMap;
use crate::render::RenderPlanError;
use crate::{FactoryConfig, ManifestError, ModuleAsset, ModuleManifest};
use std::collections::BTreeSet;
use std::path::Path;

mod build_cloud;
mod intake;
mod review;
pub(crate) mod workflow;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentModule(&'static str);

impl AgentModule {
    #[allow(non_upper_case_globals)]
    pub const Intake: Self = Self("intake");
    #[allow(non_upper_case_globals)]
    pub const BuildCloud: Self = Self("build_cloud");
    #[allow(non_upper_case_globals)]
    pub const Review: Self = Self("review");

    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentPathKind {
    WorkflowSource,
    CompilerOutput,
    RuntimeHelper,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentOwnedPath {
    pub module: AgentModule,
    pub path: &'static str,
    pub kind: AgentPathKind,
}

#[derive(Clone, Copy, Debug)]
pub struct AgentModuleDefinition {
    pub module: AgentModule,
    pub manifest_toml: &'static str,
    pub assets: &'static [ModuleAsset],
    pub ownership: &'static [AgentOwnedPath],
    /// Former output paths permit cleanup of matching ownership entries only.
    pub retired_paths: &'static [&'static str],
    pub authored_prerequisites: &'static [&'static str],
    pub runtime_tools: &'static [&'static str],
    pub workflow_name: &'static str,
    pub map: AgentMap,
    pub settings: fn(&FactoryConfig) -> Option<AgentSettings<'_>>,
    pub render_workflow: WorkflowRenderer,
}

pub type WorkflowRenderer = fn(&FactoryConfig, &Path, &[u8]) -> Result<Vec<u8>, RenderPlanError>;

#[derive(Clone, Copy, Debug)]
pub struct AgentMap {
    pub group: &'static str,
    pub label: &'static str,
    pub order: usize,
    pub configure: fn(&FactoryConfig, &mut ModuleMap),
}

pub struct AgentSettings<'a> {
    pub engine: &'a EngineConfig,
    pub extra_secrets: Vec<(&'static str, &'a str)>,
    pub extra_models: Vec<AgentModel<'a>>,
}

pub struct AgentModel<'a> {
    pub role: &'static str,
    pub configured: &'a ModelId,
    pub runtime_selection: fn(&str) -> Option<String>,
}

impl AgentModuleDefinition {
    pub fn manifest(&self) -> Result<ModuleManifest, ManifestError> {
        ModuleManifest::from_toml(self.manifest_toml)
    }

    #[must_use]
    pub fn enabled(&self, config: &FactoryConfig) -> bool {
        (self.settings)(config).is_some()
    }
}

const MODULES: [AgentModuleDefinition; 3] = [
    AgentModuleDefinition {
        module: AgentModule::Intake,
        retired_paths: &[],
        manifest_toml: include_str!("../modules/intake/module.toml"),
        assets: &[ModuleAsset {
            output_path: ".github/workflows/intake.md",
            contents: include_bytes!("../modules/intake/assets/intake.md"),
        }],
        ownership: &[
            AgentOwnedPath {
                module: AgentModule::Intake,
                path: ".github/workflows/intake.md",
                kind: AgentPathKind::WorkflowSource,
            },
            AgentOwnedPath {
                module: AgentModule::Intake,
                path: ".github/workflows/intake.lock.yml",
                kind: AgentPathKind::CompilerOutput,
            },
        ],
        authored_prerequisites: &["AGENTS.md"],
        runtime_tools: &[],
        workflow_name: "intake",
        map: AgentMap {
            group: "Issues",
            label: "Intake",
            order: 20,
            configure: intake::configure_map,
        },
        settings: intake::settings,
        render_workflow: intake::render,
    },
    AgentModuleDefinition {
        module: AgentModule::BuildCloud,
        retired_paths: &[],
        manifest_toml: include_str!("../modules/build-cloud/module.toml"),
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/build-cloud.md",
                contents: include_bytes!("../modules/build-cloud/assets/build-cloud.md"),
            },
            ModuleAsset {
                output_path: "scripts/check-build-approval.py",
                contents: include_bytes!("../modules/build-cloud/assets/check-build-approval.py"),
            },
        ],
        ownership: &[
            AgentOwnedPath {
                module: AgentModule::BuildCloud,
                path: ".github/workflows/build-cloud.md",
                kind: AgentPathKind::WorkflowSource,
            },
            AgentOwnedPath {
                module: AgentModule::BuildCloud,
                path: ".github/workflows/build-cloud.lock.yml",
                kind: AgentPathKind::CompilerOutput,
            },
            AgentOwnedPath {
                module: AgentModule::BuildCloud,
                path: "scripts/check-build-approval.py",
                kind: AgentPathKind::RuntimeHelper,
            },
        ],
        authored_prerequisites: &["AGENTS.md", "commit-types.json"],
        runtime_tools: &["python3", "gh"],
        workflow_name: "build-cloud",
        map: AgentMap {
            group: "Issues",
            label: "Build-cloud",
            order: 40,
            configure: |_, _| {},
        },
        settings: build_cloud::settings,
        render_workflow: build_cloud::render,
    },
    AgentModuleDefinition {
        module: AgentModule::Review,
        retired_paths: &[],
        manifest_toml: include_str!("../modules/review/module.toml"),
        assets: &[ModuleAsset {
            output_path: ".github/workflows/acme-review.md",
            contents: include_bytes!("../modules/review/assets/review.md"),
        }],
        ownership: &[
            AgentOwnedPath {
                module: AgentModule::Review,
                path: ".github/workflows/acme-review.md",
                kind: AgentPathKind::WorkflowSource,
            },
            AgentOwnedPath {
                module: AgentModule::Review,
                path: ".github/workflows/acme-review.lock.yml",
                kind: AgentPathKind::CompilerOutput,
            },
        ],
        authored_prerequisites: &["AGENTS.md"],
        runtime_tools: &[],
        workflow_name: "acme-review",
        map: AgentMap {
            group: "Pull requests",
            label: "Review",
            order: 10,
            configure: review::configure_map,
        },
        settings: review::settings,
        render_workflow: review::render,
    },
];

#[must_use]
pub const fn agent_modules() -> &'static [AgentModuleDefinition] {
    &MODULES
}

pub(crate) fn enabled(config: &FactoryConfig) -> bool {
    agent_modules().iter().any(|module| module.enabled(config))
}

pub(crate) fn validate(
    modules: &[AgentModuleDefinition],
    native: &[crate::BuiltinModule],
) -> Result<(), RenderPlanError> {
    let error = |message| RenderPlanError(message);
    let mut names = BTreeSet::from(["merge".to_owned()]);
    let mut paths = vec![
        crate::render::resources::LABELS,
        crate::render::resources::CHOOSER,
        "factory/managed-files.json",
        "compiled-workflows.json",
        ".github/aw/actions-lock.json",
    ];
    for module in native {
        let manifest = module.manifest().map_err(|e| error(e.to_string()))?;
        if !names.insert(manifest.name.clone()) {
            return Err(error(format!("duplicate catalog module {}", manifest.name)));
        }
        paths.extend(module.assets.iter().map(|asset| asset.output_path));
        paths.extend_from_slice(module.retired_paths);
    }
    for module in modules {
        let manifest = module.manifest().map_err(|e| error(e.to_string()))?;
        if !names.insert(manifest.name.clone()) {
            return Err(error(format!("duplicate catalog module {}", manifest.name)));
        }
        if manifest.name != module.module.name() {
            return Err(error(format!(
                "agent module name mismatch: {}",
                manifest.name
            )));
        }
        if !manifest.dependencies.contains_key("gh-aw") {
            return Err(error(format!(
                "module {} requires a gh-aw dependency in =X.Y.Z syntax",
                manifest.name
            )));
        }
        for entry in module.ownership {
            if entry.module != module.module {
                return Err(error(format!("incorrect agent owner for {}", entry.path)));
            }
            paths.push(entry.path);
        }
        let mut assets = BTreeSet::new();
        for asset in module.assets {
            if !assets.insert(asset.output_path)
                || !module.ownership.iter().any(|entry| {
                    entry.path == asset.output_path && entry.kind != AgentPathKind::CompilerOutput
                })
            {
                return Err(error(format!("invalid agent asset {}", asset.output_path)));
            }
        }
        for entry in module.ownership {
            if entry.kind != AgentPathKind::CompilerOutput && !assets.contains(entry.path) {
                return Err(error(format!("missing agent asset {}", entry.path)));
            }
        }
        paths.extend_from_slice(module.retired_paths);
    }
    let prerequisites: BTreeSet<_> = modules
        .iter()
        .flat_map(|module| module.authored_prerequisites.iter().copied())
        .collect();
    paths.extend(prerequisites);
    crate::render::validate_output_paths(paths)
}
