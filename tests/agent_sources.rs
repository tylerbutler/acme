use acme::FactoryConfig;
use acme::agent_catalog::{AgentModule, AgentOwnedPath, AgentPathKind, agent_modules};
use acme::config as config_types;
use acme::config::ModelId;
use acme::render::{AgentSourcePlan, build_agent_source_plan, build_render_plan};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/ci.rs"]
mod ci_fixture;

#[path = "support/shared_config.rs"]
mod shared_config;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const INTAKE: &str = ".github/workflows/intake.md";
const BUILD: &str = ".github/workflows/build-cloud.md";
const HELPER: &str = "scripts/check-build-approval.py";
const REVIEW: &str = ".github/workflows/acme-review.md";

fn config() -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(FACTORY).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-agent-sources-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("AGENTS.md"),
            "Human-owned project instructions.\n",
        )
        .unwrap();
        fs::write(
            root.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        fs::create_dir(root.join("src")).unwrap();
        for (path, contents) in [
            (
                "Cargo.toml",
                "[package]\nname='sample'\nversion='0.1.0'\nedition='2024'\nrust-version='1.88'\n",
            ),
            (
                "Cargo.lock",
                "version=4\n[[package]]\nname='sample'\nversion='0.1.0'\n",
            ),
            (
                "rust-toolchain.toml",
                "[toolchain]\nchannel='1.88'\ncomponents=['rustfmt','clippy']\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
        ] {
            fs::write(root.join(path), contents).unwrap();
        }
        Self(root)
    }

    fn plan(
        &self,
        config: &FactoryConfig,
    ) -> Result<AgentSourcePlan, acme::render::RenderPlanError> {
        build_agent_source_plan(config, &self.0)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn text<'a>(plan: &'a AgentSourcePlan, path: &str) -> &'a str {
    std::str::from_utf8(
        &plan
            .outputs
            .iter()
            .find(|output| output.path == path)
            .unwrap()
            .contents,
    )
    .unwrap()
}

#[test]
fn omitted_models_produce_deterministic_sources_and_only_declare_compiler_ownership() {
    let workspace = Workspace::new();
    let config = config();
    let plan = workspace.plan(&config).unwrap();
    assert_eq!(plan, workspace.plan(&config).unwrap());
    assert_eq!(plan.actionlint_minimum, semver::Version::new(1, 7, 12));
    assert_eq!(plan.outputs.len(), 3);
    for (path, expected, owner) in [
        (INTAKE, None, AgentModule::Intake),
        (BUILD, None, AgentModule::BuildCloud),
        (
            HELPER,
            Some(include_bytes!("fixtures/source-v2/scripts/check-build-approval.py").as_slice()),
            AgentModule::BuildCloud,
        ),
    ] {
        let output = plan
            .outputs
            .iter()
            .find(|output| output.path == path)
            .unwrap();
        assert_eq!(output.module, owner);
        if let Some(expected) = expected {
            assert_eq!(output.contents, expected, "{path}");
        }
        assert!(!workspace.0.join(path).exists());
    }
    assert_eq!(plan.ownership.len(), 5);
    for output in &plan.outputs {
        assert!(plan.ownership.contains(&AgentOwnedPath {
            module: output.module,
            path: output.path,
            kind: if output.path == HELPER {
                AgentPathKind::RuntimeHelper
            } else {
                AgentPathKind::WorkflowSource
            },
        }));
    }
    for (path, module) in [
        (".github/workflows/intake.lock.yml", AgentModule::Intake),
        (
            ".github/workflows/build-cloud.lock.yml",
            AgentModule::BuildCloud,
        ),
    ] {
        assert!(plan.ownership.iter().any(|entry| {
            entry.path == path
                && entry.module == module
                && entry.kind == AgentPathKind::CompilerOutput
        }));
        assert!(!plan.outputs.iter().any(|output| output.path == path));
    }
    assert_eq!(plan.runtime_tools, ["gh", "python3"]);
    assert_eq!(acme::builtin_modules().len(), 7);
    assert_eq!(build_render_plan(&config).unwrap().outputs.len(), 9);
    assert_eq!(agent_modules().len(), 4);
}

