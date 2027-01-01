use super::*;
use crate::agent_catalog::{
    AgentMap, AgentModule, AgentModuleDefinition, AgentOwnedPath, AgentSettings,
};
use crate::doctor::{DoctorReport, GitHubError, GitHubTransport};
use crate::render::agent_sources::build_agent_source_plan_with_modules;
use crate::render::sync::sync_repository_with_modules;
use crate::{ModuleAsset, builtin_modules};
use serde_json::{Value, json};
use std::cell::RefCell;

#[path = "agent_failure_tests.rs"]
mod agent_failure_tests;

const THIRD: AgentModule = AgentModule::new("third");
const SOURCE: &str = ".github/workflows/third.md";
const LOCK: &str = ".github/workflows/third.lock.yml";
const HELPER: &str = "scripts/third-helper.py";
const LOCK_BYTES: &[u8] =
    b"jobs:\n  agent:\n    env:\n      COPILOT_MODEL: third-controller\n  detection:\n    env:\n      COPILOT_MODEL: third-detector\n";

fn third_settings(config: &FactoryConfig) -> Option<AgentSettings<'_>> {
    // Reuse retained typed settings without adding fields to the config schema.
    config.modules.intake.as_ref().map(|intake| AgentSettings {
        extra_secrets: vec![("audit", "THIRD_AUDIT")],
        ..AgentSettings::from_engine(&intake.engine)
    })
}

fn third() -> AgentModuleDefinition {
    AgentModuleDefinition {
        module: THIRD,
        manifest_toml: "name='third'\nneeds=['ci']\nprovides=['third-check']\ngate='third-gate'\n\
            [dependencies]\ngh-aw='=1.4.8'\n\
            [map]\ninput='Revision'\noutput='Third check'\ntrigger='Manual'\n\
            [[labels]]\nname='third-label'\ncolor='abcdef'\ndescription='Third module label'\n",
        assets: &[
            ModuleAsset {
                output_path: SOURCE,
                contents: b"third workflow template",
            },
            ModuleAsset {
                output_path: HELPER,
                contents: b"third helper\n",
            },
        ],
        ownership: &[
            AgentOwnedPath {
                module: THIRD,
                path: SOURCE,
                kind: AgentPathKind::WorkflowSource,
            },
            AgentOwnedPath {
                module: THIRD,
                path: LOCK,
                kind: AgentPathKind::CompilerOutput,
            },
            AgentOwnedPath {
                module: THIRD,
                path: HELPER,
                kind: AgentPathKind::RuntimeHelper,
            },
        ],
        retired_paths: &[],
        authored_prerequisites: &["third-input"],
        runtime_tools: &["third-tool"],
        workflow_name: "third",
        display_name: |_| "Third".to_owned(),
        source_events: &[],
        map: AgentMap {
            group: "Issues",
            label: "Third",
            order: 45,
            configure: |_, _| {},
        },
        settings: third_settings,
        render_workflow: |config, _, template| {
            assert_eq!(template, b"third workflow template");
            Ok(format!("third workflow for {}\n", config.repository).into_bytes())
        },
        render_helper: crate::agent_catalog::unchanged_helper,
    }
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-agent-definition-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        for (path, contents) in [
            ("AGENTS.md", "Project instructions.\n"),
            (
                "commit-types.json",
                include_str!("../../../commit-types.json"),
            ),
            ("third-input", "Third prerequisite.\n"),
            ("mise.toml", "[tools]\n"),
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

    fn review(&self, config: &FactoryConfig, modules: &[AgentModuleDefinition]) -> PathBuf {
        let plan = build_agent_source_plan_with_modules(config, &self.0, modules).unwrap();
        let directory = self.0.join("review");
        if directory.exists() {
            fs::remove_dir_all(&directory).unwrap();
        }
        let outputs = plan
            .ownership
            .iter()
            .map(|ownership| {
                let contents = plan
                    .outputs
                    .iter()
                    .find(|output| output.path == ownership.path)
                    .map_or_else(|| LOCK_BYTES.to_vec(), |output| output.contents.clone());
                let path = directory.join(ownership.path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, &contents).unwrap();
                CompiledAgentOutput {
                    ownership: *ownership,
                    contents,
                }
            })
            .collect::<Vec<_>>();
        fs::create_dir_all(&directory).unwrap();
        let record = make_record(config, &plan, &outputs, modules).unwrap();
        fs::write(directory.join(RECORD), json(&record).unwrap()).unwrap();
        directory
    }

    fn tree(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(root: &Path, entries: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(root).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, entries);
                } else {
                    entries.insert(path.clone(), fs::read(path).unwrap());
                }
            }
        }
        let mut entries = BTreeMap::new();
        visit(&self.0, &mut entries);
        entries
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn config() -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(include_str!(
        "../../../tests/fixtures/factory-no-release.toml"
    ))
    .unwrap();
    config.version = env!("CARGO_PKG_VERSION").into();
    config
}

struct NoTools;

