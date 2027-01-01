use crate::agent_catalog::{AgentModuleDefinition, agent_modules};
use crate::config::{
    BypassActorConfig, CiImplementation, CiManagement, CiProjectCheck, CiReusableWorkflowCall,
    GleamCiConfig, IssueManagementConfig, ReleaseImplementation, ReleaseIntentModuleConfig,
    RequiredStatusCheckConfig, RulesetTargetRef, RustCoordinatedReleaseConfig,
};
use crate::presets::{LibraryInputs, Preset};
use crate::{BuiltinModule, ConfigBinding, FactoryConfig, ModuleManifest, builtin_modules};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

pub(crate) mod agent_failure;
pub(crate) mod agent_sources;
pub(crate) mod compiled;
mod init;
mod output;
pub(crate) mod resources;
mod review;
mod sync;
pub use agent_sources::{AgentSourceOutput, AgentSourcePlan, build_agent_source_plan};
pub use compiled::{
    CompileError, CompiledAgentOutput, ValidatedCompiledInputs, compile_agent_workflows,
    validate_compiled_inputs,
};
pub(crate) use init::validate_manifest as validate_native_manifest;
pub(crate) use init::validate_package as validate_native_package;
pub use output::{RenderError, render_to_directory, render_to_directory_with_compiled_inputs};
pub use review::{review_ruleset, review_ruleset_bytes};
pub(crate) use sync::recovery::ManagedRecovery;
pub use sync::{
    SyncError, SyncReport, init_repository, sync_repository, sync_repository_with_compiled_inputs,
    sync_repository_with_tools,
};
pub(crate) use sync::{
    check_directories, checked_root, read_regular, setting_checks, staged_replace,
    verified_managed_files, verify_snapshot,
};

#[cfg(target_os = "macos")]
pub(crate) fn resolve_os_root_alias(path: &Path) -> PathBuf {
    // Rewrite only the macOS root aliases /tmp and /var to /private/tmp and /private/var.
    // Keep all other symlinks unresolved so ancestor checks reject them.
    for (alias, expected_target, replacement) in [
        ("/tmp", "private/tmp", "/private/tmp"),
        ("/var", "private/var", "/private/var"),
    ] {
        if let Ok(rest) = path.strip_prefix(alias) {
            let is_expected_alias = std::fs::symlink_metadata(alias)
                .is_ok_and(|metadata| metadata.is_symlink())
                && std::fs::read_link(alias)
                    .is_ok_and(|target| target == Path::new(expected_target));
            if is_expected_alias {
                return if rest.as_os_str().is_empty() {
                    PathBuf::from(replacement)
                } else {
                    Path::new(replacement).join(rest)
                };
            }
        }
    }
    path.to_path_buf()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn resolve_os_root_alias(path: &Path) -> PathBuf {
    path.to_path_buf()
}

pub(crate) struct BytePlan {
    pub(crate) acme_version: &'static str,
    pub(crate) outputs: Vec<ByteOutput>,
}

pub(crate) fn expected_labels(
    config: &FactoryConfig,
) -> Result<Vec<crate::LabelDefinition>, RenderPlanError> {
    Ok(build_render_plan(config)?
        .outputs
        .into_iter()
        .find_map(|output| {
            if let TemplateInputs::Labels { labels } = output.inputs {
                Some(labels)
            } else {
                None
            }
        })
        .unwrap_or_default())
}

pub(crate) fn expected_ruleset_bytes(config: &FactoryConfig) -> Result<Vec<u8>, RenderPlanError> {
    let asset = builtin_modules()
        .iter()
        .flat_map(|module| module.assets)
        .find(|asset| asset.output_path == ".github/rulesets/main.json")
        .ok_or_else(|| RenderPlanError("missing bundled ruleset template".to_owned()))?;
    let output = PlannedOutput {
        module: "ruleset".to_owned(),
        path: asset.output_path,
        template: asset.template(),
        inputs: template_inputs(config, asset.output_path),
        tool_versions: BTreeMap::new(),
    };
    render_planned_output(&output, Preset::RustCli, None)
}

pub(crate) fn expected_ruleset(
    config: &FactoryConfig,
) -> Result<serde_json::Value, RenderPlanError> {
    let bytes = expected_ruleset_bytes(config)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| RenderPlanError(format!("rendered ruleset is invalid JSON: {error}")))
}

pub(crate) struct ByteOutput {
    pub(crate) module: String,
    pub(crate) path: &'static str,
    pub(crate) contents: Vec<u8>,
}