#[test]
fn enabled_review_owns_only_its_rendered_source_and_compiler_lock() {
    let workspace = Workspace::new();
    let baseline = workspace.plan(&config()).unwrap();
    let input = shared_config::with_settings(
        FACTORY,
        r#"[acme.modules.review]
enabled = true
triggers = ["on_demand"]
max_findings = 3
timeout_minutes = 7

[acme.modules.review.engine]
provider = "copilot"
inference_token_secret = "REVIEW_TOKEN"
max_ai_credits_per_run = 2000
"#,
    );
    let mut config = FactoryConfig::from_toml(&input).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    let plan = workspace.plan(&config).unwrap();

    let review_outputs: Vec<_> = plan
        .outputs
        .iter()
        .filter(|output| output.module == AgentModule::Review)
        .collect();
    assert_eq!(review_outputs.len(), 1);
    assert_eq!(review_outputs[0].path, REVIEW);
    assert!(text(&plan, REVIEW).contains("  issue_comment:\n    types: [created]\n"));
    assert!(!text(&plan, REVIEW).contains("pull_request_target:"));
    assert!(text(&plan, REVIEW).contains("timeout-minutes: 7"));
    assert!(text(&plan, REVIEW).contains("MAX_FINDINGS: \"3\""));
    assert!(text(&plan, REVIEW).contains("secrets.REVIEW_TOKEN"));
    assert!(text(&plan, REVIEW).contains("workflow_id: \"acme-review.lock.yml\""));
    assert!(!text(&plan, REVIEW).contains("@@ACME_"));
    let review_ownership: Vec<_> = plan
        .ownership
        .iter()
        .filter(|entry| entry.module == AgentModule::Review)
        .collect();
    assert_eq!(review_ownership.len(), 2);
    assert!(
        review_ownership
            .iter()
            .any(|entry| { entry.path == REVIEW && entry.kind == AgentPathKind::WorkflowSource })
    );
    assert!(review_ownership.iter().any(|entry| {
        entry.path == ".github/workflows/acme-review.lock.yml"
            && entry.kind == AgentPathKind::CompilerOutput
    }));
    assert_eq!(plan.runtime_tools, baseline.runtime_tools);
}

#[test]
fn review_only_declares_its_compiler_dependencies() {
    let workspace = Workspace::new();
    let input = shared_config::with_settings(
        FACTORY,
        r#"[acme.modules.review]
enabled = true
triggers = ["on_demand"]
max_findings = 3
timeout_minutes = 7

[acme.modules.review.engine]
provider = "copilot"
inference_token_secret = "REVIEW_TOKEN"
max_ai_credits_per_run = 2000
"#,
    );
    let mut config = FactoryConfig::from_toml(&input).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let plan = workspace.plan(&config).unwrap();
    let review = plan
        .modules
        .iter()
        .find(|module| module.name == "review")
        .unwrap();
    assert_eq!(review.dependencies["gh-aw"].to_string(), "1.4.8");
    assert_eq!(review.dependencies["actionlint"].to_string(), "1.7.12");
    assert_eq!(plan.outputs.len(), 1);
    assert_eq!(plan.outputs[0].path, REVIEW);
    assert_eq!(plan.actionlint_minimum, semver::Version::new(1, 7, 12));
}

#[test]
fn disabling_build_cloud_removes_only_its_sources_and_requirements() {
    let workspace = Workspace::new();
    let mut config = config();
    let baseline = workspace.plan(&config).unwrap();
    config.modules.build_cloud.disable();
    fs::remove_file(workspace.0.join("commit-types.json")).unwrap();
    let plan = workspace.plan(&config).unwrap();
    assert_eq!(plan.outputs.len(), 1);
    assert_eq!(plan.outputs[0].path, INTAKE);
    assert_eq!(plan.ownership.len(), 2);
    assert!(
        plan.ownership
            .iter()
            .all(|owned| owned.module == AgentModule::Intake)
    );
    assert!(plan.runtime_tools.is_empty());
    assert_eq!(text(&plan, INTAKE), text(&baseline, INTAKE));
}