impl crate::external::ExternalToolRunner for NoTools {
    fn run(&self, _: &Path, _: &str, _: &[&str]) -> Result<Vec<u8>, String> {
        panic!("sync must not run tools for agent modules")
    }
}

#[derive(Default)]
struct GitHub {
    requests: RefCell<Vec<String>>,
}

impl GitHubTransport for GitHub {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        self.requests.borrow_mut().push(endpoint.into());
        if endpoint.ends_with("/actions/secrets?per_page=100") {
            Ok(vec![json!({
                "total_count": 2,
                "secrets": [{"name": "GH_PAT"}, {"name": "THIRD_AUDIT"}]
            })])
        } else if endpoint.contains("/actions/workflows/") {
            Ok(vec![json!({"state": "active"})])
        } else {
            panic!("unexpected endpoint {endpoint}")
        }
    }
}

fn doctor(
    config: &FactoryConfig,
    root: &Path,
    review: &Path,
    modules: &[AgentModuleDefinition],
) -> (DoctorReport, GitHub) {
    let mut report = DoctorReport {
        checks: Vec::new(),
        unverified: Vec::new(),
    };
    let github = GitHub::default();
    crate::doctor::agents::check_local_with_modules(
        config,
        root,
        Some(review),
        &mut report,
        modules,
    );
    crate::doctor::agents::check_remote_with_modules(
        config,
        &github,
        "repos/owner/project",
        &mut report,
        modules,
    );
    (report, github)
}

#[test]
fn third_module_plans_ordered_sources_ownership_and_tools_without_writes() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let before = workspace.tree();
    let plan = build_agent_source_plan_with_modules(&config, &workspace.0, &modules).unwrap();
    assert_eq!(workspace.tree(), before);
    assert!(plan.modules.iter().any(|module| module.name == "third"));
    assert!(plan.runtime_tools.contains(&"third-tool"));
    assert_eq!(
        plan.ownership
            .iter()
            .filter(|entry| entry.module == THIRD)
            .count(),
        3
    );
    assert_eq!(
        plan.outputs
            .iter()
            .find(|output| output.path == SOURCE)
            .unwrap()
            .contents,
        b"third workflow for tylerbutler/acme\n",
    );
    let ci = plan
        .modules
        .iter()
        .position(|module| module.name == "ci")
        .unwrap();
    let third = plan
        .modules
        .iter()
        .position(|module| module.name == "third")
        .unwrap();
    assert!(ci < third);
}

#[test]
fn third_module_uses_shared_planning_validation_sync_and_doctor() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let review = workspace.review(&config, &modules);
    let validated =
        validate_compiled_inputs_with_modules(&config, &workspace.0, &review, &modules).unwrap();
    assert_eq!(validated.outputs.len(), 8);
    let before = workspace.tree();
    let preview = sync_repository_with_modules(
        &config,
        &workspace.0,
        true,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    assert!(preview.creates.contains(&LOCK.to_owned()));
    assert_eq!(workspace.tree(), before);
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    let after = workspace.tree();
    for check in [true, false] {
        assert!(
            sync_repository_with_modules(
                &config,
                &workspace.0,
                check,
                Some(&review),
                &NoTools,
                &modules,
            )
            .unwrap()
            .is_clean()
        );
        assert_eq!(workspace.tree(), after);
    }
    let record: Value =
        serde_json::from_slice(&fs::read(workspace.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    for output in validated
        .outputs
        .iter()
        .filter(|output| output.ownership.module == THIRD)
    {
        assert!(record["entries"].as_array().unwrap().iter().any(|entry| {
            entry["module"] == "third"
                && entry["path"] == output.ownership.path
                && entry["sha256"] == hash(&output.contents)
        }));
    }
    assert!(
        fs::read_to_string(workspace.0.join(".github/labels.yml"))
            .unwrap()
            .contains("third-label")
    );
    let (report, github) = doctor(&config, &workspace.0, &review, &modules);
    assert!(report.is_success(), "{report}");
    for id in [
        "local.agent.asset._github_workflows_third_lock_yml",
        "agent.models.third.controller.runtime-selection",
        "github.agent.third.workflow-state",
        "github.agent.secret.third.inference",
        "github.agent.secret.third.audit",
    ] {
        assert!(
            report.checks.iter().any(|check| check.id == id),
            "{id}: {report}"
        );
    }
    assert!(
        github
            .requests
            .borrow()
            .iter()
            .any(|path| path.ends_with("/third.lock.yml"))
    );
    assert_eq!(workspace.tree(), after);
}

#[test]
fn third_module_owned_drift_fails_without_writes() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let review = workspace.review(&config, &modules);
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    fs::write(workspace.0.join(LOCK), b"local drift\n").unwrap();
    let (report, _) = doctor(&config, &workspace.0, &review, &modules);
    assert!(!report.is_success());
    let drifted = workspace.tree();
    assert!(
        sync_repository_with_modules(
            &config,
            &workspace.0,
            false,
            Some(&review),
            &NoTools,
            &modules,
        )
        .unwrap_err()
        .to_string()
        .contains("modified owned file")
    );
    assert_eq!(workspace.tree(), drifted);
}

#[test]
fn third_module_works_when_all_production_agents_are_disabled() {
    let workspace = Workspace::new();
    let mut config = config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let before = workspace.tree();
    let error =
        sync_repository_with_modules(&config, &workspace.0, false, None, &NoTools, &modules)
            .unwrap_err();
    assert!(error.to_string().contains("--compiled-inputs"));
    assert_eq!(workspace.tree(), before);
    let review = workspace.review(&config, &modules);
    assert_eq!(
        validate_compiled_inputs_with_modules(&config, &workspace.0, &review, &modules)
            .unwrap()
            .outputs
            .len(),
        3
    );
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    let (report, github) = doctor(&config, &workspace.0, &review, &modules);
    assert!(report.is_success(), "{report}");
    assert_eq!(github.requests.borrow().len(), 2);
    assert!(
        !report
            .checks
            .iter()
            .any(|check| { check.id.contains("intake") || check.id.contains("build-cloud") })
    );
}

#[test]
fn third_module_removal_cleans_only_owned_outputs() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let review = workspace.review(&config, &modules);
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    let intake = fs::read(workspace.0.join(".github/workflows/intake.md")).unwrap();
    modules.last_mut().unwrap().settings = |_| None;
    let review = workspace.review(&config, &modules);
    let report = sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        &modules,
    )
    .unwrap();
    assert_eq!(report.removals.len(), 3);
    for path in [SOURCE, LOCK, HELPER] {
        assert!(!workspace.0.join(path).exists());
    }
    assert!(workspace.0.join("third-input").exists());
    assert_eq!(
        fs::read(workspace.0.join(".github/workflows/intake.md")).unwrap(),
        intake
    );
    assert!(
        doctor(&config, &workspace.0, &review, &modules)
            .0
            .is_success()
    );
}