pub(crate) fn m2_byte_plan_with_inputs(
    plan: &RenderPlan,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<BytePlan, RenderPlanError> {
    let outputs = plan
        .outputs
        .iter()
        .map(|output| {
            let contents = output::render_output(output, preset, library_inputs)
                .map_err(|error| RenderPlanError(error.to_string()))?;
            Ok(ByteOutput {
                module: output.module.clone(),
                path: output.path,
                contents,
            })
        })
        .collect::<Result<_, RenderPlanError>>()?;
    Ok(BytePlan {
        acme_version: plan.acme_version,
        outputs,
    })
}

pub(crate) fn render_planned_output(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<u8>, RenderPlanError> {
    output::render_output(output, preset, library_inputs)
        .map_err(|error| RenderPlanError(error.to_string()))
}

pub(crate) fn m2_byte_plan(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<BytePlan, RenderPlanError> {
    m2_byte_plan_with_agents(config, root, settings, agent_modules())
}

fn m2_byte_plan_with_agents(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
    agents: &[AgentModuleDefinition],
) -> Result<BytePlan, RenderPlanError> {
    validate_config(config)?;
    let mut plan = build_render_plan_for_root_with_agents(config, root, agents)?;
    let removed_references = crate::release::ownership_handoff(config, root)
        .map_err(|error| RenderPlanError(error.to_string()))?;
    if config.modules.release.enabled() {
        crate::release::preflight_with_settings(config, root, settings)
            .map_err(|error| RenderPlanError(error.to_string()))?;
    }
    populate_homebrew_tap(config, root, settings, &mut plan)?;
    crate::release_intent::preflight_with_settings(config, root, settings)
        .map_err(RenderPlanError)?;
    let (preset, library_inputs) =
        crate::presets::preflight_ci_with_settings(config, root, settings)
            .map_err(|error| RenderPlanError(error.to_string()))?;
    let bytes = m2_byte_plan_with_inputs(&plan, preset, library_inputs.as_ref())?;
    if let Some(ci) = bytes
        .outputs
        .iter()
        .find(|output| output.path == ".github/workflows/ci.yml")
    {
        crate::release::check_references(Path::new(ci.path), &ci.contents, &removed_references)
            .map_err(|error| RenderPlanError(error.to_string()))?;
    }
    Ok(bytes)
}

fn final_byte_plan(
    config: &FactoryConfig,
    repository: &Path,
    compiled_inputs: Option<&Path>,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<BytePlan, RenderPlanError> {
    final_byte_plan_with_agents(
        config,
        repository,
        compiled_inputs,
        settings,
        agent_modules(),
    )
}

fn final_byte_plan_with_agents(
    config: &FactoryConfig,
    repository: &Path,
    compiled_inputs: Option<&Path>,
    settings: &BTreeMap<String, Vec<u8>>,
    agents: &[AgentModuleDefinition],
) -> Result<BytePlan, RenderPlanError> {
    crate::agent_catalog::validate(agents, builtin_modules())?;
    let mut plan = m2_byte_plan_with_agents(config, repository, settings, agents)?;
    if agents.iter().any(|module| module.enabled(config)) && compiled_inputs.is_none() {
        return Err(RenderPlanError(
            "enabled agent modules require --compiled-inputs DIR; explicitly compile and review approved inputs first"
                .to_owned(),
        ));
    }
    if let Some(directory) = compiled_inputs {
        let validated =
            compiled::validate_compiled_inputs_with_modules(config, repository, directory, agents)
                .map_err(|error| RenderPlanError(error.to_string()))?;
        plan.outputs
            .extend(validated.outputs.into_iter().map(|output| ByteOutput {
                module: output.ownership.module.name().to_owned(),
                path: output.ownership.path,
                contents: output.contents,
            }));
    }
    plan.outputs.sort_by_key(|output| output.path);
    validate_byte_outputs(&plan.outputs)?;
    Ok(plan)
}

fn validate_byte_outputs(outputs: &[ByteOutput]) -> Result<(), RenderPlanError> {
    validate_output_paths(outputs.iter().map(|output| output.path))
}

#[derive(Debug, Eq, PartialEq)]
pub struct RenderPlan {
    pub acme_version: &'static str,
    pub modules: Vec<ModuleManifest>,
    pub external_stages: Vec<ModuleManifest>,
    pub outputs: Vec<PlannedOutput>,
    pub tool_versions: BTreeMap<String, semver::Version>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct PlannedOutput {
    pub tool_versions: BTreeMap<String, semver::Version>,
    pub module: String,
    pub path: &'static str,
    pub template: &'static [u8],
    pub inputs: TemplateInputs,
}

#[derive(Debug, Eq, PartialEq)]
pub enum TemplateInputs {
    Static,
    ReviewRuleset {
        reviewer: crate::config::CopilotCodeReviewConfig,
    },
    Labels {
        labels: Vec<crate::LabelDefinition>,
    },
    IssueFormPolicy {
        blank_issues_enabled: bool,
    },
    SpecIssues {
        repository: String,
        comment_on_skip: bool,
        outside_tools: Option<Vec<crate::config::OutsideToolName>>,
    },
    NextBuild {
        repository: String,
        max_active_builds: u32,
        builder_model: String,
        assignment_token_secret: String,
    },
    AgentFailure {
        repository: String,
        inventory: Vec<agent_failure::WatchedWorkflow>,
    },
    IssueManagement {
        repository: String,
        config: IssueManagementConfig,
    },
    Release {
        repository: String,
        label: crate::config::ReleaseLabel,
    },
    ReleaseCheck,
    ReleaseBuild,
    HomebrewPublisher {
        tap: Option<String>,
        app_id_secret: String,
        app_private_key_secret: String,
    },
    ReleaseCoordinated {
        repository: String,
        config: RustCoordinatedReleaseConfig,
    },
    ReleaseDist {
        binary: crate::config::ReleaseBinaryName,
        include: Vec<crate::config::ReleaseIncludePath>,
        targets: Vec<crate::config::ReleaseTarget>,
    },
    Ci {
        required_check: String,
        steps: Vec<CiStep>,
        preparation_config_path: Option<String>,
        implementation: CiImplementation,
        msrv: Option<String>,
        gleam: Option<GleamCiConfig>,
        project_checks: Vec<CiProjectCheck>,
        workflows: Vec<CiReusableWorkflowCall>,
    },
    Ruleset {
        name: String,
        target_ref: RulesetTargetRef,
        required_checks: Vec<RequiredStatusCheckConfig>,
        bypass_actors: Vec<BypassActorConfig>,
        required_linear_history: bool,
        dismiss_stale_reviews_on_push: bool,
        required_review_thread_resolution: bool,
        required_approvals: u32,
        require_extra_approval_for_unattributed_changes: bool,
    },
    ReleaseIntent {
        config: ReleaseIntentModuleConfig,
        release_label: Option<crate::config::ReleaseLabel>,
        preparation_acme_version: Option<String>,
        preparation_config_path: String,
    },
}

pub(crate) fn build_render_plan_for_root(
    config: &FactoryConfig,
    root: &Path,
) -> Result<RenderPlan, RenderPlanError> {
    let mut plan = build_render_plan_for_root_with_agents(config, root, agent_modules())?;
    populate_homebrew_tap(config, root, &BTreeMap::new(), &mut plan)?;
    Ok(plan)
}

pub(crate) fn populate_homebrew_tap(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
    plan: &mut RenderPlan,
) -> Result<(), RenderPlanError> {
    if config.modules.release.homebrew_app().is_some() {
        let tap = crate::release::effective_dist_with_settings(config, root, settings)
            .map_err(|error| RenderPlanError(error.to_string()))?
            .tap
            .ok_or_else(|| RenderPlanError("missing Homebrew tap".into()))?;
        for output in &mut plan.outputs {
            if let TemplateInputs::HomebrewPublisher { tap: value, .. } = &mut output.inputs {
                *value = Some(tap.clone());
            }
        }
    }
    Ok(())
}

fn build_render_plan_for_root_with_agents(
    config: &FactoryConfig,
    root: &Path,
    agents: &[AgentModuleDefinition],
) -> Result<RenderPlan, RenderPlanError> {
    let mut plan = build_render_plan_with_agents(config, builtin_modules(), agents)?;
    if let Some(source) = &config.source_path {
        for output in &mut plan.outputs {
            let preparation_config_path = match &mut output.inputs {
                TemplateInputs::ReleaseIntent {
                    preparation_acme_version: Some(_),
                    preparation_config_path,
                    ..
                }
                | TemplateInputs::Ci {
                    preparation_config_path: Some(preparation_config_path),
                    ..
                } => Some(preparation_config_path),
                _ => None,
            };
            if let Some(preparation_config_path) = preparation_config_path {
                let root = std::path::absolute(root)
                    .map_err(|error| RenderPlanError(error.to_string()))?;
                let root = resolve_os_root_alias(&root);
                let path = crate::preparation::relative_config_path(&root, source)
                    .map_err(|error| RenderPlanError(error.to_string()))?;
                if path.contains("${{") {
                    return Err(RenderPlanError(
                        "release preparation config path must not contain GitHub Actions expressions"
                            .to_owned(),
                    ));
                }
                *preparation_config_path = path;
            }
        }
    }
    Ok(plan)
}

pub use crate::config::CiStep;

#[derive(Debug, Eq, PartialEq)]
pub struct RenderPlanError(pub(crate) String);

#[cfg(test)]
mod tool_dependency_tests {
    use super::*;

    struct Project(PathBuf);
    impl Drop for Project {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn a_shared_pin_stays_managed_until_the_last_consumer_leaves() {
        let mut config =
            FactoryConfig::from_toml(include_str!("../tests/fixtures/factory-cargo-dist.toml"))
                .unwrap();
        config.version = env!("CARGO_PKG_VERSION").into();
        config.modules.release.disable();
        config.modules.intake.disable();
        config.modules.build_cloud.disable();
        let mut catalog = builtin_modules().to_vec();
        let ci = catalog
            .iter_mut()
            .find(|module| module.manifest().unwrap().name == "ci")
            .unwrap();
        ci.manifest_toml = Box::leak(
            format!(
                "{}\n[dependencies]\nchangie = '=1.27.0'\n",
                ci.manifest_toml
            )
            .into_boxed_str(),
        );
        let project = Project(
            std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("acme-shared-pins-{}", std::process::id())),
        );
        std::fs::create_dir(&project.0).unwrap();
        std::fs::write(project.0.join("mise.toml"), "[tools]\n").unwrap();
        let versions = build_render_plan_with_catalog(&config, &catalog)
            .unwrap()
            .tool_versions;
        let initial =
            crate::settings::plan(&config, &project.0, &[], &BTreeSet::new(), None, &versions)
                .unwrap();
        assert_eq!(initial.records.len(), 1);
        std::fs::write(project.0.join("mise.toml"), &initial.after["mise.toml"]).unwrap();
        config.modules.release_intent.as_mut().unwrap().enabled = false;
        let versions = build_render_plan_with_catalog(&config, &catalog)
            .unwrap()
            .tool_versions;
        let remaining = crate::settings::plan(
            &config,
            &project.0,
            &initial.records,
            &BTreeSet::new(),
            None,
            &versions,
        )
        .unwrap();
        assert_eq!(remaining.records, initial.records);
        assert!(remaining.after.is_empty());
        let versions = build_render_plan(&config).unwrap().tool_versions;
        let relinquished = crate::settings::plan(
            &config,
            &project.0,
            &remaining.records,
            &BTreeSet::new(),
            None,
            &versions,
        )
        .unwrap();
        assert!(relinquished.records.is_empty());
        let text = std::str::from_utf8(&relinquished.after["mise.toml"]).unwrap();
        assert!(!text.contains("Managed by Acme"));
        let doc: toml::Value = toml::from_str(text).unwrap();
        assert_eq!(doc["tools"]["changie"].as_str(), Some("1.27.0"));
    }

    #[test]
    fn a_manifest_change_reaches_rendered_tool_checks() {
        let mut config =
            FactoryConfig::from_toml(include_str!("../tests/fixtures/factory-cargo-dist.toml"))
                .unwrap();
        config.version = env!("CARGO_PKG_VERSION").into();
        let mut catalog = builtin_modules().to_vec();
        for module in &mut catalog {
            module.manifest_toml = Box::leak(
                module
                    .manifest_toml
                    .replace("=0.34.0", "=0.33.1-rc.2+reviewed")
                    .replace("=1.27.0", "=1.28.1-rc.2+reviewed")
                    .into_boxed_str(),
            );
        }
        let plan = build_render_plan_with_catalog(&config, &catalog).unwrap();
        let inputs = crate::presets::LibraryInputs {
            channel: "1.89".into(),
            components: vec!["rustfmt".into(), "clippy".into()],
        };
        let bytes = m2_byte_plan_with_inputs(&plan, Preset::RustCli, Some(&inputs)).unwrap();
        let helper = bytes
            .outputs
            .iter()
            .find(|output| output.path == ".github/acme/release.py")
            .unwrap();
        let text = std::str::from_utf8(&helper.contents).unwrap();
        assert!(text.contains("DIST_VERSION = \"0.33.1-rc.2+reviewed\""));
        let release_check = bytes
            .outputs
            .iter()
            .find(|output| output.path == ".github/workflows/acme-release-check.yml")
            .unwrap();
        let text = std::str::from_utf8(&release_check.contents).unwrap();
        assert!(text.contains("install_args: cargo-dist@0.33.1-rc.2+reviewed\n"));
        assert!(text.contains("mise exec cargo-dist@0.33.1-rc.2+reviewed -- python3"));
        assert!(!text.contains("cargo +stable install"));
        let check = bytes
            .outputs
            .iter()
            .find(|output| output.path == ".github/workflows/changelog-check.yml")
            .unwrap();
        let text = std::str::from_utf8(&check.contents).unwrap();
        assert!(text.contains("changie-version: v1.28.1-rc.2+reviewed"));
        let preparation = bytes
            .outputs
            .iter()
            .find(|output| output.path == ".github/workflows/release-intent.yml")
            .unwrap();
        assert!(
            std::str::from_utf8(&preparation.contents)
                .unwrap()
                .contains("changie-version: v1.28.1-rc.2+reviewed")
        );
        let project = Project(
            std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("acme-manifest-pins-{}", std::process::id())),
        );
        std::fs::create_dir(&project.0).unwrap();
        std::fs::write(project.0.join("mise.toml"), "[tools]\n").unwrap();
        std::fs::write(
            project.0.join("Cargo.toml"),
            "[package]\nname = 'fixture'\n",
        )
        .unwrap();
        let native = crate::settings::plan(
            &config,
            &project.0,
            &[],
            &BTreeSet::new(),
            Some(Path::new("approved.toml")),
            &plan.tool_versions,
        )
        .unwrap();
        let mise: toml::Value =
            toml::from_str(std::str::from_utf8(&native.after["mise.toml"]).unwrap()).unwrap();
        assert_eq!(
            mise["tools"]["changie"].as_str(),
            Some("1.28.1-rc.2+reviewed")
        );
        assert_eq!(
            mise["tools"]["cargo-dist"].as_str(),
            Some("0.33.1-rc.2+reviewed")
        );
        assert_eq!(
            mise["tools"]["github:tylerbutler/acme"].as_str(),
            Some(config.version.as_str())
        );
        let dist: toml::Value =
            toml::from_str(std::str::from_utf8(&native.after["dist-workspace.toml"]).unwrap())
                .unwrap();
        assert_eq!(
            dist["dist"]["cargo-dist-version"].as_str(),
            Some("0.33.1-rc.2+reviewed")
        );
    }

    #[test]
    fn zigbuild_macos_builder_adds_only_the_build_hook_and_its_settings() {
        let fixture = include_str!("../tests/fixtures/factory-cargo-dist.toml");
        let mut default = FactoryConfig::from_toml(fixture).unwrap();
        default.version = env!("CARGO_PKG_VERSION").into();
        let mut zigbuild = FactoryConfig::from_toml(&format!(
            "{fixture}\n[acme.modules.release.cargo_dist]\nmacos_builder = \"zigbuild\"\n"
        ))
        .unwrap();
        zigbuild.version = env!("CARGO_PKG_VERSION").into();
        let inputs = crate::presets::LibraryInputs {
            channel: "1.88".into(),
            components: vec!["rustfmt".into(), "clippy".into()],
        };
        let render = |config: &FactoryConfig| {
            let plan = build_render_plan(config).unwrap();
            let bytes = m2_byte_plan_with_inputs(&plan, Preset::RustCli, Some(&inputs)).unwrap();
            let outputs: BTreeMap<_, _> = bytes
                .outputs
                .into_iter()
                .map(|output| (output.path.to_owned(), output.contents))
                .collect();
            (plan.tool_versions, outputs)
        };
        let (default_versions, mut default_outputs) = render(&default);
        let (zigbuild_versions, mut zigbuild_outputs) = render(&zigbuild);
        let build = ".github/workflows/acme-release-build.yml";
        assert!(!default_outputs.contains_key(build));
        assert!(!default_versions.contains_key("zig"));
        assert!(!default_versions.contains_key("cargo-zigbuild"));
        assert_eq!(zigbuild_versions["zig"].to_string(), "0.17.1");
        assert_eq!(zigbuild_versions["cargo-zigbuild"].to_string(), "0.25.1");
        assert_eq!(
            zigbuild_outputs.remove(build).unwrap(),
            include_bytes!("../modules/github-release-execution/assets/acme-release-build.yml")
        );
        // The opt-in adds one workflow and changes no other rendered bytes.
        default_outputs.remove("factory/managed-files.json");
        zigbuild_outputs.remove("factory/managed-files.json");
        assert_eq!(default_outputs, zigbuild_outputs);

        let project = Project(
            std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("acme-zigbuild-settings-{}", std::process::id())),
        );
        std::fs::create_dir(&project.0).unwrap();
        std::fs::write(
            project.0.join("dist-workspace.toml"),
            "[workspace]\nmembers = [\"cargo:.\"]\n\n[dist]\ntargets = [\"aarch64-apple-darwin\"]\n",
        )
        .unwrap();
        let settings = |versions| {
            crate::settings::plan(&zigbuild, &project.0, &[], &BTreeSet::new(), None, versions)
                .unwrap()
        };
        let plan = settings(&zigbuild_versions);
        let mise = std::str::from_utf8(&plan.after["mise.toml"]).unwrap();
        assert!(mise.contains(
            "# Managed by Acme. The cargo-dist integration requires cargo-zigbuild.\n\
             cargo-zigbuild = \"0.25.1\"\n"
        ));
        assert!(mise.contains(
            "# Managed by Acme. The cargo-dist integration requires zig.\nzig = \"0.17.1\"\n"
        ));
        let dist: toml::Value =
            toml::from_str(std::str::from_utf8(&plan.after["dist-workspace.toml"]).unwrap())
                .unwrap();
        assert_eq!(dist["dist"]["build-local-artifacts"].as_bool(), Some(false));
        assert_eq!(
            dist["dist"]["local-artifacts-jobs"],
            toml::Value::Array(vec![crate::release::ZIGBUILD_JOB.into()])
        );
        let unhooked = settings(&default_versions);
        let mise = std::str::from_utf8(&unhooked.after["mise.toml"]).unwrap();
        assert!(!mise.contains("zig"));
        let dist: toml::Value =
            toml::from_str(std::str::from_utf8(&unhooked.after["dist-workspace.toml"]).unwrap())
                .unwrap();
        assert!(dist["dist"].get("build-local-artifacts").is_none());
        assert!(dist["dist"].get("local-artifacts-jobs").is_none());
    }
}

impl fmt::Display for RenderPlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RenderPlanError {}

/// Plan M2 templates and stage dependencies, not full compiled workflow output.
pub fn build_render_plan(config: &FactoryConfig) -> Result<RenderPlan, RenderPlanError> {
    build_render_plan_with_catalog(config, builtin_modules())
}

pub fn build_render_plan_with_catalog(
    config: &FactoryConfig,
    catalog: &[BuiltinModule],
) -> Result<RenderPlan, RenderPlanError> {
    build_render_plan_with_agents(config, catalog, agent_modules())
}

pub(crate) fn build_render_plan_with_agents(
    config: &FactoryConfig,
    catalog: &[BuiltinModule],
    agents: &[AgentModuleDefinition],
) -> Result<RenderPlan, RenderPlanError> {
    validate_config(config)?;
    plan_with_catalog(config, catalog, agents)
}

/// Inspect the selected modules without requiring the installed version of Acme.
/// Return only manifests. Render and sync must still check the version pin.
pub fn configured_modules(config: &FactoryConfig) -> Result<Vec<ModuleManifest>, RenderPlanError> {
    validate_module_settings(config)?;
    crate::presets::select(config)?;
    let plan = plan_with_catalog(config, builtin_modules(), agent_modules())?;
    Ok(plan
        .modules
        .into_iter()
        .chain(plan.external_stages)
        .collect())
}

fn plan_with_catalog(
    config: &FactoryConfig,
    catalog: &[BuiltinModule],
    agents: &[AgentModuleDefinition],
) -> Result<RenderPlan, RenderPlanError> {
    crate::agent_catalog::validate(agents, catalog)?;
    let failure_inventory = agent_failure::inventory(config, agents)?;
    let mut modules = BTreeMap::new();
    for module in catalog {
        let mut manifest = module
            .manifest()
            .map_err(|error| RenderPlanError(error.to_string()))?;
        let enabled = module_enabled(config, module, &manifest, agents)?;
        if enabled {
            resources::instantiate_labels(config, &mut manifest)?;
        }
        let name = manifest.name.clone();
        if modules
            .insert(name.clone(), (module, manifest, enabled))
            .is_some()
        {
            return Err(RenderPlanError(format!("duplicate catalog module {name}")));
        }
    }
    for name in ["ci", "issue-forms", "ruleset"] {
        if !modules.contains_key(name) {
            return Err(RenderPlanError(format!("missing catalog module {name}")));
        }
    }

    let mut external_stages = external_stages(config, agents)?;
    let mut nodes = BTreeMap::new();
    for (_, manifest, enabled) in modules.values_mut() {
        if *enabled {
            normalize(manifest)?;
            nodes.insert(manifest.name.clone(), &*manifest);
        }
    }
    for stage in &mut external_stages {
        normalize(stage)?;
        nodes.insert(stage.name.clone(), &*stage);
    }
    let tool_versions = crate::manifest::resolve_dependencies(config, nodes.values().copied())
        .map_err(RenderPlanError)?;
    let order = dependency_order(&nodes)?;
    let mut plan = RenderPlan {
        acme_version: env!("CARGO_PKG_VERSION"),
        modules: Vec::new(),
        external_stages: Vec::new(),
        outputs: Vec::new(),
        tool_versions: tool_versions.clone(),
    };
    for name in order {
        if let Some((module, manifest, true)) = modules.remove(&name) {
            for asset in module
                .assets
                .iter()
                .filter(|asset| module_asset_selected(config, &name, asset.output_path))
                .filter(|asset| {
                    asset.output_path != agent_failure::WORKFLOW || !failure_inventory.is_empty()
                })
            {
                plan.outputs.push(PlannedOutput {
                    tool_versions: tool_versions.clone(),
                    module: name.clone(),
                    path: asset.output_path,
                    template: asset.template(),
                    inputs: TemplateInputs::Static,
                });
            }
            plan.modules.push(manifest);
        }
    }
    plan.external_stages = external_stages;
    for output in &mut plan.outputs {
        output.inputs = if output.path == agent_failure::WORKFLOW {
            TemplateInputs::AgentFailure {
                repository: config.repository.clone(),
                inventory: failure_inventory.clone(),
            }
        } else {
            template_inputs(config, output.path)
        };
    }
    plan.outputs.extend(resources::outputs(
        config,
        &plan.modules,
        &plan.external_stages,
        &tool_versions,
    )?);
    plan.outputs.sort_by_key(|output| output.path);
    validate_paths(&plan.outputs, &plan.modules, config)?;
    resources::validate_forms(&plan.outputs)?;
    Ok(plan)
}

fn module_asset_selected(config: &FactoryConfig, module: &str, path: &str) -> bool {
    match module {
        module if crate::trellis::selected(config, module) => false,
        "ci" => {
            config.modules.ci.management() != CiManagement::Existing
                && (path != ".github/actions/setup-rust/action.yml"
                    || config.modules.ci.effective_implementation() == CiImplementation::Rust)
        }
        "github-release-execution" => release_asset_selected(config, path),
        "review" => config
            .modules
            .review
            .active()
            .is_some_and(|review| review.reviewers.values().any(|reviewer| reviewer.automatic)),
        _ => true,
    }
}

fn release_asset_selected(config: &FactoryConfig, path: &str) -> bool {
    match path {
        "dist-workspace.toml" => {
            config
                .modules
                .release
                .rust_coordinated()
                .and_then(|cfg| cfg.cargo_dist)
                == Some(crate::config::ReleaseDistConfig::Generated)
        }
        ".github/workflows/acme-release-build.yml" => config.modules.release.zigbuild_selected(),
        ".github/workflows/acme-publish-homebrew.yml" => {
            config.modules.release.homebrew_app().is_some()
        }
        ".github/workflows/acme-release-check.yml"
        | ".github/workflows/acme-release-status.yml" => {
            config.modules.release.implementation() == Some(ReleaseImplementation::CargoDist)
        }
        _ => true,
    }
}

fn module_enabled(
    config: &FactoryConfig,
    module: &BuiltinModule,
    manifest: &ModuleManifest,
    agents: &[AgentModuleDefinition],
) -> Result<bool, RenderPlanError> {
    let (binding, gate, enabled) = match manifest.name.as_str() {
        "toolchain" => (
            ConfigBinding::ModuleSection("modules.toolchain"),
            "enabled-toolchain",
            config.modules.toolchain.enabled(),
        ),
        "ci" => (
            ConfigBinding::ModuleSection("modules.ci"),
            "required-status-check",
            config.modules.ci.enabled(),
        ),
        "issue-forms" => (
            ConfigBinding::ModuleSection("modules.issue_forms"),
            "enabled-issue-forms",
            config.modules.issue_forms_enabled(),
        ),
        "spec-issues" => (
            ConfigBinding::ModuleSection("modules.spec_issues"),
            "enabled-spec-issues",
            config.modules.spec_issues.enabled(),
        ),
        "next_build" => (
            ConfigBinding::ModuleSection("modules.next_build"),
            "enabled-next-build",
            config.modules.next_build.enabled(),
        ),
        "agent_failure" => (
            ConfigBinding::ModuleSection("modules.agent_failure"),
            "human-merge",
            config.modules.agent_failure.enabled()
                && agents.iter().any(|module| module.enabled(config)),
        ),
        "review" => (
            ConfigBinding::ModuleSection("modules.review"),
            "enabled-review",
            config.modules.review.enabled(),
        ),
        "ruleset" => (
            ConfigBinding::HumanMerge,
            "human-merge",
            config.modules.merge.enabled(),
        ),
        "github-release-execution" => (
            ConfigBinding::ModuleSection("modules.release"),
            "human-merged-release-pr",
            config.modules.release.enabled(),
        ),
        "release_intent" => (
            ConfigBinding::ModuleSection("modules.release_intent"),
            "enabled-release-intent",
            config
                .modules
                .release_intent
                .as_ref()
                .is_some_and(|module| module.enabled),
        ),
        name => return Err(RenderPlanError(format!("unsupported render module {name}"))),
    };
    if module.binding != binding || manifest.gate != gate {
        return Err(RenderPlanError(format!(
            "unsupported binding or gate for render module {}",
            manifest.name
        )));
    }
    Ok(enabled)
}

fn validate_module_settings(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    config
        .validate_local()
        .map_err(|error| RenderPlanError(error.to_string()))?;
    if let Some(module) = config
        .modules
        .issue_management
        .as_ref()
        .filter(|m| m.enabled)
    {
        module.validate().map_err(RenderPlanError)?;
    }
    if config.modules.release.enabled() || config.issue_automation_enabled() {
        let valid_segment = |segment: &str| {
            !segment.is_empty()
                && !matches!(segment, "." | "..")
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        };
        if !matches!(config.repository.split('/').collect::<Vec<_>>().as_slice(),
            [owner, repository] if valid_segment(owner) && valid_segment(repository))
        {
            return Err(RenderPlanError(
                "enabled module requires a literal owner/repository identity".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_config(config: &FactoryConfig) -> Result<Preset, RenderPlanError> {
    validate_module_settings(config)?;
    if config.version != env!("CARGO_PKG_VERSION") {
        let hint =
            if config.schema_version == 2 && crate::upgrades::is_upgradable_pin(&config.version) {
                "; run `acme sync` to upgrade the factory config"
            } else {
                ""
            };
        return Err(RenderPlanError(format!(
            "acme.version {:?} must be a concrete version matching running acme {}; use {:?} (tag v{}) or install the binary matching the approved pin{hint}",
            config.version,
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_VERSION"),
        )));
    }
    crate::presets::select(config)
}

fn external_stages(
    config: &FactoryConfig,
    agents: &[AgentModuleDefinition],
) -> Result<Vec<ModuleManifest>, RenderPlanError> {
    let mut stages = agents
        .iter()
        .filter(|module| module.enabled(config))
        .map(|module| {
            module
                .manifest()
                .map_err(|error| RenderPlanError(error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if config.modules.merge.enabled() {
        stages.push(
            ModuleManifest::from_toml(include_str!("../modules/merge/module.toml"))
                .map_err(|error| RenderPlanError(error.to_string()))?,
        );
    }
    stages.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(stages)
}

fn normalize(manifest: &mut ModuleManifest) -> Result<(), RenderPlanError> {
    for capabilities in [&mut manifest.needs, &mut manifest.provides] {
        if capabilities.iter().any(|value| value.trim().is_empty()) {
            return Err(RenderPlanError(format!(
                "empty capability in {}",
                manifest.name
            )));
        }
        capabilities.sort();
        capabilities.dedup();
    }
    Ok(())
}

fn dependency_order(
    nodes: &BTreeMap<String, &ModuleManifest>,
) -> Result<Vec<String>, RenderPlanError> {
    let mut providers = BTreeMap::new();
    for (name, node) in nodes {
        for capability in &node.provides {
            if let Some(previous) = providers.insert(capability, name) {
                return Err(RenderPlanError(format!(
                    "ambiguous capability {capability}: {previous} and {name}"
                )));
            }
        }
    }
    let mut dependencies = BTreeMap::new();
    for (name, node) in nodes {
        let mut needs = BTreeSet::new();
        for capability in &node.needs {
            let provider = providers.get(capability).ok_or_else(|| {
                RenderPlanError(format!(
                    "module {name} needs missing capability {capability}"
                ))
            })?;
            needs.insert((*provider).clone());
        }
        dependencies.insert(name.clone(), needs);
    }
    let mut order = Vec::new();
    while !dependencies.is_empty() {
        let ready = dependencies
            .iter()
            .find(|(_, needs)| needs.is_empty())
            .map(|(name, _)| name.clone())
            .ok_or_else(|| {
                RenderPlanError(format!(
                    "capability cycle among {}",
                    dependencies.keys().cloned().collect::<Vec<_>>().join(", ")
                ))
            })?;
        dependencies.remove(&ready);
        for needs in dependencies.values_mut() {
            needs.remove(&ready);
        }
        order.push(ready);
    }
    Ok(order)
}

fn next_build_template_inputs(config: &FactoryConfig) -> TemplateInputs {
    let next_build = config
        .modules
        .next_build
        .active()
        .expect("selected next_build");
    let build_cloud = config
        .modules
        .build_cloud
        .active()
        .expect("next_build requires build_cloud");
    TemplateInputs::NextBuild {
        repository: config.repository.clone(),
        max_active_builds: next_build.max_active_builds,
        builder_model: build_cloud.builder_model.as_str().to_owned(),
        assignment_token_secret: build_cloud.assignment_token_secret.clone(),
    }
}

fn template_inputs(config: &FactoryConfig, path: &str) -> TemplateInputs {
    let modules = &config.modules;
    let release_label = modules
        .release
        .enabled()
        .then(|| modules.release.release_label())
        .flatten();
    match path {
        ".github/rulesets/acme-review.json" => TemplateInputs::ReviewRuleset {
            reviewer: modules
                .review
                .active()
                .and_then(|review| review.reviewers.values().next())
                .expect("selected automatic reviewer")
                .clone(),
        },
        ".github/workflows/acme-spec-issues.yml" => TemplateInputs::SpecIssues {
            repository: config.repository.clone(),
            comment_on_skip: modules
                .spec_issues
                .as_ref()
                .is_some_and(|settings| settings.comment_on_skip),
            outside_tools: modules
                .spec_issues
                .as_ref()
                .and_then(|module| module.outside_tools.clone()),
        },
        ".github/workflows/acme-next-build.yml" => next_build_template_inputs(config),
        ".github/workflows/issue-management.md" => TemplateInputs::IssueManagement {
            repository: config.repository.clone(),
            config: config
                .modules
                .issue_management
                .as_ref()
                .expect("issue management module is enabled")
                .clone(),
        },
        ".github/workflows/acme-release.yml"
        | ".github/workflows/acme-release-status.yml"
        | ".github/acme/release.py" => release_template_inputs(config, path),
        ".github/workflows/acme-release-check.yml" => TemplateInputs::ReleaseCheck,
        ".github/workflows/acme-release-build.yml" => TemplateInputs::ReleaseBuild,
        ".github/workflows/acme-publish-homebrew.yml" => homebrew_template_inputs(config),
        "dist-workspace.toml" => {
            let coordinated = modules
                .release
                .rust_coordinated()
                .expect("selected generated release");
            TemplateInputs::ReleaseDist {
                binary: coordinated
                    .binary
                    .clone()
                    .expect("validated generated release binary"),
                include: coordinated.include.clone(),
                targets: modules.release.as_ref().unwrap().effective_targets(),
            }
        }
        ".github/workflows/ci.yml" => ci_template_inputs(config),
        ".github/rulesets/main.json" => {
            let settings = config.effective_ruleset_settings();
            TemplateInputs::Ruleset {
                name: settings.name,
                target_ref: settings.target_ref,
                required_checks: settings.required_status_checks,
                bypass_actors: settings.bypass_actors,
                required_linear_history: settings.required_linear_history,
                dismiss_stale_reviews_on_push: settings.dismiss_stale_reviews_on_push,
                required_review_thread_resolution: settings.required_review_thread_resolution,
                required_approvals: modules
                    .merge
                    .as_ref()
                    .map_or(0, |merge| merge.required_approvals),
                require_extra_approval_for_unattributed_changes: modules
                    .merge
                    .as_ref()
                    .is_some_and(|merge| merge.require_extra_approval_for_unattributed_changes),
            }
        }
        ".github/workflows/changelog-check.yml" | ".github/workflows/release-intent.yml" => modules
            .release_intent
            .as_ref()
            .filter(|module| module.enabled)
            .cloned()
            .map_or(TemplateInputs::Static, |intent| {
                TemplateInputs::ReleaseIntent {
                    preparation_config_path: "factory/factory.toml".to_owned(),
                    preparation_acme_version: (release_label.is_some()
                        && intent.implementation()
                            == crate::config::ReleaseIntentImplementation::Changie)
                        .then(|| config.version.clone()),
                    config: intent,
                    release_label,
                }
            }),
        _ => TemplateInputs::Static,
    }
}

fn homebrew_template_inputs(config: &FactoryConfig) -> TemplateInputs {
    let options = config
        .modules
        .release
        .homebrew_app()
        .expect("selected Homebrew publisher");
    TemplateInputs::HomebrewPublisher {
        tap: None,
        app_id_secret: options
            .app_id_secret
            .clone()
            .expect("validated App ID secret"),
        app_private_key_secret: options
            .app_private_key_secret
            .clone()
            .expect("validated App private key secret"),
    }
}

fn ci_template_inputs(config: &FactoryConfig) -> TemplateInputs {
    let modules = &config.modules;
    let ci = modules.ci.as_ref().unwrap();
    let mut steps = Vec::new();
    if modules.release.enabled()
        && modules.release.implementation() == Some(ReleaseImplementation::CargoDist)
    {
        steps.push(CiStep {
            name: "Release snapshot freshness".to_owned(),
            command: "python3 .github/acme/release.py check-snapshot".to_owned(),
        });
    }
    steps.extend_from_slice(ci.steps());
    TemplateInputs::Ci {
        required_check: ci.declared_checks()[0].to_string(),
        preparation_config_path: crate::release_intent::preparation_enabled(config)
            .then(|| "factory/factory.toml".to_owned()),
        steps,
        implementation: ci.effective_implementation(),
        msrv: ci.rust().as_ref().and_then(|rust| rust.msrv.clone()),
        gleam: ci.gleam().cloned(),
        project_checks: ci.project_checks().to_vec(),
        workflows: ci.workflows().to_vec(),
    }
}

fn release_template_inputs(config: &FactoryConfig, path: &str) -> TemplateInputs {
    let release = &config.modules.release;
    match release.implementation() {
        Some(ReleaseImplementation::RustCoordinated) => TemplateInputs::ReleaseCoordinated {
            repository: config.repository.clone(),
            config: release
                .rust_coordinated()
                .cloned()
                .expect("validated rust_coordinated config"),
        },
        Some(ReleaseImplementation::Trellis) => TemplateInputs::Static,
        Some(ReleaseImplementation::CargoDist) | None => {
            if matches!(
                path,
                ".github/workflows/acme-release.yml"
                    | ".github/workflows/acme-release-status.yml"
                    | ".github/acme/release.py"
            ) {
                TemplateInputs::Release {
                    repository: config.repository.clone(),
                    label: release
                        .release_label()
                        .expect("validated enabled release label"),
                }
            } else {
                TemplateInputs::Static
            }
        }
    }
}

pub(crate) fn validate_output_paths<'a>(
    outputs: impl IntoIterator<Item = &'a str>,
) -> Result<(), RenderPlanError> {
    let mut paths = BTreeSet::new();
    for path in outputs {
        if path.is_empty()
            || path
                .bytes()
                .any(|byte| !byte.is_ascii_alphanumeric() && !b"-_./".contains(&byte))
            || path.split('/').any(|part| {
                part.is_empty() || matches!(part, "." | "..") || part.eq_ignore_ascii_case(".git")
            })
        {
            return Err(RenderPlanError(format!("unsafe output path {path:?}")));
        }
        let folded = path.to_ascii_lowercase();
        if !paths.insert(folded.clone()) {
            return Err(RenderPlanError(format!("output path collision at {path}")));
        }
    }
    for path in &paths {
        for (index, _) in path.match_indices('/') {
            if paths.contains(&path[..index]) {
                return Err(RenderPlanError(format!("overlapping output path {path}")));
            }
        }
    }
    Ok(())
}

struct InventoryValidationContext {
    ci_management: CiManagement,
    ci_implementation: CiImplementation,
    release_dist_config: Option<crate::config::ReleaseDistConfig>,
    release_implementation: Option<ReleaseImplementation>,
}

fn validate_inventory_entry(
    path: &str,
    owner: &str,
    outputs: &[PlannedOutput],
    selected_modules: &[ModuleManifest],
    config: &FactoryConfig,
    context: &InventoryValidationContext,
) -> Result<(), RenderPlanError> {
    if crate::trellis::selected(config, owner) {
        return Ok(());
    }
    if owner == "ci" && context.ci_management == CiManagement::Existing {
        if outputs.iter().any(|output| output.path == path) {
            return Err(RenderPlanError(format!(
                "existing CI mode must not emit {path}"
            )));
        }
        return Ok(());
    }
    if owner == "ci"
        && path == ".github/actions/setup-rust/action.yml"
        && context.ci_implementation != CiImplementation::Rust
    {
        if outputs.iter().any(|output| output.path == path) {
            return Err(RenderPlanError(format!(
                "non-Rust CI mode must not emit {path}"
            )));
        }
        return Ok(());
    }
    if owner == "github-release-execution"
        && context.release_implementation != Some(ReleaseImplementation::CargoDist)
        && matches!(
            path,
            ".github/workflows/acme-release-check.yml"
                | ".github/workflows/acme-release-status.yml"
        )
    {
        return Ok(());
    }
    if owner == "github-release-execution"
        && path == ".github/workflows/acme-release-build.yml"
        && !config.modules.release.zigbuild_selected()
    {
        if outputs.iter().any(|output| output.path == path) {
            return Err(RenderPlanError(format!(
                "the cargo-dist macOS builder must not emit {path}"
            )));
        }
        return Ok(());
    }
    if owner == "github-release-execution"
        && path == ".github/workflows/acme-publish-homebrew.yml"
        && config.modules.release.homebrew_app().is_none()
    {
        return Ok(());
    }
    if owner == "github-release-execution"
        && path == "dist-workspace.toml"
        && context.release_dist_config != Some(crate::config::ReleaseDistConfig::Generated)
    {
        if outputs.iter().any(|output| output.path == path) {
            return Err(RenderPlanError(format!(
                "existing release dist_config mode must not emit {path}"
            )));
        }
        return Ok(());
    }
    if selected_modules.iter().any(|module| module.name == owner)
        && !outputs.iter().any(|output| output.path == path)
    {
        return Err(RenderPlanError(format!(
            "missing output {path} for module {owner}"
        )));
    }
    Ok(())
}

fn validate_paths(
    outputs: &[PlannedOutput],
    selected_modules: &[ModuleManifest],
    config: &FactoryConfig,
) -> Result<(), RenderPlanError> {
    let ci_management = config.modules.ci.management();
    let ci_implementation = config.modules.ci.effective_implementation();
    let release_dist_config = config
        .modules
        .release
        .rust_coordinated()
        .and_then(|cfg| cfg.cargo_dist);
    let release_implementation = config.modules.release.implementation();
    let chooser = config
        .modules
        .issue_forms
        .active()
        .is_some_and(|forms| forms.blank_issues_enabled.is_some());
    let context = InventoryValidationContext {
        ci_management,
        ci_implementation,
        release_dist_config,
        release_implementation,
    };
    validate_output_paths(outputs.iter().map(|output| output.path))?;
    let inventory = m2_inventory()?;
    for output in outputs {
        let selected =
            output.module != "review" || module_asset_selected(config, &output.module, output.path);
        if inventory.get(output.path) != Some(&output.module) || !selected {
            return Err(RenderPlanError(format!(
                "output {} is outside module {}'s M2 inventory",
                output.path, output.module
            )));
        }
    }
    for (path, owner) in inventory {
        if owner == "review" && !module_asset_selected(config, &owner, path) {
            continue;
        }
        if path == ".github/ISSUE_TEMPLATE/config.yml" && !chooser {
            if outputs.iter().any(|output| output.path == path) {
                return Err(RenderPlanError(
                    "issue chooser policy is not configured".into(),
                ));
            }
            continue;
        }
        validate_inventory_entry(path, &owner, outputs, selected_modules, config, &context)?;
    }
    Ok(())
}

fn m2_inventory() -> Result<BTreeMap<&'static str, String>, RenderPlanError> {
    let mut inventory = BTreeMap::new();
    for path in resources::PATHS {
        inventory.insert(
            path,
            if path == ".github/ISSUE_TEMPLATE/config.yml" {
                "issue-forms".to_owned()
            } else {
                resources::OWNER.to_owned()
            },
        );
    }
    for module in builtin_modules() {
        let manifest = module
            .manifest()
            .map_err(|error| RenderPlanError(error.to_string()))?;
        for asset in module.assets {
            inventory.insert(asset.output_path, manifest.name.clone());
        }
    }
    Ok(inventory)
}

#[cfg(test)]
mod tests {
    use super::{ByteOutput, validate_byte_outputs};

    fn spec_issues_workflow(declaration: &str) -> String {
        let input = include_str!("../tests/fixtures/factory-spec-issues-only.toml")
            .replace("example/spec-only", "example/first");
        let mut config =
            crate::FactoryConfig::from_toml(&format!("{input}\n{declaration}")).unwrap();
        config.version = env!("CARGO_PKG_VERSION").to_owned();
        let plan = super::build_render_plan(&config).unwrap();
        let output = plan
            .outputs
            .iter()
            .find(|output| output.path == ".github/workflows/acme-spec-issues.yml")
            .unwrap();
        String::from_utf8(
            super::output::render_output(output, crate::presets::Preset::RustCli, None).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn spec_issues_omitted_outside_tools_preserves_workflow_bytes() {
        let (_, expected) =
            include_str!("../tests/snapshots/module_portability__spec_issues_example_first.snap")
                .split_once("expression: yaml\n---\n")
                .unwrap();
        assert_eq!(spec_issues_workflow(""), expected);
    }

    #[test]
    fn spec_issues_outside_tools_is_safe_json_for_only_the_check_job() {
        let omitted = spec_issues_workflow("");
        for names in [
            serde_json::json!([]),
            serde_json::json!(["Trellis", "gh-aw", "GitHub Actions", "v1.2_tool"]),
        ] {
            let workflow = spec_issues_workflow(&format!("outside_tools = {names}"));
            let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(&workflow).unwrap();
            let step = &parsed["jobs"]["check"]["steps"][1];
            let json = step["env"]["ACME_OUTSIDE_TOOLS"].as_str().unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(json).unwrap(),
                names
            );
            let run = step["run"].as_str().unwrap();
            assert_eq!(
                run,
                "python3 -B .github/acme/spec-issues.py check --repository \"$ACME_REPOSITORY\" --base HEAD^1 --outside-tools \"$ACME_OUTSIDE_TOOLS\""
            );
            let (_, link) = workflow.split_once("\n  link:\n").unwrap();
            let (_, omitted_link) = omitted.split_once("\n  link:\n").unwrap();
            assert_eq!(link, omitted_link);
            assert_eq!(workflow.matches("ACME_OUTSIDE_TOOLS").count(), 2);
            assert!(parsed["env"].get("ACME_OUTSIDE_TOOLS").is_none());
            assert!(!workflow.contains("@@"));
        }
    }

    #[test]
    fn spec_issues_renders_both_optional_settings() {
        let workflow = spec_issues_workflow("comment_on_skip = true\noutside_tools = ['Trellis']");
        let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(&workflow).unwrap();
        let check = &parsed["jobs"]["check"]["steps"][1];
        assert_eq!(
            check["env"]["ACME_OUTSIDE_TOOLS"].as_str(),
            Some("[\"Trellis\"]")
        );
        let open = &parsed["jobs"]["open"]["steps"][1];
        assert!(
            open["run"]
                .as_str()
                .unwrap()
                .ends_with("--comment-on-skip true")
        );
        assert!(!workflow.contains("@@"));
    }

    #[test]
    fn spec_authoring_form_matches_the_reviewed_fixtures() {
        let input = format!(
            "{}\n[acme.modules.issue_forms]\nenabled = true",
            include_str!("../tests/fixtures/factory-spec-issues-only.toml")
        );
        let mut config = crate::FactoryConfig::from_toml(&input).unwrap();
        config.version = env!("CARGO_PKG_VERSION").to_owned();
        let plan = super::build_render_plan(&config).unwrap();
        let output = plan
            .outputs
            .iter()
            .find(|output| output.path == ".github/ISSUE_TEMPLATE/spec-request.yml")
            .unwrap();
        let bytes =
            super::output::render_output(output, crate::presets::Preset::RustCli, None).unwrap();
        assert_eq!(
            bytes,
            include_bytes!("../tests/fixtures/source-v2/.github/ISSUE_TEMPLATE/spec-request.yml")
        );
        assert_eq!(
            bytes,
            include_bytes!(
                "../tests/snapshots/render__default__github__ISSUE_TEMPLATE__spec-request_yml.snap.txt"
            )
        );
    }

    fn union_outputs(paths: &[&'static str]) -> Vec<ByteOutput> {
        paths
            .iter()
            .enumerate()
            .map(|(index, path)| ByteOutput {
                module: if index == 0 { "ci" } else { "intake" }.to_owned(),
                path,
                contents: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn final_union_rejects_collisions_and_file_directory_overlaps() {
        for paths in [
            [".github/workflows/ci.yml", ".github/workflows/ci.yml"],
            [".GITHUB/workflows/CI.yml", ".github/workflows/ci.yml"],
            [".github/workflows", ".github/workflows/intake.md"],
            ["scripts", "scripts/check-build-approval.py"],
        ] {
            assert!(
                validate_byte_outputs(&union_outputs(&paths)).is_err(),
                "accepted conflicting union paths: {paths:?}"
            );
        }
    }

    #[test]
    fn final_union_rejects_unsafe_paths_but_accepts_distinct_file_prefixes() {
        for path in [
            "../escape",
            "/absolute",
            ".git/config",
            "scripts\\helper",
            "",
        ] {
            assert!(
                validate_byte_outputs(&union_outputs(&["safe", path])).is_err(),
                "accepted unsafe union path: {path:?}"
            );
        }
        assert!(
            validate_byte_outputs(&union_outputs(&[
                ".github/workflows/intake.md",
                ".github/workflows/intake.md-extra",
                "scripts/check-build-approval.py",
            ]))
            .is_ok()
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn resolve_os_root_alias_rewrites_only_tmp_and_var_root_aliases() {
        use super::resolve_os_root_alias;
        use std::path::{Path, PathBuf};

        assert_eq!(
            resolve_os_root_alias(Path::new("/tmp")),
            PathBuf::from("/private/tmp")
        );
        assert_eq!(
            resolve_os_root_alias(Path::new("/tmp/acme-preview/nested")),
            PathBuf::from("/private/tmp/acme-preview/nested")
        );
        assert_eq!(
            resolve_os_root_alias(Path::new("/var")),
            PathBuf::from("/private/var")
        );
        assert_eq!(
            resolve_os_root_alias(Path::new("/var/folders/abc")),
            PathBuf::from("/private/var/folders/abc")
        );
        for unchanged in [
            "/tmp-other/acme",
            "/var-other/acme",
            "/private/tmp/acme",
            "tmp/acme",
            "var/acme",
        ] {
            assert_eq!(
                resolve_os_root_alias(Path::new(unchanged)),
                PathBuf::from(unchanged)
            );
        }
    }
}