#[test]
fn builder_model_only_changes_assignment_not_controller_or_detection() {
    let workspace = Workspace::new();
    let mut config = config();
    let before = workspace.plan(&config).unwrap();
    config.modules.build_cloud.as_mut().unwrap().builder_model =
        "builder-2".to_owned().try_into().unwrap();
    let after = workspace.plan(&config).unwrap();
    assert_eq!(text(&before, INTAKE), text(&after, INTAKE));
    assert_eq!(text(&before, HELPER), text(&after, HELPER));
    assert_eq!(
        text(&after, BUILD),
        text(&before, BUILD).replace("    model: gpt-6.1-sol", "    model: \"builder-2\"")
    );
}

#[test]
fn build_cloud_does_not_need_a_phantom_spec_provider() {
    let workspace = Workspace::new();
    let mut config = config();
    let plan = workspace.plan(&config).unwrap();
    assert!(
        !plan
            .modules
            .iter()
            .any(|module| module.provides.contains(&"approved-spec".to_owned()))
    );
    config.modules.ci.disable();
    assert!(workspace.plan(&config).is_err());
}

#[test]
fn model_overrides_only_change_the_requested_roles() {
    let workspace = Workspace::new();
    for intake in [false, true] {
        for controller in [false, true] {
            for detection in [false, true] {
                let mut config = config();
                if intake {
                    config
                        .modules
                        .intake
                        .as_mut()
                        .unwrap()
                        .engine
                        .controller_model =
                        controller.then(|| ModelId::try_from("controller-1".to_owned()).unwrap());
                    config
                        .modules
                        .intake
                        .as_mut()
                        .unwrap()
                        .engine
                        .detection_model =
                        detection.then(|| ModelId::try_from("detector-1".to_owned()).unwrap());
                } else {
                    config
                        .modules
                        .build_cloud
                        .as_mut()
                        .unwrap()
                        .engine
                        .controller_model =
                        controller.then(|| ModelId::try_from("controller-1".to_owned()).unwrap());
                    config
                        .modules
                        .build_cloud
                        .as_mut()
                        .unwrap()
                        .engine
                        .detection_model =
                        detection.then(|| ModelId::try_from("detector-1".to_owned()).unwrap());
                }
                let plan = workspace.plan(&config).unwrap();
                let source = text(&plan, if intake { INTAKE } else { BUILD });
                assert_eq!(source.contains("  model: \"controller-1\"\n"), controller);
                assert_eq!(source.contains("    model: \"detector-1\"\n"), detection);
                if controller && !detection {
                    assert!(source.contains(
                        "    model: ${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'detection' }}\n"
                    ));
                }
                assert!(text(&plan, BUILD).contains("    model: gpt-6.1-sol\n"));
                let other = if intake { BUILD } else { INTAKE };
                assert_eq!(
                    text(&plan, other),
                    text(&workspace.plan(&self::config()).unwrap(), other)
                );
            }
        }
    }
}

#[test]
fn selected_agents_keep_owner_ready_eligibility_and_safe_output_guards_without_variables() {
    let workspace = Workspace::new();
    let plan = workspace.plan(&config()).unwrap();
    let intake = text(&plan, INTAKE);
    let build = text(&plan, BUILD);
    for source in [intake, build] {
        assert!(!source.contains("staged:"));
        assert!(!source.contains("ACME_AGENT_WORKFLOWS_ENABLED"));
        assert!(!source.contains("ACME_CLOUD_ASSIGNMENT_ENABLED"));
        assert!(source.contains("permissions:\n  contents: read\n  issues: read\n"));
        assert!(source.contains("    max: 1\n"));
        assert!(!source.contains("write-all"));
    }
    for guard in [
        "github.event.label.name == 'ready-for-agent'",
        "github.actor == github.repository_owner",
        "github.triggering_actor == github.repository_owner",
        "if: needs.approval.outputs.approved == 'true'",
        "    required-labels: [ready-for-agent]\n",
        "    target: triggering\n",
        "persist-credentials: false",
    ] {
        assert!(build.contains(guard), "{guard}");
    }
}