#[test]
fn third_module_rejects_stale_review_and_missing_prerequisites_without_writes() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let review = workspace.review(&config, &modules);
    fs::write(review.join(LOCK), b"edited reviewed lock\n").unwrap();
    let before = workspace.tree();
    assert!(
        validate_compiled_inputs_with_modules(&config, &workspace.0, &review, &modules).is_err()
    );
    assert!(
        sync_repository_with_modules(
            &config,
            &workspace.0,
            false,
            Some(&review),
            &NoTools,
            &modules,
        )
        .is_err()
    );
    assert_eq!(workspace.tree(), before);
    fs::remove_file(workspace.0.join("third-input")).unwrap();
    let before = workspace.tree();
    assert!(
        build_agent_source_plan_with_modules(&config, &workspace.0, &modules)
            .unwrap_err()
            .to_string()
            .contains("third-input")
    );
    assert!(
        !doctor(&config, &workspace.0, &review, &modules)
            .0
            .is_success()
    );
    assert_eq!(workspace.tree(), before);
}

#[test]
fn duplicate_module_names_and_conflicting_paths_fail_before_writes() {
    let workspace = Workspace::new();
    let config = config();
    let mut modules = agent_modules().to_vec();
    modules.push(third());
    let mut duplicates = modules.clone();
    duplicates.push(third());
    let mut cases = vec![duplicates];
    for path in [
        ".github/workflows/intake.lock.yml",
        ".github/workflows/INTAKE.md",
        ".github/workflows",
        ".github/workflows/ci.yml",
        "factory/managed-files.json",
        "../escape",
    ] {
        let mut conflicting = modules.clone();
        let mut ownership = third().ownership.to_vec();
        ownership[1].path = path;
        conflicting.last_mut().unwrap().ownership = Box::leak(ownership.into_boxed_slice());
        cases.push(conflicting);
    }
    for path in [
        "AGENTS.md",
        "agents.md",
        "AGENTS.md/child",
        "commit-types.json",
        "third-input",
    ] {
        let mut conflicting = modules.clone();
        let module = conflicting.last_mut().unwrap();
        let mut ownership = module.ownership.to_vec();
        ownership[2].path = path;
        module.ownership = Box::leak(ownership.into_boxed_slice());
        let mut assets = module.assets.to_vec();
        assets[1].output_path = path;
        assets[1].contents = b"Project instructions.\n";
        module.assets = Box::leak(assets.into_boxed_slice());
        cases.push(conflicting);
        let mut conflicting = modules.clone();
        conflicting.last_mut().unwrap().retired_paths = Box::leak(vec![path].into_boxed_slice());
        cases.push(conflicting);
    }
    for modules in cases {
        let before = workspace.tree();
        assert!(crate::agent_catalog::validate(&modules, builtin_modules()).is_err());
        assert!(build_agent_source_plan_with_modules(&config, &workspace.0, &modules).is_err());
        assert!(
            sync_repository_with_modules(&config, &workspace.0, false, None, &NoTools, &modules,)
                .is_err()
        );
        assert_eq!(workspace.tree(), before);
    }
}