#[test]
fn supported_config_values_are_rendered_not_silently_ignored() {
    let workspace = Workspace::new();
    let mut config = config();
    config.modules.intake.as_mut().unwrap().roles = vec!["maintain".to_owned(), "write".to_owned()];
    config
        .modules
        .intake
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "INTAKE_TOKEN".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "CONTROLLER_TOKEN".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .assignment_token_secret = "ASSIGNMENT_TOKEN".to_owned();
    config.modules.build_cloud.as_mut().unwrap().builder_model =
        "builder-2".to_owned().try_into().unwrap();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .engine
        .max_ai_credits_per_run = 1000;
    config
        .modules
        .intake
        .as_mut()
        .unwrap()
        .engine
        .max_ai_credits_per_run = 2000;
    let plan = workspace.plan(&config).unwrap();
    let intake = text(&plan, INTAKE);
    let build = text(&plan, BUILD);
    assert!(intake.contains("  roles: [\"maintain\",\"write\"]"));
    assert!(intake.contains("${{ secrets.INTAKE_TOKEN }}"));
    assert!(build.contains("COPILOT_GITHUB_TOKEN: ${{ secrets.CONTROLLER_TOKEN }}"));
    assert!(build.contains("github-token: ${{ secrets.ASSIGNMENT_TOKEN }}"));
    assert!(build.contains("    model: \"builder-2\""));
    assert!(build.contains("max-ai-credits: 1000"));
    assert!(intake.contains("max-ai-credits: 2000"));
}

#[test]
fn agent_sources_require_the_single_supported_compiler_version() {
    let workspace = Workspace::new();
    assert_eq!(workspace.plan(&config()).unwrap().gh_aw_version, "v1.4.8");
    for version in ["v0.93.5", "v1.4.7", "v1.4.9", "1.4.8", "latest"] {
        let input = format!(
            "{}\n[acme.toolchain.gh_aw]\nversion = {version:?}\n",
            shared_config::document(&config())
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("toolchain"), "{version}: {error}");
    }
}

#[test]
fn unsupported_inputs_and_injection_fail_explicitly() {
    let workspace = Workspace::new();
    let changes: &[fn(&mut FactoryConfig)] = &[
        |config| config.version = "HEAD".to_owned(),
        |config| config.modules.intake.as_mut().unwrap().roles.clear(),
        |config| config.modules.intake.as_mut().unwrap().roles = vec!["all".to_owned()],
        |config| {
            config.modules.intake.as_mut().unwrap().roles =
                vec!["admin]\npermissions: write-all".to_owned()];
        },
        |config| {
            config
                .modules
                .intake
                .as_mut()
                .unwrap()
                .engine
                .inference_token_secret = "TOKEN }}".to_owned();
        },
        |config| {
            config
                .modules
                .build_cloud
                .as_mut()
                .unwrap()
                .assignment_token_secret = "${{ secrets.OTHER }}".to_owned();
        },
        |config| {
            config
                .modules
                .build_cloud
                .as_mut()
                .unwrap()
                .engine
                .max_ai_credits_per_run = 0;
        },
        |config| {
            config
                .modules
                .intake
                .as_mut()
                .unwrap()
                .engine
                .max_ai_credits_per_run = 0;
        },
    ];
    for change in changes {
        let mut config = config();
        change(&mut config);
        assert!(workspace.plan(&config).is_err());
    }
}

#[test]
fn missing_invalid_and_nonregular_authored_prerequisites_fail_without_writes() {
    for path in ["AGENTS.md", "commit-types.json"] {
        for invalid in [
            None,
            Some(b"".as_slice()),
            Some(b" \n\t".as_slice()),
            Some(b"\xff".as_slice()),
        ] {
            let workspace = Workspace::new();
            fs::remove_file(workspace.0.join(path)).unwrap();
            if let Some(bytes) = invalid {
                fs::write(workspace.0.join(path), bytes).unwrap();
            }
            let error = workspace.plan(&config()).unwrap_err().to_string();
            assert!(error.contains(path), "{error}");
            assert!(error.contains("author"), "{error}");
            if let Some(bytes) = invalid {
                assert_eq!(fs::read(workspace.0.join(path)).unwrap(), bytes);
            } else {
                assert!(!workspace.0.join(path).exists());
            }
        }
        let workspace = Workspace::new();
        fs::remove_file(workspace.0.join(path)).unwrap();
        fs::create_dir(workspace.0.join(path)).unwrap();
        assert!(workspace.plan(&config()).is_err());
    }
}

#[cfg(unix)]
#[test]
fn symlinked_authored_prerequisites_are_rejected() {
    use std::os::unix::fs::symlink;
    for path in ["AGENTS.md", "commit-types.json"] {
        let workspace = Workspace::new();
        fs::rename(workspace.0.join(path), workspace.0.join("authored")).unwrap();
        symlink("authored", workspace.0.join(path)).unwrap();
        assert!(workspace.plan(&config()).is_err());
    }
}

#[test]
fn commit_types_validate_actual_definitions_and_select_a_supported_example() {
    let workspace = Workspace::new();
    for input in [
        "{}",
        "[]",
        r#"{"types":[]}"#,
        r#"{"types":{}}"#,
        r#"{"types":{"feat":null}}"#,
        r#"{"types":{"feat":{"description":1,"changelog_group":null}}}"#,
        r#"{"types":{"feat":{"description":"","changelog_group":null}}}"#,
        r#"{"types":{"bad type":{"description":"Bad","changelog_group":null}}}"#,
        r#"{"types":{"feat":{"description":"Feature","changelog_group":[]}}}"#,
    ] {
        fs::write(workspace.0.join("commit-types.json"), input).unwrap();
        assert!(workspace.plan(&config()).is_err(), "{input}");
    }
    fs::write(
        workspace.0.join("commit-types.json"),
        r#"{"types":{"improvement":{"description":"Improve","changelog_group":"Improvements"}}}"#,
    )
    .unwrap();
    assert!(
        text(&workspace.plan(&config()).unwrap(), BUILD)
            .contains("\"improvement: add module manifests\"")
    );
}

#[test]
fn disabled_modules_have_no_outputs_ownership_or_authored_requirements() {
    let workspace = Workspace::new();
    let mut config = config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    fs::remove_file(workspace.0.join("AGENTS.md")).unwrap();
    fs::remove_file(workspace.0.join("commit-types.json")).unwrap();
    let plan = workspace.plan(&config).unwrap();
    assert!(plan.outputs.is_empty());
    assert!(plan.ownership.is_empty());
    assert!(plan.runtime_tools.is_empty());
    config.modules.intake.as_mut().unwrap().enabled = true;
    assert!(workspace.plan(&config).is_err());
}

fn copy_dir(source: &std::path::Path, destination: &std::path::Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn library_config(management: &str) -> FactoryConfig {
    let mut config = config();
    if management == "generated" {
        ci_fixture::management(
            config.modules.ci.as_mut().unwrap(),
            acme::config::CiManagement::Generated,
        );
        ci_fixture::steps(
            config.modules.ci.as_mut().unwrap(),
            &[
                ("Formatting", "cargo fmt --all -- --check"),
                (
                    "Clippy",
                    "cargo clippy --locked --all-targets --all-features -- -D warnings",
                ),
                ("Tests", "cargo test --locked --all-features"),
                ("Docs", "cargo doc --locked --no-deps --all-features"),
            ],
        );
    } else {
        ci_fixture::management(
            config.modules.ci.as_mut().unwrap(),
            acme::config::CiManagement::Existing,
        );

        *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
            vec!["CI / test".into(), "CI / msrv".into()];
    }
    config
}

#[test]
fn library_agent_source_plan_requires_library_prerequisites_in_both_ci_modes() {
    for management in ["generated", "existing"] {
        let workspace = Workspace::new();
        let cfg = library_config(management);
        fs::remove_file(workspace.0.join("Cargo.toml")).unwrap();
        let error = workspace.plan(&cfg).unwrap_err().to_string();
        assert!(error.contains("Cargo.toml"), "{management}: {error}");

        copy_dir(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-library"),
            &workspace.0,
        );
        fs::remove_file(workspace.0.join("src/main.rs")).unwrap();
        let plan = workspace.plan(&cfg).unwrap();
        assert_eq!(plan.outputs.len(), 3);

        fs::write(workspace.0.join("src/main.rs"), "fn main() {}\n").unwrap();
        let mut disabled = cfg;
        disabled.modules.intake.disable();
        disabled.modules.build_cloud.disable();
        let plan = workspace.plan(&disabled).unwrap();
        assert!(plan.outputs.is_empty());
        assert!(
            !plan
                .modules
                .iter()
                .any(|module| module.name == "github-release-execution")
        );
    }
}
