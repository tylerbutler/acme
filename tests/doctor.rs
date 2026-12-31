use acme::config::{self as config_types, CiManagement};
use acme::{
    FactoryConfig, GitHubError, GitHubMethod, GitHubTransport, builtin_modules,
    checkout_repository, run_doctor, run_doctor_fix, run_doctor_fix_with_compiled_inputs,
    run_doctor_with_compiled_inputs,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/ci.rs"]
mod ci_fixture;
#[path = "support/config_document.rs"]
mod config_document;
#[path = "support/native_project.rs"]
mod native_project;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const REPOSITORY: &str = "repos/tylerbutler/acme";
const LABELS: &str = "repos/tylerbutler/acme/labels?per_page=100";
const RULESETS: &str = "repos/tylerbutler/acme/rulesets?per_page=100";
const RULESET: &str = "repos/tylerbutler/acme/rulesets/7";
const ACTIONS: &str = "repos/tylerbutler/acme/actions/permissions/workflow";
const VARIABLES: &str = "repos/tylerbutler/acme/actions/variables?per_page=100";
const INTAKE_STATE: &str = "repos/tylerbutler/acme/actions/workflows/intake.lock.yml";
const BUILD_STATE: &str = "repos/tylerbutler/acme/actions/workflows/build-cloud.lock.yml";
const WORKFLOW_GATE: &str = "ACME_AGENT_WORKFLOWS_ENABLED";
const ASSIGNMENT_GATE: &str = "ACME_CLOUD_ASSIGNMENT_ENABLED";
const ISSUE_STATE: &str = "repos/tylerbutler/acme/actions/workflows/issue-management.lock.yml";
const SECRETS: &str = "repos/tylerbutler/acme/actions/secrets?per_page=100";
const CONTROLLER_SELECTION: &str =
    "${{ vars.GH_AW_MODEL_AGENT_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}";
const DETECTION_SELECTION: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'detection' }}";
const DETECTION_FALLBACK: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}";

#[path = "support/shared_config.rs"]
pub mod shared_config;

#[test]
fn doctor_fix_rejects_existing_cli_before_github_reads() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("unsupported config must fail before GitHub reads");
        }
    }
    let mut config = agent_config();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);

    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let report = run_doctor_fix(&config, &AgentFixture::new(&config).root, &NoGitHub, None);
    assert!(!report.is_success());
    assert!(!check(&report, "repair.plan").passed);
}

#[test]
fn generated_gleam_ci_requires_native_inputs_before_github_reads() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("unsupported config must fail before GitHub reads");
        }
    }
    let mut config = agent_config();
    ci_fixture::implementation(
        config.modules.ci.as_mut().unwrap(),
        acme::config::CiImplementation::Gleam,
    );
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &NoGitHub);
    assert!(!report.is_success());
    assert!(
        check(&report, "local.ci.prerequisites")
            .observed
            .to_lowercase()
            .contains("gleam")
    );
}

#[test]
fn invalid_programmatic_github_settings_fail_before_local_or_remote_checks() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("invalid config must fail before GitHub reads");
        }
    }

    let mut config = with_github_settings("[acme.github]");
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);
    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec![acme::config::RequiredCheck::Detailed(
            acme::config::RequiredStatusCheckConfig {
                context: " CI ".into(),
                integration_id: None,
            },
        )];

    let report = run_doctor(&config, &AgentFixture::new(&config).root, &NoGitHub);
    assert!(!report.is_success());
    assert!(!check(&report, "local.config").passed);
    assert_eq!(report.checks.len(), 1);
}

#[test]
fn existing_cli_doctor_checks_selected_assets_and_reports_ci_as_unverified() {
    let mut config = agent_config();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);
    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec!["Authored CI / test".into()];
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let root = temporary_root();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::write(root.join(".github/workflows/ci.yml"), "authored bytes\n").unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["Authored CI / test"])],
    );

    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(check(&report, "local.cli.prerequisites").passed);
    assert!(check(&report, "local.asset._github_rulesets_main_json").passed);
    assert!(
        report
            .to_string()
            .contains("UNVERIFIED unverified.ci.existing-workflow:")
    );
    assert!(
        report
            .to_string()
            .contains("UNVERIFIED unverified.ci.existing-execution:")
    );
    assert!(!report.checks.iter().any(|check| {
        check.id.starts_with("local.ci.")
            || check.id == "local.asset._github_workflows_ci_yml"
            || check.id == "local.asset._github_actions_setup_rust_action_yml"
    }));
    assert!(check(&report, "github.ruleset.required-ci").passed);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn existing_cli_doctor_supports_configured_github_settings() {
    let mut config = with_github_settings(
        r#"[acme.github.repository]
has_projects = true

[acme.github.ruleset]
name = "protected-main"
required_linear_history = true"#,
    );
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);

    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec!["Authored CI / test".into()];
    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec![acme::config::RequiredCheck::Detailed(
            acme::config::RequiredStatusCheckConfig {
                context: "Authored CI / test".into(),
                integration_id: None,
            },
        )];
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let root = temporary_root();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();

    let mut github = FakeGitHub::matching();
    github.responses.get_mut(REPOSITORY).unwrap()[0]["has_projects"] = json!(true);
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 7, "name": "protected-main"}])],
    );
    let mut ruleset = ruleset_with_checks(&["Authored CI / test"]);
    ruleset["name"] = json!("protected-main");
    ruleset["rules"]
        .as_array_mut()
        .unwrap()
        .insert(2, json!({"type": "required_linear_history"}));
    for rule in ruleset["rules"].as_array_mut().unwrap() {
        if rule["type"] == "required_status_checks" {
            rule["parameters"]["required_status_checks"] =
                json!([{"context": "Authored CI / test"}]);
        }
    }
    github.responses.insert(RULESET.to_owned(), vec![ruleset]);

    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(check(&report, "local.asset._github_rulesets_main_json").passed);
    assert!(check(&report, "github.repository.has_projects").passed);
    assert!(check(&report, "github.ruleset.unique-name").passed);
    assert!(check(&report, "github.ruleset.rule-types").passed);
    assert!(
        check(&report, "github.ruleset.rule-types")
            .expected
            .contains("required_linear_history")
    );
    assert!(check(&report, "github.ruleset.required-ci").passed);
    assert!(
        report
            .unverified
            .iter()
            .any(|entry| entry.id == "unverified.ci.existing-workflow")
    );
    assert!(
        report
            .unverified
            .iter()
            .any(|entry| entry.id == "unverified.ruleset.check-integrations")
    );
    assert!(
        report
            .unverified
            .iter()
            .any(|entry| entry.id == "unverified.ruleset.unsupported-parameters")
    );
    fs::remove_dir_all(root).unwrap();
}

fn copy_dir(source: &Path, destination: &Path) {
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

fn library_config(management: acme::config::CiManagement, with_agents: bool) -> FactoryConfig {
    let mut config = agent_config();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), management);
    if management == CiManagement::Generated {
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
        *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
            vec!["CI / test".into(), "CI / msrv".into()];
    }
    if !with_agents {
        config.modules.intake.disable();
        config.modules.build_cloud.disable();
        config.modules.issue_forms = acme::config::Module::Absent;
        config.github = None;
    }
    config
}

fn independent_config(labels: bool, forms: bool) -> FactoryConfig {
    use acme::config::{CiManagement, IssueFormsModuleConfig};

    let mut config = library_config(CiManagement::Existing, false);
    config.modules.ci.disable();
    config.modules.merge.disable();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);
    config.modules.issue_management = if labels {
        serde_json::from_value(json!({"enabled": true, "report_issue": 42})).unwrap()
    } else {
        acme::config::Module::Absent
    };
    config.modules.issue_forms = if forms {
        IssueFormsModuleConfig {
            enabled: true,
            blank_issues_enabled: None,
        }
        .into()
    } else {
        acme::config::Module::Absent
    };
    config.github = None;
    config
}

#[test]
fn spec_issues_doctor_reports_drift_without_writes() {
    let mut config = independent_config(false, false);
    config.modules.spec_issues = serde_json::from_value(json!({"enabled": true})).unwrap();
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();
    let github = FakeGitHub::matching();
    let clean = run_doctor(&config, &root, &github);
    assert!(clean.is_success(), "{clean}");
    assert!(!github.calls.borrow().iter().any(|call| call == SECRETS));
    for path in [
        ".github/acme/spec-issues.py",
        ".github/workflows/acme-spec-issues.yml",
    ] {
        let approved = fs::read(root.join(path)).unwrap();
        fs::write(root.join(path), "edited").unwrap();
        let drift = run_doctor(&config, &root, &github);
        assert!(!drift.is_success(), "{path}: {drift}");
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "edited");
        fs::write(root.join(path), approved).unwrap();
    }
    let fix = run_doctor_fix(&config, &root, &github, None);
    assert!(fix.to_string().contains("spec_issues"), "{fix}");
    assert!(github.writes.borrow().is_empty());
    fs::remove_dir_all(root).unwrap();
}

/// Return reviewed inputs for a config that enables issue management.
fn issue_review(
    fixture: &compiled_fixture::ReviewFixture,
    config: &FactoryConfig,
    root: &Path,
) -> PathBuf {
    fs::write(root.join("AGENTS.md"), "Project instructions.\n").unwrap();
    fs::write(root.join("reviewed.toml"), shared_config::document(config)).unwrap();
    fixture.refresh(root, Path::new("reviewed.toml")).unwrap()
}

fn issue_github() -> FakeGitHub {
    let mut github = FakeGitHub::matching();
    github
        .responses
        .insert(ISSUE_STATE.to_owned(), vec![json!({"state": "active"})]);
    github.responses.insert(
        SECRETS.to_owned(),
        vec![json!({"total_count": 1, "secrets": [{"name": "ACME_ISSUE_COPILOT_TOKEN"}]})],
    );
    github
}

#[test]
fn issue_management_doctor_reports_the_fixed_model_and_an_inactive_workflow() {
    let config = independent_config(true, false);
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    let fixture = compiled_fixture::ReviewFixture::new();
    let review = issue_review(&fixture, &config, &root);
    let mut github = issue_github();
    github.responses.insert(
        ISSUE_STATE.to_owned(),
        vec![json!({"state": "disabled_manually"})],
    );
    let report = run_doctor_with_compiled_inputs(&config, &root, &github, Some(&review));
    fs::remove_dir_all(root).unwrap();
    assert!(!check(&report, "github.agent.issue-management.workflow-state").passed);
    for role in ["controller", "detection"] {
        for source in ["configured", "runtime-selection"] {
            assert_eq!(
                check(
                    &report,
                    &format!("agent.models.issue-management.{role}.{source}")
                )
                .observed,
                "gpt-6-luna"
            );
        }
    }
}

#[test]
fn issue_management_doctor_compares_rendered_repository_settings() {
    let config = independent_config(false, false);
    let input = format!(
        "{}\n[acme.modules.issue_management]\nenabled = true\nreport_issue = 42\n",
        shared_config::document(&config)
    );
    let config = FactoryConfig::from_toml(&input).unwrap();
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    let fixture = compiled_fixture::ReviewFixture::new();
    let review = issue_review(&fixture, &config, &root);
    acme::render::sync_repository_with_compiled_inputs(&config, &root, false, Some(&review))
        .unwrap();
    let github = issue_github();
    let doctor = || run_doctor_with_compiled_inputs(&config, &root, &github, Some(&review));
    let clean = doctor();
    assert!(clean.is_success(), "{clean}");
    fs::write(
        root.join(".github/acme/issue_management/settings.json"),
        "{}",
    )
    .unwrap();
    let drift = doctor();
    assert!(
        !drift.is_success() && drift.to_string().contains("settings"),
        "{drift}"
    );
    assert!(github.writes.borrow().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn issue_management_doctor_checks_the_selected_secret_name() {
    const ID: &str = "github.agent.secret.issue-management.inference";
    let mut config = independent_config(true, false);
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    for (secret, name) in [
        (None, "ACME_ISSUE_COPILOT_TOKEN"),
        (Some("team_token"), "team_token"),
    ] {
        config
            .modules
            .issue_management
            .as_mut()
            .unwrap()
            .inference_token_secret = secret.map(str::to_owned);
        let mut github = issue_github();
        for (listed, passed) in [(name.to_ascii_uppercase(), true), ("OTHER".into(), false)] {
            github.responses.insert(
                SECRETS.to_owned(),
                vec![json!({"total_count": 1, "secrets": [
                    {"name": listed, "value": "unknown-secret-value"}
                ]})],
            );
            let report = run_doctor(&config, &root, &github);
            let result = check(&report, ID);
            assert_eq!(result.passed, passed, "{report}");
            assert!(result.expected.contains(name), "{report}");
            assert!(!report.to_string().contains("unknown-secret-value"));
        }

        github.responses.remove(SECRETS);
        let report = run_doctor(&config, &root, &github);
        assert!(!report.checks.iter().any(|item| item.id == ID), "{report}");
        assert!(
            report
                .unverified
                .iter()
                .any(|item| item.id == "github.agent.secret-names"),
            "{report}"
        );
        assert!(github.writes.borrow().is_empty());
    }

    config.modules.issue_management.disable();
    let github = issue_github();
    let report = run_doctor(&config, &root, &github);
    assert!(!report.to_string().contains("issue-management"));
    assert!(!github.calls.borrow().iter().any(|call| call == SECRETS));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn independent_modules_check_only_selected_assets_and_global_settings() {
    use acme::config::{CiImplementation, CiManagement};
    use acme::render::{init_repository, sync_repository_with_compiled_inputs};

    for language in ["gleam", "rust"] {
        for management in [CiManagement::Existing, CiManagement::Generated] {
            for (labels, forms) in [(true, false), (false, true), (true, true)] {
                let mut config = independent_config(labels, forms);
                ci_fixture::management(config.modules.ci.as_mut().unwrap(), management);
                if management == CiManagement::Generated {
                    ci_fixture::implementation(
                        config.modules.ci.as_mut().unwrap(),
                        if language == "rust" {
                            CiImplementation::Rust
                        } else {
                            CiImplementation::Gleam
                        },
                    );
                }
                let root = temporary_root();
                fs::create_dir(&root).unwrap();
                fs::write(root.join("approved.toml"), shared_config::document(&config)).unwrap();
                // The init command does not accept agent modules.
                if !labels {
                    init_repository(&root, Path::new("approved.toml")).unwrap();
                }
                let fixture = compiled_fixture::ReviewFixture::new();
                let review = labels.then(|| issue_review(&fixture, &config, &root));
                let sync = |check| {
                    sync_repository_with_compiled_inputs(&config, &root, check, review.as_deref())
                        .unwrap()
                };
                let first = sync(false);
                assert!(labels || first.is_clean());
                assert!(sync(true).is_clean());

                let github = issue_github();
                let report =
                    run_doctor_with_compiled_inputs(&config, &root, &github, review.as_deref());
                fs::remove_dir_all(root).unwrap();
                assert!(
                    report.is_success(),
                    "{language} {management:?} {labels} {forms}: {report}"
                );
                assert!(report.unverified.is_empty(), "{report}");
                assert!(
                    !report
                        .checks
                        .iter()
                        .any(|c| c.id.contains(".ci.") || c.id.ends_with(".prerequisites")),
                    "{report}"
                );
                let mut expected = vec![REPOSITORY, ACTIONS];
                if labels || forms {
                    expected.push(LABELS);
                }
                if labels {
                    expected.push(SECRETS);
                    expected.push(ISSUE_STATE);
                }
                expected.sort_unstable();
                github.calls.borrow_mut().sort_unstable();
                assert_eq!(*github.calls.borrow(), expected);
                assert!(github.writes.borrow().is_empty());
            }
        }
    }
}

#[test]
fn independent_modules_reject_missing_files_and_remote_label_drift() {
    let config = independent_config(true, true);
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    let mut github = FakeGitHub::matching();
    github.responses.insert(LABELS.to_owned(), vec![json!([])]);
    let report = run_doctor(&config, &root, &github);
    fs::remove_dir_all(root).unwrap();
    for id in [
        "local.asset._github_labels_yml",
        "local.asset._github_issue_template_bug_yml",
        "github.label.needs_spec",
    ] {
        assert!(!check(&report, id).passed, "{report}");
    }
}

fn ruleset_with_checks(contexts: &[&str]) -> Value {
    let mut ruleset: Value = serde_json::from_str(include_str!(
        "fixtures/source-v2/.github/rulesets/main.json"
    ))
    .unwrap();
    for rule in ruleset["rules"].as_array_mut().unwrap() {
        if rule["type"] == "required_status_checks" {
            rule["parameters"]["required_status_checks"] = Value::Array(
                contexts
                    .iter()
                    .map(|context| {
                        if *context == "CI" {
                            json!({"context": context, "integration_id": 15368})
                        } else {
                            json!({"context": context})
                        }
                    })
                    .collect(),
            );
        }
    }
    ruleset
}

#[test]
fn library_generated_doctor_checks_prerequisites_planned_assets_and_remote_settings() {
    let config = library_config(CiManagement::Generated, false);
    let root = temporary_root();
    copy_dir(&Path::new(ROOT).join("tests/fixtures/rust-library"), &root);
    let approved = shared_config::with_foreign(&shared_config::document(&config));
    fs::write(root.join("approved.toml"), &approved).unwrap();
    let loaded = FactoryConfig::load(root.join("approved.toml")).unwrap();
    assert_eq!(loaded, config);
    let config = loaded;
    acme::render::sync_repository(&config, &root, false).unwrap();

    let github = FakeGitHub::matching();
    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(report.unverified.is_empty());
    assert!(check(&report, "local.library.prerequisites").passed);
    assert!(check(&report, "local.asset._github_workflows_ci_yml").passed);
    assert!(check(&report, "local.asset._github_actions_setup_rust_action_yml").passed);
    assert!(check(&report, "local.asset._github_rulesets_main_json").passed);
    assert!(check(&report, "local.ci.required-checks").passed);
    assert!(check(&report, "local.asset._github_workflows_ci_yml").passed);
    assert!(check(&report, "local.ci.action-pins").passed);
    assert!(
        !report
            .checks
            .iter()
            .any(|c| c.id.starts_with("local.issue-form"))
    );
    assert!(check(&report, "github.label.needs_human_review").passed);
    assert!(github.calls.borrow().iter().any(|call| call == LABELS));

    // Local CI drift fails the planned asset check.
    let ci_path = root.join(".github/workflows/ci.yml");
    let original_ci = fs::read_to_string(&ci_path).unwrap();
    fs::write(&ci_path, original_ci.replace("\"1.89\"", "\"1.85\"")).unwrap();
    let drift = run_doctor(&config, &root, &github);
    assert!(!check(&drift, "local.asset._github_workflows_ci_yml").passed);
    fs::write(&ci_path, original_ci).unwrap();

    // Mixed targets keep the approved native CI settings.
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    let failed = run_doctor(&config, &root, &github);
    assert!(failed.is_success(), "{failed}");
    assert!(check(&failed, "local.asset._github_workflows_ci_yml").passed);

    assert_eq!(
        fs::read(root.join("approved.toml")).unwrap(),
        approved.as_bytes()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn library_existing_doctor_checks_ruleset_contexts_skips_authored_ci_and_reports_unverified() {
    let config = library_config(CiManagement::Existing, false);
    let root = temporary_root();
    copy_dir(&Path::new(ROOT).join("tests/fixtures/rust-library"), &root);
    let approved = shared_config::with_foreign(&shared_config::document(&config));
    fs::write(root.join("approved.toml"), &approved).unwrap();
    let loaded = FactoryConfig::load(root.join("approved.toml")).unwrap();
    assert_eq!(loaded, config);
    let config = loaded;
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::write(
        root.join(".github/workflows/ci.yml"),
        "name: Unrelated\njobs:\n  x:\n    steps:\n      - uses: actions/checkout@v4\n",
    )
    .unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();

    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["CI / test", "CI / msrv"])],
    );
    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(!report.unverified.is_empty());
    let rendered = report.to_string();
    assert!(rendered.contains("UNVERIFIED unverified.ci.existing-workflow:"));
    assert!(rendered.contains("UNVERIFIED unverified.ci.existing-execution:"));
    assert!(!report.checks.iter().any(|c| {
        c.id.starts_with("local.ci.")
            || c.id == "local.asset._github_workflows_ci_yml"
            || c.id == "local.asset._github_actions_setup_rust_action_yml"
    }));
    assert!(check(&report, "github.ruleset.required-ci").passed);

    // Absent authored CI workflow still passes without requiring generated CI.
    fs::remove_file(root.join(".github/workflows/ci.yml")).unwrap();
    let absent_ci = run_doctor(&config, &root, &github);
    assert!(absent_ci.is_success(), "{absent_ci}");
    assert!(!absent_ci.unverified.is_empty());

    // Missing required context in GitHub ruleset fails github.ruleset.required-ci.
    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["CI / test"])],
    );
    let missing_context = run_doctor(&config, &root, &github);
    assert!(!check(&missing_context, "github.ruleset.required-ci").passed);

    assert_eq!(
        fs::read(root.join("approved.toml")).unwrap(),
        approved.as_bytes()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gleam_doctor_checks_root_and_reports_only_semantic_uncertainty() {
    let config = library_config(CiManagement::Existing, false);
    let root = temporary_root();
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::write(root.join(".github/workflows/ci.yml"), "").unwrap();
    fs::write(root.join("gleam.toml"), "").unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["CI / test", "CI / msrv"])],
    );
    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(
        report
            .to_string()
            .contains("UNVERIFIED unverified.ci.existing-workflow:")
    );
    assert!(
        report
            .to_string()
            .contains("UNVERIFIED unverified.ci.existing-execution:")
    );
    assert!(!report.to_string().contains("workflow existence"));
    assert!(!report.checks.iter().any(|check| {
        check.id.starts_with("local.ci.")
            || check.id == "local.asset._github_workflows_ci_yml"
            || check.id == "local.asset._github_actions_setup_rust_action_yml"
    }));
    assert!(check(&report, "github.ruleset.required-ci").passed);

    fs::remove_file(root.join("gleam.toml")).unwrap();
    let missing_manifest = run_doctor(&config, &root, &github);
    assert!(!check(&missing_manifest, "local.ci.prerequisites").passed);
    fs::write(root.join("gleam.toml"), "").unwrap();
    fs::remove_file(root.join(".github/workflows/ci.yml")).unwrap();
    let missing_workflow = run_doctor(&config, &root, &github);
    assert!(!check(&missing_workflow, "local.ci.prerequisites").passed);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../../gleam.toml", root.join(".github/workflows/ci.yml")).unwrap();
        assert!(
            !check(
                &run_doctor(&config, &root, &github),
                "local.ci.prerequisites"
            )
            .passed
        );
        fs::remove_file(root.join(".github/workflows/ci.yml")).unwrap();
        fs::create_dir(root.join(".github/workflows/ci.yml")).unwrap();
        assert!(
            !check(
                &run_doctor(&config, &root, &github),
                "local.ci.prerequisites"
            )
            .passed
        );
        fs::create_dir_all(root.join("alternate/.github/workflows")).unwrap();
        fs::write(root.join("alternate/.github/workflows/ci.yml"), "").unwrap();
        fs::remove_dir_all(root.join(".github/workflows")).unwrap();
        symlink(
            "../alternate/.github/workflows",
            root.join(".github/workflows"),
        )
        .unwrap();
        assert!(
            !check(
                &run_doctor(&config, &root, &github),
                "local.ci.prerequisites"
            )
            .passed
        );
        fs::remove_file(root.join(".github/workflows")).unwrap();
        fs::create_dir_all(root.join(".github/workflows")).unwrap();
    }
    fs::write(root.join(".github/workflows/ci.yml"), "").unwrap();

    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["CI / test"])],
    );
    assert!(
        !check(
            &run_doctor(&config, &root, &github),
            "github.ruleset.required-ci"
        )
        .passed
    );
    github.error = Some(GitHubError::ApiFailure);
    assert!(!run_doctor(&config, &root, &github).is_success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gleam_doctor_fix_rejects_before_github_even_with_missing_inputs() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("unexpected GitHub read")
        }
        fn write(&self, _: GitHubMethod, _: &str, _: &Value) -> Result<(), GitHubError> {
            panic!("unexpected GitHub write")
        }
    }
    let config = library_config(CiManagement::Existing, false);
    let root = temporary_root();
    fs::create_dir(&root).unwrap();
    let report = run_doctor_fix(&config, &root, &NoGitHub, None);
    assert!(!report.is_success());
    assert!(report.to_string().contains("read-only acme doctor"));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn library_doctor_with_enabled_agents_checks_m5_compiled_inputs_and_labels() {
    let config = library_config(CiManagement::Existing, true);
    let root = temporary_root();
    copy_dir(&Path::new(ROOT).join("tests/fixtures/rust-library"), &root);
    fs::copy(Path::new(ROOT).join("AGENTS.md"), root.join("AGENTS.md")).unwrap();
    fs::copy(
        Path::new(ROOT).join("commit-types.json"),
        root.join("commit-types.json"),
    )
    .unwrap();
    fs::create_dir_all(root.join("factory")).unwrap();
    fs::write(
        root.join("factory/factory.toml"),
        shared_config::document(&config),
    )
    .unwrap();
    let review = compiled_fixture::ReviewFixture::new();
    let compiled = review
        .refresh(&root, Path::new("factory/factory.toml"))
        .unwrap();
    acme::render::sync_repository_with_compiled_inputs(&config, &root, false, Some(&compiled))
        .unwrap();

    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESET.to_owned(),
        vec![ruleset_with_checks(&["CI / test", "CI / msrv"])],
    );
    let report = run_doctor_with_compiled_inputs(&config, &root, &github, Some(&compiled));
    assert!(report.is_success(), "{report}");
    assert!(!report.unverified.is_empty());
    assert!(check(&report, "local.agent.compiled-inputs").passed);
    assert!(check(&report, "github.label.needs_spec").passed);
    assert!(check(&report, "local.issue-forms.inventory").passed);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn library_doctor_fix_is_rejected_before_any_github_reads_or_writes() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("doctor --fix must reject library preset before GitHub reads");
        }
        fn write(&self, _: GitHubMethod, _: &str, _: &Value) -> Result<(), GitHubError> {
            panic!("doctor --fix must reject library preset before GitHub writes");
        }
    }
    for mode in [CiManagement::Generated, CiManagement::Existing] {
        let config = library_config(mode, false);
        let root = temporary_root();
        copy_dir(&Path::new(ROOT).join("tests/fixtures/rust-library"), &root);
        let report = run_doctor_fix(&config, &root, &NoGitHub, None);
        assert!(!report.is_success());
        assert!(!check(&report, "repair.plan").passed);
        fs::remove_dir_all(root).unwrap();
    }
}

#[path = "support/compiled_fixture.rs"]
mod compiled_fixture;

fn agent_config() -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(FACTORY).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config
}

fn with_github_settings(settings: &str) -> FactoryConfig {
    let mut base: toml::Value = toml::from_str(FACTORY).unwrap();
    let options: toml::Value = toml::from_str(settings).unwrap();
    if options
        .get("acme")
        .and_then(|acme| acme.get("modules"))
        .and_then(|modules| modules.get("ci"))
        .and_then(|ci| ci.get("management"))
        .and_then(toml::Value::as_str)
        == Some("existing")
    {
        config_document::existing(&mut base["acme"]["modules"]["ci"], vec!["CI"].into());
    }
    let input = shared_config::with_settings(&toml::to_string(&base).unwrap(), settings);
    let mut config = FactoryConfig::from_toml(&input).expect("GitHub settings should parse");
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config
}

struct AgentFixture {
    root: PathBuf,
    review: compiled_fixture::ReviewFixture,
}

impl AgentFixture {
    fn new(config: &FactoryConfig) -> Self {
        let root = temporary_root();
        copy_assets(&root);
        write_factory_resources(config, &root);
        fs::copy(Path::new(ROOT).join("AGENTS.md"), root.join("AGENTS.md")).unwrap();
        fs::copy(
            Path::new(ROOT).join("commit-types.json"),
            root.join("commit-types.json"),
        )
        .unwrap();
        fs::write(root.join("factory.toml"), shared_config::document(config)).unwrap();
        Self {
            root,
            review: compiled_fixture::ReviewFixture::new(),
        }
    }

    fn compiled(&self) -> PathBuf {
        self.review
            .refresh(&self.root, Path::new("factory.toml"))
            .unwrap()
    }

    fn adopt(&self, config: &FactoryConfig, compiled: &Path) {
        let inputs = acme::render::validate_compiled_inputs(config, &self.root, compiled).unwrap();
        for output in inputs.outputs {
            let path = self.root.join(output.ownership.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, output.contents).unwrap();
        }
    }
}

impl Drop for AgentFixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn generated_rust_doctor_checks_module_owned_chooser_policy() {
    let mut config = agent_config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    config
        .modules
        .issue_forms
        .as_mut()
        .unwrap()
        .blank_issues_enabled = Some(true);
    for contents in [
        Some("blank_issues_enabled: true\n"),
        Some("blank_issues_enabled: false\n"),
        None,
    ] {
        let fixture = AgentFixture::new(&config);
        let chooser = fixture.root.join(".github/ISSUE_TEMPLATE/config.yml");
        if let Some(contents) = contents {
            fs::write(&chooser, contents).unwrap();
        } else {
            fs::remove_file(&chooser).unwrap();
        }
        let github = FakeGitHub::matching();
        let report = run_doctor(&config, &fixture.root, &github);
        assert_eq!(
            check(&report, "local.asset._github_issue_template_config_yml").passed,
            contents == Some("blank_issues_enabled: true\n"),
            "{report}"
        );
        assert!(github.writes.borrow().is_empty());
        assert_eq!(fs::read_to_string(&chooser).ok().as_deref(), contents);
    }
}

#[test]
fn enabled_agents_require_reviewed_compiled_inputs_without_implicit_compilation() {
    let config = agent_config();
    let report = run_doctor(
        &config,
        &AgentFixture::new(&config).root,
        &FakeGitHub::matching(),
    );
    assert!(!report.is_success(), "{report}");
    let check = report
        .checks
        .iter()
        .find(|check| check.id == "local.agent.compiled-inputs")
        .expect("explicit compiled-input check");
    assert!(!check.passed);
    assert!(check.repair.contains("--compiled-inputs DIR"));
}

#[test]
fn fork_disabled_workflows_are_inactive_but_deleted_workflows_are_not() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        VARIABLES.to_owned(),
        vec![json!({"total_count": 0, "variables": []})],
    );
    for (state, expected_pass) in [
        ("active", true),
        ("disabled_fork", false),
        ("deleted", false),
    ] {
        for endpoint in [INTAKE_STATE, BUILD_STATE] {
            github.responses.get_mut(endpoint).unwrap()[0]["state"] = json!(state);
        }
        let report =
            run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
        assert_eq!(report.is_success(), expected_pass, "{report}");
        for id in [
            "github.agent.intake.workflow-state",
            "github.agent.build-cloud.workflow-state",
        ] {
            let workflow = check(&report, id);
            assert_eq!(workflow.passed, expected_pass);
            assert_eq!(workflow.observed, state);
        }
    }
}

#[test]
fn agent_sources_are_checked_even_without_compiled_inputs() {
    let config = agent_config();
    let root = temporary_root();
    copy_assets(&root);
    fs::copy(Path::new(ROOT).join("AGENTS.md"), root.join("AGENTS.md")).unwrap();
    fs::copy(
        Path::new(ROOT).join("commit-types.json"),
        root.join("commit-types.json"),
    )
    .unwrap();
    let plan = acme::render::build_agent_source_plan(&config, &root).unwrap();
    for output in plan.outputs {
        let path = root.join(output.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, output.contents).unwrap();
    }
    let path = root.join(".github/workflows/intake.md");
    fs::write(&path, "permissions: write-all\n").unwrap();
    let report = run_doctor(&config, &root, &FakeGitHub::matching());
    assert!(
        report.checks.iter().any(|check| {
            check.id == "local.agent.asset._github_workflows_intake_md" && !check.passed
        }),
        "{report}"
    );
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "permissions: write-all\n"
    );
    fs::remove_dir_all(root).unwrap();
}

fn check<'a>(report: &'a acme::DoctorReport, id: &str) -> &'a acme::Check {
    report
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("missing {id}\n{report}"))
}

fn set_gate(github: &mut FakeGitHub, name: &str, value: &str) {
    let variables = github.responses.get_mut(VARIABLES).unwrap()[0]["variables"]
        .as_array_mut()
        .unwrap();
    variables
        .iter_mut()
        .find(|variable| variable["name"] == name)
        .unwrap()["value"] = json!(value);
}

fn agent_asset_id(path: &str) -> String {
    format!(
        "local.agent.asset.{}",
        path.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    )
}

#[test]
fn enabled_review_doctor_checks_assets_without_writes() {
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
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let source = fixture.root.join(".github/workflows/acme-review.md");
    let lock = fixture.root.join(".github/workflows/acme-review.lock.yml");
    let source_before = fs::read(&source).unwrap();
    let lock_before = fs::read(&lock).unwrap();
    let github = FakeGitHub::matching();

    let report = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));

    assert!(check(&report, "local.agent.source-plan").passed, "{report}");
    assert!(
        check(&report, "local.agent.compiled-inputs").passed,
        "{report}"
    );
    assert!(
        check(&report, &agent_asset_id(".github/workflows/acme-review.md")).passed,
        "{report}"
    );
    assert!(
        check(
            &report,
            &agent_asset_id(".github/workflows/acme-review.lock.yml")
        )
        .passed,
        "{report}"
    );
    assert!(github.writes.borrow().is_empty(), "doctor is read-only");
    assert_eq!(fs::read(source).unwrap(), source_before);
    assert_eq!(fs::read(lock).unwrap(), lock_before);
}

#[test]
fn exact_source_helper_and_lock_drift_fails_without_rewrites() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    for (path, from, to) in [
        (
            ".github/workflows/intake.md",
            "issues: read",
            "issues: write",
        ),
        (
            ".github/workflows/intake.md",
            "roles: [admin]",
            "roles: [read]",
        ),
        (
            ".github/workflows/intake.md",
            "max-ai-credits: 5000",
            "max-ai-credits: 9999",
        ),
        (
            ".github/workflows/build-cloud.md",
            "github.actor == github.repository_owner",
            "true",
        ),
        (
            ".github/workflows/build-cloud.md",
            "target: triggering",
            "target: all",
        ),
        (".github/workflows/build-cloud.md", "max: 1", "max: 2"),
        (
            ".github/workflows/build-cloud.md",
            "model: gpt-6.1-sol",
            "model: auto",
        ),
        (
            ".github/workflows/build-cloud.md",
            "needs: [approval]",
            "needs: [activation]",
        ),
        (
            "scripts/check-build-approval.py",
            "import",
            "# drift\nimport",
        ),
        (
            ".github/workflows/intake.lock.yml",
            "contents: read",
            "contents: write",
        ),
        (
            ".github/workflows/build-cloud.lock.yml",
            "contents: read",
            "contents: write",
        ),
    ] {
        let target = fixture.root.join(path);
        let original = fs::read_to_string(&target).unwrap();
        assert!(original.contains(from), "{path}: {from}");
        let changed = original.replacen(from, to, 1);
        fs::write(&target, &changed).unwrap();
        let report = run_doctor_with_compiled_inputs(
            &config,
            &fixture.root,
            &FakeGitHub::matching(),
            Some(&compiled),
        );
        assert!(
            !check(&report, &agent_asset_id(path)).passed,
            "{path}\n{report}"
        );
        assert!(check(&report, "local.agent.compiled-inputs").passed);
        assert_eq!(fs::read_to_string(&target).unwrap(), changed);
        fs::write(target, original).unwrap();
    }
}

#[test]
fn compiled_inputs_missing_edited_extra_and_stale_fail_explicitly() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let run = |config: &FactoryConfig, path: &Path| {
        let report = run_doctor_with_compiled_inputs(
            config,
            &fixture.root,
            &FakeGitHub::matching(),
            Some(path),
        );
        assert!(
            !check(&report, "local.agent.compiled-inputs").passed,
            "{report}"
        );
    };
    run(&config, &fixture.root.join("missing-review"));
    let record_path = compiled.join("compiled-workflows.json");
    let record = fs::read(&record_path).unwrap();
    fs::remove_file(&record_path).unwrap();
    run(&config, &compiled);
    fs::write(&record_path, b"{}").unwrap();
    run(&config, &compiled);
    fs::write(&record_path, record).unwrap();
    let lock = compiled.join(".github/workflows/intake.lock.yml");
    let bytes = fs::read(&lock).unwrap();
    fs::write(&lock, "edited lock").unwrap();
    run(&config, &compiled);
    fs::write(lock, bytes).unwrap();
    fs::write(compiled.join("extra"), "unexpected").unwrap();
    run(&config, &compiled);
    fs::remove_file(compiled.join("extra")).unwrap();
    let mut stale = agent_config();
    stale
        .modules
        .intake
        .as_mut()
        .unwrap()
        .engine
        .max_ai_credits_per_run += 1;
    run(&stale, &compiled);
    let mut wrong_pin = agent_config();
    wrong_pin.version = "99.0.0".to_owned();
    run(&wrong_pin, &compiled);
}

#[cfg(unix)]
#[test]
fn unsafe_checkout_and_compiled_paths_are_not_followed() {
    use std::os::unix::fs::symlink;
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    for path in [
        ".github/workflows/intake.md",
        ".github/workflows/intake.lock.yml",
        "scripts/check-build-approval.py",
        "AGENTS.md",
        "commit-types.json",
    ] {
        let target = fixture.root.join(path);
        let bytes = fs::read(&target).unwrap();
        let outside = fixture.root.join("symlink-target");
        fs::rename(&target, &outside).unwrap();
        symlink(&outside, &target).unwrap();
        let report = run_doctor_with_compiled_inputs(
            &config,
            &fixture.root,
            &FakeGitHub::matching(),
            Some(&compiled),
        );
        let id = if ["AGENTS.md", "commit-types.json"].contains(&path) {
            "local.agent.source-plan".to_owned()
        } else {
            agent_asset_id(path)
        };
        assert!(!check(&report, &id).passed, "{report}");
        assert_eq!(fs::read(&outside).unwrap(), bytes);
        fs::remove_file(&target).unwrap();
        fs::rename(outside, target).unwrap();
    }
    let directory = fixture.root.join(".github/workflows");
    let outside = fixture.root.join("outside-workflows");
    fs::rename(&directory, &outside).unwrap();
    symlink(&outside, &directory).unwrap();
    let report = run_doctor_with_compiled_inputs(
        &config,
        &fixture.root,
        &FakeGitHub::matching(),
        Some(&compiled),
    );
    assert!(!check(&report, &agent_asset_id(".github/workflows/intake.md")).passed);
    assert!(
        !check(
            &report,
            &agent_asset_id(".github/workflows/intake.lock.yml")
        )
        .passed
    );
    fs::remove_file(&directory).unwrap();
    fs::rename(outside, directory).unwrap();

    let linked = fixture.root.join("linked-review");
    symlink(&compiled, &linked).unwrap();
    let report = run_doctor_with_compiled_inputs(
        &config,
        &fixture.root,
        &FakeGitHub::matching(),
        Some(&linked),
    );
    assert!(!check(&report, "local.agent.compiled-inputs").passed);
    let lock = compiled.join(".github/workflows/intake.lock.yml");
    fs::remove_file(&lock).unwrap();
    symlink(
        fixture.root.join(".github/workflows/intake.lock.yml"),
        &lock,
    )
    .unwrap();
    let report = run_doctor_with_compiled_inputs(
        &config,
        &fixture.root,
        &FakeGitHub::matching(),
        Some(&compiled),
    );
    assert!(!check(&report, "local.agent.compiled-inputs").passed);
}

#[test]
fn missing_and_nonregular_agent_files_and_authored_prerequisites_fail() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    for path in [
        ".github/workflows/intake.md",
        ".github/workflows/build-cloud.md",
        ".github/workflows/intake.lock.yml",
        "scripts/check-build-approval.py",
        "AGENTS.md",
        "commit-types.json",
    ] {
        let target = fixture.root.join(path);
        let bytes = fs::read(&target).unwrap();
        fs::remove_file(&target).unwrap();
        for directory in [false, true] {
            if directory {
                fs::create_dir(&target).unwrap();
            }
            let report = run_doctor_with_compiled_inputs(
                &config,
                &fixture.root,
                &FakeGitHub::matching(),
                Some(&compiled),
            );
            let id = if ["AGENTS.md", "commit-types.json"].contains(&path) {
                "local.agent.source-plan".to_owned()
            } else {
                agent_asset_id(path)
            };
            assert!(!check(&report, &id).passed, "{path}\n{report}");
            if directory {
                fs::remove_dir(&target).unwrap();
            }
        }
        fs::write(target, bytes).unwrap();
    }
    fs::write(fixture.root.join("commit-types.json"), "{}").unwrap();
    let report = run_doctor(&config, &fixture.root, &FakeGitHub::matching());
    assert!(!check(&report, "local.agent.source-plan").passed);
}

#[test]
#[allow(clippy::too_many_lines)]
fn model_roles_and_runtime_expressions_are_separate_from_unavailable_usage_evidence() {
    use acme::config::ModelId;
    for (controller, detection) in [
        (None, None),
        (Some("gpt-4.1"), None),
        (None, Some("gpt-4.1")),
        (Some("gpt-4.1"), Some("gpt-5.1")),
    ] {
        let mut config = agent_config();
        config
            .modules
            .intake
            .as_mut()
            .unwrap()
            .engine
            .controller_model =
            controller.map(|model| ModelId::try_from(model.to_owned()).unwrap());
        config
            .modules
            .intake
            .as_mut()
            .unwrap()
            .engine
            .detection_model = detection.map(|model| ModelId::try_from(model.to_owned()).unwrap());
        config
            .modules
            .build_cloud
            .as_mut()
            .unwrap()
            .engine
            .controller_model =
            controller.map(|model| ModelId::try_from(model.to_owned()).unwrap());
        config
            .modules
            .build_cloud
            .as_mut()
            .unwrap()
            .engine
            .detection_model = detection.map(|model| ModelId::try_from(model.to_owned()).unwrap());
        config.modules.build_cloud.as_mut().unwrap().builder_model =
            "gpt-4.1".to_owned().try_into().unwrap();
        let fixture = AgentFixture::new(&config);
        let compiled = fixture.compiled();
        fixture.adopt(&config, &compiled);
        let report = run_doctor_with_compiled_inputs(
            &config,
            &fixture.root,
            &FakeGitHub::matching(),
            Some(&compiled),
        );
        assert!(report.is_success(), "{report}");
        for module in ["intake", "build-cloud"] {
            for (role, model) in [("controller", controller), ("detection", detection)] {
                assert!(
                    check(&report, &format!("agent.models.{module}.{role}.configured"))
                        .observed
                        .contains(model.unwrap_or("omitted")),
                    "configured model role is missing"
                );
                assert!(
                    check(
                        &report,
                        &format!("agent.models.{module}.{role}.runtime-selection")
                    )
                    .observed
                    .contains("vars.GH_AW_"),
                    "runtime selection is missing"
                );
            }
            let evidence =
                &check(&report, &format!("agent.models.{module}.usage-evidence")).observed;
            for (selection, expected) in [
                ("controller.runtime-selection", CONTROLLER_SELECTION),
                ("detection.runtime-selection", DETECTION_SELECTION),
                ("detection.runtime-fallback", DETECTION_FALLBACK),
            ] {
                assert_eq!(
                    check(&report, &format!("agent.models.{module}.{selection}")).observed,
                    expected
                );
            }
            assert!(
                evidence.contains("unavailable")
                    && evidence.contains("serving model unknown")
                    && evidence.contains("separation is not verified")
            );
        }
        assert_eq!(
            check(&report, "agent.models.build-cloud.builder.configured").observed,
            "gpt-4.1"
        );
        assert_eq!(
            check(
                &report,
                "agent.models.build-cloud.builder.runtime-selection"
            )
            .observed,
            "gpt-6.1-sol"
        );
    }
}

#[test]
fn malformed_and_drifted_agent_remote_metadata_fails_without_exposing_response_fields() {
    let config = agent_config();
    for (endpoint, id, responses) in [
        (INTAKE_STATE, "github.agent.intake.workflow-state", vec![]),
        (
            INTAKE_STATE,
            "github.agent.intake.workflow-state",
            vec![json!({"state": "disabled_manually"})],
        ),
        (
            BUILD_STATE,
            "github.agent.build-cloud.workflow-state",
            vec![json!({"state": null})],
        ),
        (
            BUILD_STATE,
            "github.agent.build-cloud.workflow-state",
            vec![json!({"state": "unknown-secret-value"})],
        ),
        (
            BUILD_STATE,
            "github.agent.build-cloud.workflow-state",
            vec![json!({"state": "active"}), json!({"state": "active"})],
        ),
    ] {
        let mut github = FakeGitHub::matching();
        github.responses.insert(endpoint.to_owned(), responses);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(!check(&report, id).passed, "{endpoint}\n{report}");
        assert!(!report.to_string().contains("unknown-secret-value"));
    }
}

#[test]
fn malformed_secret_metadata_fails_without_exposing_response_fields() {
    let config = agent_config();
    for (endpoint, id, responses) in [
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!([{"name": "GH_PAT"}])],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": "1", "secrets": [{"name": "GH_PAT"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": 1, "secrets": null})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"secrets": [{"name": "GH_PAT"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": 2, "secrets": [{"name": "GH_PAT"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": 1, "secrets": [{"name": "invalid-name"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": 1, "secrets": [{"value": "unknown-secret-value"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![json!({"total_count": 2, "secrets": [{"name": "GH_PAT"}, {"name": "gh_pat"}]})],
        ),
        (
            SECRETS,
            "github.agent.secret-names",
            vec![
                json!({"total_count": 1, "secrets": [{"name": "GH_PAT"}]}),
                json!({"total_count": 2, "secrets": []}),
            ],
        ),
    ] {
        let mut github = FakeGitHub::matching();
        github.responses.insert(endpoint.to_owned(), responses);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(!check(&report, id).passed, "{endpoint}\n{report}");
        assert!(!report.to_string().contains("unknown-secret-value"));
    }
}

#[test]
fn remote_secret_metadata_is_paginated_and_checks_distinct_configured_names_only() {
    let mut config = agent_config();
    config
        .modules
        .intake
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "intake_inference".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "BUILD_INFERENCE".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .assignment_token_secret = "BUILD_ASSIGNMENT".to_owned();
    let mut github = FakeGitHub::matching();
    github.responses.insert(SECRETS.to_owned(), vec![
        json!({"total_count": 4, "secrets": [{"name": "INTAKE_INFERENCE", "value": "unknown-secret-value"}, {"name": "BUILD_INFERENCE"}]}),
        json!({"total_count": 4, "secrets": [{"name": "BUILD_ASSIGNMENT"}, {"name": "OTHER_NAME"}]}),
    ]);
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    for id in [
        "github.agent.secret-names",
        "github.agent.secret.intake.inference",
        "github.agent.secret.build-cloud.inference",
        "github.agent.secret.build-cloud.assignment",
    ] {
        assert!(check(&report, id).passed, "{report}");
    }
    let text = report.to_string();
    assert!(text.contains("OTHER_NAME"));
    assert!(!text.contains("unknown-secret-value"));
    assert!(text.contains("presence does not verify scopes or assignment capability"));

    github.responses.insert(
        SECRETS.to_owned(),
        vec![json!({"total_count": 0, "secrets": []})],
    );
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    assert!(check(&report, "github.agent.secret-names").passed);
    for role in [
        "intake.inference",
        "build-cloud.inference",
        "build-cloud.assignment",
    ] {
        assert!(
            !check(&report, &format!("github.agent.secret.{role}")).passed,
            "missing configured secret must fail"
        );
    }
}

#[test]
fn lowercase_secret_references_match_uppercase_names_and_reject_case_duplicates() {
    let mut config = agent_config();
    config
        .modules
        .intake
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "gh_pat".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .engine
        .inference_token_secret = "gh_pat".to_owned();
    config
        .modules
        .build_cloud
        .as_mut()
        .unwrap()
        .assignment_token_secret = "gh_pat".to_owned();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let mut github = FakeGitHub::matching();
    let report = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
    assert!(report.is_success(), "{report}");
    for role in [
        "intake.inference",
        "build-cloud.inference",
        "build-cloud.assignment",
    ] {
        let credential = check(&report, &format!("github.agent.secret.{role}"));
        assert!(credential.passed);
        assert_eq!(
            credential.expected,
            "configured secret name gh_pat is present"
        );
    }

    github.responses.insert(
        SECRETS.to_owned(),
        vec![
            json!({"total_count": 2, "secrets": [{"name": "GH_PAT"}]}),
            json!({"total_count": 2, "secrets": [{"name": "gh_pat"}]}),
        ],
    );
    let report = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
    assert!(!check(&report, "github.agent.secret-names").passed);
}

#[test]
fn remote_agent_api_failures_and_missing_endpoints_are_explicit_failed_checks() {
    let config = agent_config();
    for (endpoint, id) in [
        (INTAKE_STATE, "github.agent.intake.workflow-state"),
        (BUILD_STATE, "github.agent.build-cloud.workflow-state"),
        (SECRETS, "github.agent.secret-names"),
    ] {
        let mut github = FakeGitHub::matching();
        github.responses.remove(endpoint);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(!check(&report, id).passed);
        for error in [
            GitHubError::AuthenticationRequired,
            GitHubError::PermissionDenied,
            GitHubError::ApiFailure,
        ] {
            github.error = Some(error);
            let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
            assert!(!check(&report, id).passed);
        }
    }
}

#[test]
fn unreadable_secret_metadata_is_not_reported_as_credential_absence() {
    struct SecretError {
        github: FakeGitHub,
        error: GitHubError,
    }

    impl GitHubTransport for SecretError {
        fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
            if endpoint == SECRETS {
                Err(self.error)
            } else {
                self.github.get(endpoint)
            }
        }
    }

    let config = agent_config();
    for (error, observed) in [
        (
            GitHubError::AuthenticationRequired,
            "authentication required",
        ),
        (GitHubError::PermissionDenied, "insufficient permission"),
        (GitHubError::ApiFailure, "GitHub API request failed"),
    ] {
        let github = SecretError {
            github: FakeGitHub::matching(),
            error,
        };
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        let names = check(&report, "github.agent.secret-names");
        assert!(!names.passed);
        assert_eq!(names.observed, observed);
        assert!(
            !report
                .checks
                .iter()
                .any(|check| check.id.starts_with("github.agent.secret."))
        );
        assert!(
            !report
                .to_string()
                .contains("configured secret name is absent")
        );
    }
}

#[test]
fn disabled_agent_modules_do_not_require_review_inputs_or_agent_metadata_requests() {
    let mut config = agent_config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let github = FakeGitHub::matching();
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    assert!(
        !report
            .checks
            .iter()
            .any(|check| check.id.starts_with("local.agent.")
                || check.id.starts_with("github.agent.")
                || check.id.starts_with("agent.models."))
    );
    assert!(github.calls.borrow().iter().all(|endpoint| {
        [LABELS, RULESETS, RULESET, REPOSITORY, ACTIONS].contains(&endpoint.as_str())
    }));
}

#[derive(Clone)]
struct FakeGitHub {
    responses: HashMap<String, Vec<Value>>,
    calls: RefCell<Vec<String>>,
    writes: RefCell<Vec<(GitHubMethod, String, Value)>>,
    error: Option<GitHubError>,
}

impl FakeGitHub {
    fn matching() -> Self {
        let mut labels: Value =
            serde_json::from_str(include_str!("fixtures/labels.json")).expect("label fixture");
        labels
            .as_array_mut()
            .expect("label list")
            .push(json!({"name": "unmanaged", "color": "ffffff", "description": "ignored"}));
        let ruleset: Value = serde_json::from_str(include_str!(
            "fixtures/source-v2/.github/rulesets/main.json"
        ))
        .expect("ruleset fixture");
        Self {
            responses: HashMap::from([
                (INTAKE_STATE.to_owned(), vec![json!({"state": "active"})]),
                (BUILD_STATE.to_owned(), vec![json!({"state": "active"})]),
                (
                    VARIABLES.to_owned(),
                    vec![json!({"total_count": 2, "variables": [
                        {"name": "ACME_AGENT_WORKFLOWS_ENABLED", "value": "true"},
                        {"name": "ACME_CLOUD_ASSIGNMENT_ENABLED", "value": "true"}
                    ]})],
                ),
                (
                    SECRETS.to_owned(),
                    vec![json!({"total_count": 2, "secrets": [
                        {"name": "GH_PAT"},
                        {"name": "ACME_ISSUE_COPILOT_TOKEN"}
                    ]})],
                ),
                (LABELS.to_owned(), vec![labels]),
                (
                    RULESETS.to_owned(),
                    vec![json!([{"id": 7, "name": "main"}])],
                ),
                (RULESET.to_owned(), vec![ruleset]),
                (
                    REPOSITORY.to_owned(),
                    vec![json!({
                        "allow_auto_merge": false,
                        "allow_merge_commit": false,
                        "allow_rebase_merge": false,
                        "allow_squash_merge": true,
                        "delete_branch_on_merge": true,
                        "has_wiki": false
                    })],
                ),
                (
                    ACTIONS.to_owned(),
                    vec![json!({
                        "default_workflow_permissions": "read",
                        "can_approve_pull_request_reviews": false
                    })],
                ),
            ]),
            calls: RefCell::new(Vec::new()),
            writes: RefCell::new(Vec::new()),
            error: None,
        }
    }
}

impl GitHubTransport for FakeGitHub {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        self.calls.borrow_mut().push(endpoint.to_owned());
        if let Some(error) = self.error {
            return Err(error);
        }
        self.responses
            .get(endpoint)
            .cloned()
            .ok_or(GitHubError::ApiFailure)
    }

    fn write(&self, method: GitHubMethod, endpoint: &str, body: &Value) -> Result<(), GitHubError> {
        self.writes
            .borrow_mut()
            .push((method, endpoint.to_owned(), body.clone()));
        Ok(())
    }
}

#[test]
fn matching_local_tree_and_paginated_github_state_pass_without_writes() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let mut github = FakeGitHub::matching();
    let labels = github.responses.get(LABELS).expect("labels").clone();
    let rulesets = github.responses.get(RULESETS).expect("rulesets").clone();
    let mut all_labels = labels[0].as_array().expect("label page").clone();
    let middle = all_labels.split_off(all_labels.len() / 2);
    github.responses.insert(
        LABELS.to_owned(),
        vec![Value::Array(all_labels), Value::Array(middle)],
    );
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 6, "name": "unmanaged"}]), rulesets[0].clone()],
    );

    let report = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));

    assert!(report.is_success(), "{report}");
    assert!(report.unverified.is_empty(), "{report}");
    assert!(check(&report, "github.ruleset.unique-main").passed);
    assert!(!report.checks.iter().any(|check| {
        matches!(
            check.id.as_str(),
            "github.ruleset.unique-name" | "github.ruleset.bypass-actors"
        )
    }));
    assert!(
        github
            .calls
            .borrow()
            .iter()
            .all(|path| { path.starts_with(REPOSITORY) && !path.contains("method=") })
    );
    assert!(
        report
            .to_string()
            .contains("DEFERRED deferred.path-author-enforcement")
    );
    assert!(
        report
            .to_string()
            .contains("DEFERRED deferred.model-separation")
    );
    assert!(
        report
            .to_string()
            .contains("DEFERRED deferred.token-scope-verification")
    );
    assert!(github.writes.borrow().is_empty(), "doctor is read-only");
}

#[test]
fn opt_in_doctor_uses_configured_ruleset_even_when_module_is_disabled() {
    let input = shared_config::with_settings(
        FACTORY,
        r#"[acme.github.repository]
allow_auto_merge = true

[acme.github.ruleset]
name = "protected-main"
required_linear_history = true
required_review_thread_resolution = false"#,
    );
    let mut config = FactoryConfig::from_toml(&input).unwrap();
    config.modules.merge.disable();
    config.version = env!("CARGO_PKG_VERSION").into();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);
    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec![acme::config::RequiredCheck::Detailed(
            acme::config::RequiredStatusCheckConfig {
                context: "CI".into(),
                integration_id: None,
            },
        )];
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESETS.to_owned(),
        vec![
            json!([{"id": 6, "name": "unmanaged"}]),
            json!([{"id": 7, "name": "protected-main"}]),
        ],
    );
    github.responses.get_mut(RULESET).unwrap()[0]["name"] = json!("protected-main");
    github.responses.get_mut(RULESET).unwrap()[0]["rules"]
        .as_array_mut()
        .unwrap()
        .insert(2, json!({"type": "required_linear_history"}));
    for rule in github.responses.get_mut(RULESET).unwrap()[0]["rules"]
        .as_array_mut()
        .unwrap()
    {
        if rule["type"] == "pull_request" {
            rule["parameters"]["required_review_thread_resolution"] = json!(false);
        }
    }
    github.responses.get_mut(REPOSITORY).unwrap()[0]["allow_auto_merge"] = json!(true);

    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);

    assert!(
        check(&report, "github.ruleset.unique-name").passed,
        "{report}"
    );
    assert!(
        check(&report, "github.repository.allow_auto_merge").passed,
        "{report}"
    );
    assert!(
        check(&report, "github.ruleset.rule-types").passed,
        "{report}"
    );
    assert!(github.calls.borrow().iter().any(|call| call == RULESET));
    for id in [
        "unverified.ruleset.thread-resolution",
        "unverified.repository.has-projects",
        "unverified.ruleset.check-integrations",
        "unverified.ruleset.unsupported-parameters",
    ] {
        assert!(
            report.unverified.iter().any(|item| item.id == id),
            "missing {id}\n{report}"
        );
    }
    assert!(
        report
            .unverified
            .iter()
            .find(|item| item.id == "unverified.ruleset.check-integrations")
            .unwrap()
            .detail
            .contains("CI")
    );

    let mut missing_linear_rule = github.clone();
    missing_linear_rule.responses.get_mut(RULESET).unwrap()[0]["rules"]
        .as_array_mut()
        .unwrap()
        .retain(|rule| rule["type"] != "required_linear_history");
    let drift = run_doctor(
        &config,
        &AgentFixture::new(&config).root,
        &missing_linear_rule,
    );
    assert!(
        !check(&drift, "github.ruleset.rule-types").passed,
        "{drift}"
    );
}

#[test]
fn opt_in_doctor_checks_pinned_status_ids_and_bypass_actor_tuples_strictly() {
    let config = pinned_ruleset_config();
    let github = pinned_ruleset_github();
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    assert!(
        check(&report, "github.ruleset.bypass-actors").passed,
        "{report}"
    );
    assert!(
        check(&report, "github.ruleset.integration-ids").passed,
        "{report}"
    );
    assert!(
        !report
            .unverified
            .iter()
            .any(|item| item.id == "unverified.ruleset.check-integrations")
    );

    for drift in ["wrong-id", "duplicate-status"] {
        let mut github = pinned_ruleset_github();
        let ruleset = &mut github.responses.get_mut(RULESET).unwrap()[0];
        match drift {
            "wrong-id" => {
                for check in ruleset["rules"][3]["parameters"]["required_status_checks"]
                    .as_array_mut()
                    .unwrap()
                {
                    check["integration_id"] = json!(9);
                }
            }
            "duplicate-status" => {
                let checks = ruleset["rules"][3]["parameters"]["required_status_checks"]
                    .as_array_mut()
                    .unwrap();
                checks.push(checks[0].clone());
            }
            _ => unreachable!(),
        }
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        let id = match drift {
            "wrong-id" => "github.ruleset.integration-ids",
            "duplicate-status" => "github.ruleset.required-ci",
            _ => unreachable!(),
        };
        assert!(!check(&report, id).passed, "{drift}\n{report}");
    }
}

#[test]
fn opt_in_doctor_rejects_malformed_or_drifted_actors_and_rules() {
    let config = pinned_ruleset_config();
    for drift in [
        "malformed-actor",
        "actor-drift",
        "duplicate-actor",
        "duplicate-rule",
        "unexpected-rule",
        "unexpected-linear-history",
        "pull-request-drift",
    ] {
        let mut github = pinned_ruleset_github();
        let ruleset = &mut github.responses.get_mut(RULESET).unwrap()[0];
        match drift {
            "malformed-actor" => ruleset["bypass_actors"][0]["actor_id"] = json!("1"),
            "actor-drift" => ruleset["bypass_actors"][0]["actor_id"] = json!(2),
            "duplicate-actor" => {
                let actors = ruleset["bypass_actors"].as_array_mut().unwrap();
                actors.push(actors[0].clone());
            }
            "duplicate-rule" => ruleset["rules"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type": "deletion"})),
            "unexpected-rule" => ruleset["rules"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type": "required_signatures"})),
            "unexpected-linear-history" => ruleset["rules"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type": "required_linear_history"})),
            "pull-request-drift" => {
                ruleset["rules"][2]["parameters"]["required_approving_review_count"] = json!(1);
            }
            _ => unreachable!(),
        }
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        let id = match drift {
            "malformed-actor" | "actor-drift" | "duplicate-actor" => "github.ruleset.bypass-actors",
            "duplicate-rule" | "unexpected-rule" | "unexpected-linear-history" => {
                "github.ruleset.rule-types"
            }
            "pull-request-drift" => "github.ruleset.pull-request.required_approving_review_count",
            _ => unreachable!(),
        };
        assert!(!check(&report, id).passed, "{drift}\n{report}");
    }
}

fn pinned_ruleset_config() -> FactoryConfig {
    with_github_settings(
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "Team", actor_id = 1, bypass_mode = "always" }]"#,
    )
}

fn pinned_ruleset_github() -> FakeGitHub {
    let mut github = FakeGitHub::matching();
    github.responses.get_mut(RULESET).unwrap()[0]["bypass_actors"] = json!([{"actor_type": "Team", "actor_id": 1, "bypass_mode": "always", "metadata": "ignored"}]);
    github
}

#[test]
fn ci_status_ids_are_checked_without_github_opt_in() {
    let mut config = agent_config();
    config.github = None;
    let mut github = FakeGitHub::matching();
    github.responses.get_mut(RULESET).unwrap()[0]["rules"][3]["parameters"]["required_status_checks"]
        [0]["integration_id"] = json!(42);
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    assert!(!check(&report, "github.ruleset.integration-ids").passed);
}

#[test]
fn opt_in_doctor_checks_all_repository_booleans_and_rejects_missing_or_malformed_values() {
    let fields = [
        (
            "allow_auto_merge",
            true,
            "github.repository.allow_auto_merge",
        ),
        ("has_wiki", false, "github.repository.has_wiki"),
        ("has_projects", false, "github.repository.has_projects"),
        (
            "delete_branch_on_merge",
            true,
            "github.repository.delete_branch_on_merge",
        ),
        (
            "allow_merge_commit",
            false,
            "github.repository.allow_merge_commit",
        ),
        (
            "allow_squash_merge",
            true,
            "github.repository.allow_squash_merge",
        ),
        (
            "allow_rebase_merge",
            false,
            "github.repository.allow_rebase_merge",
        ),
    ];

    for (field, expected, id) in fields {
        let config =
            with_github_settings(&format!("[acme.github.repository]\n{field} = {expected}"));
        let mut github = FakeGitHub::matching();
        github.responses.get_mut(REPOSITORY).unwrap()[0][field] = json!(expected);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(check(&report, id).passed, "{field}\n{report}");

        for observed in ["missing", "null", "wrong-type"] {
            let mut github = FakeGitHub::matching();
            let repository = &mut github.responses.get_mut(REPOSITORY).unwrap()[0];
            match observed {
                "missing" => {
                    repository.as_object_mut().unwrap().remove(field);
                }
                "null" => repository[field] = Value::Null,
                "wrong-type" => repository[field] = json!("false"),
                _ => unreachable!(),
            }
            let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
            assert!(!check(&report, id).passed, "{field} {observed}\n{report}");
        }
    }
}

#[test]
fn opt_in_doctor_accepts_only_well_formed_ruleset_lists_and_details() {
    let config = with_github_settings("[acme.github.ruleset]\nname = \"protected-main\"");
    for (list, detail, failure_id) in [
        (
            vec![json!([{"id": 7, "name": "main"}])],
            vec![json!({"id": 7, "name": "protected-main"})],
            "github.ruleset.unique-name",
        ),
        (
            vec![json!([
                {"id": 7, "name": "protected-main"},
                {"id": 8, "name": "protected-main"}
            ])],
            vec![json!({"id": 7, "name": "protected-main"})],
            "github.ruleset.unique-name",
        ),
        (
            vec![json!({"not": "a page array"})],
            vec![json!({"id": 7, "name": "protected-main"})],
            "github.ruleset.list",
        ),
        (
            vec![json!([{"name": "protected-main"}])],
            vec![json!({"id": 7, "name": "protected-main"})],
            "github.ruleset.details",
        ),
        (
            vec![json!([{"id": 7, "name": "protected-main"}])],
            vec![json!([{"id": 7, "name": "protected-main"}])],
            "github.ruleset.details",
        ),
        (
            vec![json!([{"id": 7, "name": "protected-main"}])],
            vec![
                json!({"id": 7, "name": "protected-main"}),
                json!({"id": 7, "name": "protected-main"}),
            ],
            "github.ruleset.details",
        ),
    ] {
        let mut github = FakeGitHub::matching();
        github.responses.insert(RULESETS.to_owned(), list);
        github.responses.insert(RULESET.to_owned(), detail);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(!check(&report, failure_id).passed, "{failure_id}\n{report}");
    }

    let mut unusable_id = FakeGitHub::matching();
    unusable_id.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 0, "name": "protected-main"}])],
    );
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &unusable_id);
    assert!(!check(&report, "github.ruleset.details").passed, "{report}");
}

#[test]
fn opt_in_doctor_treats_unpinned_app_ids_as_unverified_but_checks_integer_shape() {
    let config = with_github_settings(
        "[acme.modules.ci]\nmanagement = \"existing\"\nchecks = [{ context = \"CI\" }]",
    );
    for (observed, expected) in [
        ("missing", None),
        ("null", Some(Value::Null)),
        ("integer", Some(json!(987))),
    ] {
        let mut github = FakeGitHub::matching();
        let checks = github.responses.get_mut(RULESET).unwrap()[0]["rules"][3]["parameters"]
            ["required_status_checks"]
            .as_array_mut()
            .unwrap();
        match expected {
            None => {
                checks[0].as_object_mut().unwrap().remove("integration_id");
            }
            Some(value) => checks[0]["integration_id"] = value,
        }
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(
            check(&report, "github.ruleset.required-ci").passed,
            "{report}"
        );
        assert!(
            report
                .unverified
                .iter()
                .any(|item| item.id == "unverified.ruleset.check-integrations"
                    && item.detail.contains("CI")),
            "{observed}\n{report}"
        );
    }

    let mut malformed = FakeGitHub::matching();
    malformed.responses.get_mut(RULESET).unwrap()[0]["rules"][3]["parameters"]["required_status_checks"]
        [0]["integration_id"] = json!("not-an-integer");
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &malformed);
    assert!(
        check(&report, "github.ruleset.required-ci").passed,
        "{report}"
    );
    let malformed_check = check(&report, "github.ruleset.integration-ids");
    assert!(!malformed_check.passed, "{report}");
    assert!(
        malformed_check.observed.contains("CI")
            && malformed_check.observed.contains("not-an-integer"),
        "{report}"
    );

    let omitted = with_github_settings("[acme.github]");
    for (field, value) in [
        ("missing", None),
        ("null", Some(Value::Null)),
        ("integer", Some(json!(1_234))),
    ] {
        let mut github = FakeGitHub::matching();
        let status = &mut github.responses.get_mut(RULESET).unwrap()[0]["rules"][3]["parameters"]["required_status_checks"]
            [0];
        match value {
            None => {
                status.as_object_mut().unwrap().remove("integration_id");
            }
            Some(value) => status["integration_id"] = value,
        }
        let report = run_doctor(&omitted, &AgentFixture::new(&omitted).root, &github);
        assert!(
            check(&report, "github.ruleset.required-ci").passed,
            "{field}\n{report}"
        );
        assert!(
            !check(&report, "github.ruleset.integration-ids").passed,
            "{field}\n{report}"
        );
    }
}

#[test]
fn opt_in_doctor_reports_malformed_unpinned_id_alongside_pinned_checks() {
    let mut mixed_config = agent_config();
    let ci = mixed_config.modules.ci.as_mut().unwrap();
    ci_fixture::management(ci, CiManagement::Existing);

    *ci_fixture::checks_mut(ci) = vec![
        acme::config::RequiredCheck::Detailed(acme::config::RequiredStatusCheckConfig {
            context: "CI".into(),
            integration_id: Some(15368),
        }),
        "external/check".into(),
    ];
    let mut mixed_malformed = FakeGitHub::matching();
    mixed_malformed.responses.get_mut(RULESET).unwrap()[0]["rules"][3]["parameters"]["required_status_checks"] = json!([
        {"context": "CI", "integration_id": 15368},
        {"context": "external/check", "integration_id": "not-an-integer"}
    ]);
    let mixed_report = run_doctor(
        &mixed_config,
        &AgentFixture::new(&mixed_config).root,
        &mixed_malformed,
    );
    assert!(
        check(&mixed_report, "github.ruleset.required-ci").passed,
        "{mixed_report}"
    );
    let mixed_ids = check(&mixed_report, "github.ruleset.integration-ids");
    assert!(!mixed_ids.passed, "{mixed_report}");
    assert!(
        mixed_ids.observed.contains("external/check")
            && mixed_ids.observed.contains("not-an-integer"),
        "{mixed_report}"
    );
}

#[test]
fn configured_ruleset_duplicate_names_fail_and_fix_rejects_before_github_reads() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("configured repair must fail before GitHub reads");
        }
    }

    let empty = shared_config::with_settings(FACTORY, "[acme.github.ruleset]");
    let equivalent_defaults = shared_config::with_settings(
        FACTORY,
        r#"[acme.github.repository]
allow_auto_merge = false
has_wiki = false
delete_branch_on_merge = true
allow_merge_commit = false
allow_squash_merge = true
allow_rebase_merge = false

[acme.github.ruleset]
name = "main"
required_linear_history = false
required_review_thread_resolution = true
bypass_actors = []"#,
    );
    let config = FactoryConfig::from_toml(&empty).unwrap();
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([
            {"id": 7, "name": "main"},
            {"id": 8, "name": "main"},
            {"id": 9, "name": "unmanaged"}
        ])],
    );
    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
    assert!(!check(&report, "github.ruleset.unique-name").passed);

    for input in [&empty, &equivalent_defaults] {
        let config = FactoryConfig::from_toml(input).unwrap();
        let report = run_doctor_fix(&config, &AgentFixture::new(&config).root, &NoGitHub, None);
        assert!(!report.is_success());
        assert!(!check(&report, "repair.plan").passed);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn configured_ruleset_target_ref_and_dismiss_stale_reviews_doctor_checks_and_rejects_fix() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("configured repair must fail before GitHub reads");
        }
    }

    let mut config = with_github_settings(
        r#"[acme.github.ruleset]
target_ref = "~DEFAULT_BRANCH"
dismiss_stale_reviews_on_push = false"#,
    );
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), CiManagement::Existing);

    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) = vec!["CI".into()];
    config.modules.intake.disable();
    config.modules.build_cloud.disable();

    let root = temporary_root();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    acme::render::sync_repository(&config, &root, false).unwrap();

    let mut matching_ruleset = ruleset_with_checks(&["CI"]);
    matching_ruleset["conditions"]["ref_name"]["include"] = json!(["~DEFAULT_BRANCH"]);
    set_rule_parameter(
        &mut matching_ruleset,
        "pull_request",
        "dismiss_stale_reviews_on_push",
        json!(false),
    );

    let mut github = FakeGitHub::matching();
    github
        .responses
        .insert(RULESET.to_owned(), vec![matching_ruleset.clone()]);
    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    assert!(check(&report, "local.asset._github_rulesets_main_json").passed);
    assert!(check(&report, "github.ruleset.branch-conditions").passed);
    assert!(
        check(
            &report,
            "github.ruleset.pull-request.dismiss_stale_reviews_on_push"
        )
        .passed
    );

    let mut drifted_ref = matching_ruleset.clone();
    drifted_ref["conditions"]["ref_name"]["include"] = json!(["refs/heads/main"]);
    github
        .responses
        .insert(RULESET.to_owned(), vec![drifted_ref]);
    let ref_report = run_doctor(&config, &root, &github);
    assert!(
        !check(&ref_report, "github.ruleset.branch-conditions").passed,
        "{ref_report}"
    );

    let mut drifted_dismiss = matching_ruleset;
    set_rule_parameter(
        &mut drifted_dismiss,
        "pull_request",
        "dismiss_stale_reviews_on_push",
        json!(true),
    );
    github
        .responses
        .insert(RULESET.to_owned(), vec![drifted_dismiss]);
    let dismiss_report = run_doctor(&config, &root, &github);
    assert!(
        !check(
            &dismiss_report,
            "github.ruleset.pull-request.dismiss_stale_reviews_on_push"
        )
        .passed,
        "{dismiss_report}"
    );

    let fix_report = run_doctor_fix(&config, &root, &NoGitHub, None);
    assert!(!fix_report.is_success());
    assert!(!check(&fix_report, "repair.plan").passed);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cli_opt_in_doctor_checks_local_ruleset_against_planned_output() {
    let mut config = with_github_settings(
        r#"[acme.github.repository]
allow_auto_merge = true
has_projects = false

[acme.modules.ci]
management = "existing"
checks = [{ context = "CI", integration_id = 15368 }]

[acme.github.ruleset]
name = "protected-main"
required_linear_history = true
required_review_thread_resolution = false
bypass_actors = [{ actor_type = "Integration", actor_id = 123, bypass_mode = "pull_request" }]"#,
    );
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);

    let mut github = FakeGitHub::matching();
    github.responses.get_mut(REPOSITORY).unwrap()[0]["allow_auto_merge"] = json!(true);
    github.responses.get_mut(REPOSITORY).unwrap()[0]["has_projects"] = json!(false);
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 7, "name": "protected-main"}])],
    );

    let stale_ruleset_path = fixture.root.join(".github/rulesets/main.json");
    let mut stale_json: Value =
        serde_json::from_slice(&fs::read(&stale_ruleset_path).unwrap()).unwrap();
    stale_json["name"] = json!("stale-main");
    let stale_ruleset = serde_json::to_vec_pretty(&stale_json).unwrap();
    fs::remove_file(&stale_ruleset_path).unwrap();
    acme::render::sync_repository_with_compiled_inputs(
        &config,
        &fixture.root,
        false,
        Some(&compiled),
    )
    .unwrap();
    let planned_ruleset = fs::read(&stale_ruleset_path).unwrap();
    let planned_json: Value = serde_json::from_slice(&planned_ruleset).unwrap();
    github
        .responses
        .insert(RULESET.to_owned(), vec![planned_json]);

    let synced = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
    assert!(synced.is_success(), "{synced}");
    assert!(check(&synced, "local.asset._github_rulesets_main_json").passed);
    assert!(check(&synced, "github.repository.has_projects").passed);

    fs::write(&stale_ruleset_path, &stale_ruleset).unwrap();
    let stale = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
    assert!(!stale.is_success(), "{stale}");
    assert!(
        !check(&stale, "local.asset._github_rulesets_main_json").passed,
        "{stale}"
    );
}

fn library_existing_opt_in_config() -> FactoryConfig {
    let mut config = library_config(CiManagement::Existing, false);
    *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
        vec!["CI".into(), "external/check".into()];
    config.github = Some(acme::config::GitHubConfig {
        repository: Some(acme::config::GitHubRepositoryConfig {
            allow_auto_merge: Some(true),
            ..Default::default()
        }),
        ruleset: Some(acme::config::GitHubRulesetConfig {
            name: Some("protected-main".into()),
            target_ref: None,
            required_linear_history: Some(true),
            dismiss_stale_reviews_on_push: None,
            required_review_thread_resolution: Some(false),
            bypass_actors: Some(vec![
                acme::config::BypassActorConfig {
                    actor_type: acme::config::BypassActorType::Team,
                    actor_id: 1,
                    bypass_mode: acme::config::BypassMode::Always,
                },
                acme::config::BypassActorConfig {
                    actor_type: acme::config::BypassActorType::Integration,
                    actor_id: 123,
                    bypass_mode: acme::config::BypassMode::PullRequest,
                },
            ]),
        }),
    });
    config
}

#[test]
fn library_existing_ci_opt_in_doctor_matches_unordered_sets_and_keeps_both_unverified_groups() {
    let config = library_existing_opt_in_config();
    let root = temporary_root();
    copy_dir(&Path::new(ROOT).join("tests/fixtures/rust-library"), &root);
    acme::render::sync_repository(&config, &root, false).unwrap();

    let mut ruleset: Value =
        serde_json::from_slice(&fs::read(root.join(".github/rulesets/main.json")).unwrap())
            .unwrap();
    ruleset["bypass_actors"].as_array_mut().unwrap().reverse();
    for rule in ruleset["rules"].as_array_mut().unwrap() {
        if rule["type"] == "required_status_checks" {
            rule["parameters"]["required_status_checks"]
                .as_array_mut()
                .unwrap()
                .reverse();
        }
    }

    let mut github = FakeGitHub::matching();
    github.responses.get_mut(REPOSITORY).unwrap()[0]["allow_auto_merge"] = json!(true);
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 7, "name": "protected-main"}])],
    );
    github
        .responses
        .insert(RULESET.to_owned(), vec![ruleset.clone()]);

    let report = run_doctor(&config, &root, &github);
    assert!(report.is_success(), "{report}");
    for id in [
        "unverified.ci.existing-workflow",
        "unverified.ci.existing-execution",
        "unverified.ruleset.thread-resolution",
        "unverified.repository.has-projects",
        "unverified.ruleset.check-integrations",
        "unverified.ruleset.unsupported-parameters",
    ] {
        assert!(
            report.unverified.iter().any(|item| item.id == id),
            "missing {id}\n{report}"
        );
    }
    let integrations = report
        .unverified
        .iter()
        .find(|item| item.id == "unverified.ruleset.check-integrations")
        .unwrap();
    assert!(integrations.detail.contains("external/check"));
    assert!(!integrations.detail.contains("CI"));

    let mut wrong_case_name = github.clone();
    wrong_case_name.responses.insert(
        RULESETS.to_owned(),
        vec![json!([{"id": 7, "name": "Protected-Main"}])],
    );
    let wrong_name_report = run_doctor(&config, &root, &wrong_case_name);
    assert!(
        !check(&wrong_name_report, "github.ruleset.unique-name").passed,
        "{wrong_name_report}"
    );

    let mut wrong_case_context = github;
    let mut wrong_ruleset = ruleset;
    for rule in wrong_ruleset["rules"].as_array_mut().unwrap() {
        if rule["type"] == "required_status_checks" {
            rule["parameters"]["required_status_checks"] = json!([
                {"context": "ci", "integration_id": 15368},
                {"context": "external/check"}
            ]);
        }
    }
    wrong_case_context
        .responses
        .insert(RULESET.to_owned(), vec![wrong_ruleset]);
    let wrong_context_report = run_doctor(&config, &root, &wrong_case_context);
    assert!(
        !check(&wrong_context_report, "github.ruleset.required-ci").passed,
        "{wrong_context_report}"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reports_each_managed_setting_drift() {
    let config = agent_config();
    for (check_id, mutation) in label_mutations()
        .into_iter()
        .chain(ruleset_mutations())
        .chain(pull_request_mutations())
        .chain(status_check_mutations())
        .chain(repository_mutations())
    {
        let mut github = FakeGitHub::matching();
        mutation.apply(&mut github);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == check_id && !check.passed),
            "expected {check_id} to fail after {mutation:?}\n{report}"
        );
    }
}

fn label_mutations() -> [(&'static str, Mutation); 4] {
    [
        (
            "github.label.needs_spec",
            Mutation::Label("color", json!("000000")),
        ),
        (
            "github.label.needs_spec",
            Mutation::Label("description", json!("changed")),
        ),
        (
            "github.label.needs_spec",
            Mutation::Label("name", json!("Needs-Spec")),
        ),
        (
            "github.label.needs_spec",
            Mutation::Label(
                "description",
                json!("needs an explicit spec and acceptance scenarios"),
            ),
        ),
    ]
}

fn ruleset_mutations() -> [(&'static str, Mutation); 7] {
    [
        (
            "github.ruleset.name",
            Mutation::Ruleset(&["name"], json!("other")),
        ),
        (
            "github.ruleset.target",
            Mutation::Ruleset(&["target"], json!("tag")),
        ),
        (
            "github.ruleset.enforcement",
            Mutation::Ruleset(&["enforcement"], json!("disabled")),
        ),
        (
            "github.ruleset.no-bypass",
            Mutation::Ruleset(&["bypass_actors"], json!([{"actor_id": 1}])),
        ),
        (
            "github.ruleset.branch-conditions",
            Mutation::Ruleset(&["conditions", "ref_name", "include"], json!([])),
        ),
        (
            "github.ruleset.branch-conditions",
            Mutation::Ruleset(
                &["conditions", "ref_name", "exclude"],
                json!(["refs/heads/main"]),
            ),
        ),
        (
            "github.ruleset.rule-types",
            Mutation::RemoveRule("deletion"),
        ),
    ]
}

fn pull_request_mutations() -> [(&'static str, Mutation); 7] {
    [
        (
            "github.ruleset.pull-request.required_approving_review_count",
            Mutation::PullRequest("required_approving_review_count", json!(1)),
        ),
        (
            "github.ruleset.pull-request.dismiss_stale_reviews_on_push",
            Mutation::PullRequest("dismiss_stale_reviews_on_push", json!(false)),
        ),
        (
            "github.ruleset.pull-request.require_code_owner_review",
            Mutation::PullRequest("require_code_owner_review", json!(true)),
        ),
        (
            "github.ruleset.pull-request.require_last_push_approval",
            Mutation::PullRequest("require_last_push_approval", json!(true)),
        ),
        (
            "github.ruleset.pull-request.require_extra_approval_for_unattributed_changes",
            Mutation::PullRequest(
                "require_extra_approval_for_unattributed_changes",
                json!(true),
            ),
        ),
        (
            "github.ruleset.pull-request.required_review_thread_resolution",
            Mutation::PullRequest("required_review_thread_resolution", json!(false)),
        ),
        (
            "github.ruleset.pull-request.merge-methods",
            Mutation::PullRequest("allowed_merge_methods", json!(["merge"])),
        ),
    ]
}

const fn status_check_mutations() -> [(&'static str, Mutation); 3] {
    [
        (
            "github.ruleset.status-checks.strict_required_status_checks_policy",
            Mutation::StatusCheck("strict_required_status_checks_policy", json!(true)),
        ),
        (
            "github.ruleset.status-checks.do_not_enforce_on_create",
            Mutation::StatusCheck("do_not_enforce_on_create", json!(true)),
        ),
        (
            "github.ruleset.required-ci",
            Mutation::RequiredContext("OTHER"),
        ),
    ]
}

fn repository_mutations() -> [(&'static str, Mutation); 8] {
    [
        (
            "github.repository.allow_auto_merge",
            Mutation::Repository("allow_auto_merge", json!(true)),
        ),
        (
            "github.repository.allow_merge_commit",
            Mutation::Repository("allow_merge_commit", json!(true)),
        ),
        (
            "github.repository.allow_rebase_merge",
            Mutation::Repository("allow_rebase_merge", json!(true)),
        ),
        (
            "github.repository.allow_squash_merge",
            Mutation::Repository("allow_squash_merge", json!(false)),
        ),
        (
            "github.repository.delete_branch_on_merge",
            Mutation::Repository("delete_branch_on_merge", json!(false)),
        ),
        (
            "github.repository.has_wiki",
            Mutation::Repository("has_wiki", json!(true)),
        ),
        (
            "github.actions-defaults.default_workflow_permissions",
            Mutation::Actions("default_workflow_permissions", json!("write")),
        ),
        (
            "github.actions-defaults.can_approve_pull_request_reviews",
            Mutation::Actions("can_approve_pull_request_reviews", json!(true)),
        ),
    ]
}

#[test]
fn duplicate_managed_rulesets_fail_and_unrelated_rulesets_are_ignored() {
    let config = agent_config();
    let mut github = FakeGitHub::matching();
    github.responses.insert(
        RULESETS.to_owned(),
        vec![json!([
            {"id": 7, "name": "main"},
            {"id": 8, "name": "main"},
            {"id": 9, "name": "unmanaged"}
        ])],
    );

    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);

    assert!(!report.is_success());
    assert!(report.checks.iter().any(|check| {
        check.id == "github.ruleset.unique-main" && check.observed == "found 2 rulesets named main"
    }));
    assert!(!github.calls.borrow().iter().any(|path| path == RULESET));
}

#[test]
fn role_labels_are_checked_for_missing_color_and_description_drift() {
    let config = agent_config();
    for (name, check_id, color, description) in [
        (
            "tracking",
            "github.label.tracking",
            "5319E7",
            "Coordinates work; not an agent build task",
        ),
        (
            "task",
            "github.label.task",
            "C5DEF5",
            "One work item; not build approval",
        ),
    ] {
        for drift in ["none", "missing", "color", "description"] {
            let mut github = FakeGitHub::matching();
            let labels = github.responses.get_mut(LABELS).unwrap()[0]
                .as_array_mut()
                .unwrap();
            labels.retain(|label| label["name"] != name);
            if drift != "missing" {
                labels.push(json!({
                    "name": name,
                    "color": if drift == "color" { "000000" } else { color },
                    "description": if drift == "description" { "changed" } else { description }
                }));
            }
            let before = github.responses.clone();
            let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
            let check = report
                .checks
                .iter()
                .find(|check| check.id == check_id)
                .unwrap();
            assert_eq!(check.passed, drift == "none", "{name} {drift}\n{report}");
            assert_eq!(github.responses, before);
        }
    }
}

#[test]
fn missing_or_duplicate_managed_labels_fail() {
    let config = agent_config();
    for labels in [
        json!([]),
        json!([
            {"name": "needs-spec", "color": "D4C5F9", "description": "first"},
            {"name": "needs-spec", "color": "D4C5F9", "description": "second"}
        ]),
    ] {
        let mut github = FakeGitHub::matching();
        github.responses.insert(LABELS.to_owned(), vec![labels]);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(
            report
                .checks
                .iter()
                .any(|check| { check.id == "github.label.needs_spec" && !check.passed }),
            "{report}"
        );
    }
}

#[test]
fn authentication_and_permission_errors_are_unsuccessful_without_leaking_values() {
    let config = agent_config();
    for (error, observed) in [
        (
            GitHubError::AuthenticationRequired,
            "authentication required",
        ),
        (GitHubError::PermissionDenied, "insufficient permission"),
        (GitHubError::ApiFailure, "GitHub API request failed"),
    ] {
        let mut github = FakeGitHub::matching();
        github.error = Some(error);
        let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);
        assert!(!report.is_success());
        assert!(report.to_string().contains(observed), "{report}");
        assert!(!report.to_string().contains("secret-value"));
    }
}

#[test]
fn invalid_repository_identity_does_not_contact_github() {
    let mut config = agent_config();
    config.repository = "owner/repo?method=DELETE".to_owned();
    let github = FakeGitHub::matching();

    let report = run_doctor(&config, &AgentFixture::new(&config).root, &github);

    assert!(!report.is_success());
    assert!(github.calls.borrow().is_empty());
    assert!(report.to_string().contains("github.repository-identity"));
}

#[test]
fn disabling_intake_does_not_disable_form_checks() {
    let mut config = agent_config();
    config.modules.intake.disable();
    let report = run_doctor(
        &config,
        &AgentFixture::new(&config).root,
        &FakeGitHub::matching(),
    );
    assert!(check(&report, "local.module.issue-forms.config-binding").passed);
    assert!(check(&report, "local.issue-forms.inventory").passed);
    assert!(check(&report, "github.label.bug").passed);
}

#[test]
fn tracking_form_requires_goal_completion_and_non_goals_without_rewrites() {
    let config = agent_config();
    let root = temporary_root();
    copy_assets(&root);
    let path = root.join(".github/ISSUE_TEMPLATE/tracking.yml");
    let reviewed = include_str!("fixtures/source-v2/.github/ISSUE_TEMPLATE/tracking.yml");
    for field in [None, Some("goal"), Some("completion"), Some("non-goals")] {
        let contents = field.map_or_else(
            || reviewed.to_owned(),
            |field| {
                let (before, after) = reviewed.split_once(&format!("    id: {field}\n")).unwrap();
                format!(
                    "{before}    id: {field}\n{}",
                    after.replacen("required: true", "required: false", 1)
                )
            },
        );
        fs::write(&path, &contents).unwrap();
        let report = run_doctor(&config, &root, &FakeGitHub::matching());
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "local.issue-form.tracking")
            .expect("tracking field check");
        assert_eq!(check.passed, field.is_none(), "{field:?}\n{report}");
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_contract_drift_is_named_and_never_rewritten() {
    let config = agent_config();
    let root = temporary_root();
    copy_assets(&root);
    let form = root.join(".github/ISSUE_TEMPLATE/idea.yml");
    fs::write(&form, "name: incomplete\n").expect("change temporary form");
    let action = root.join(".github/actions/setup-rust/action.yml");
    let changed_action = fs::read_to_string(&action)
        .expect("read temporary action")
        .replace("# ratchet:", "# missing-ratchet:");
    fs::write(&action, &changed_action).expect("change temporary action");
    let workflow = root.join(".github/workflows/ci.yml");
    let changed_workflow = fs::read_to_string(&workflow)
        .expect("read temporary workflow")
        .replace("cargo fmt --all -- --check", "cargo fmt");
    fs::write(&workflow, &changed_workflow).expect("change temporary workflow");

    let report = run_doctor(&config, &root, &FakeGitHub::matching());

    assert!(report.checks.iter().any(|check| {
        check.id == "local.asset._github_issue_template_idea_yml" && !check.passed
    }));
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "local.issue-form.idea" && !check.passed })
    );
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "local.ci.action-pins" && !check.passed })
    );
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "local.asset._github_workflows_ci_yml" && !check.passed })
    );
    assert_eq!(
        fs::read(form).expect("form stays unchanged"),
        b"name: incomplete\n"
    );
    assert!(
        fs::read_to_string(action)
            .expect("action stays unchanged")
            .contains("# missing-ratchet:")
    );
    assert!(
        fs::read_to_string(workflow)
            .expect("workflow stays unchanged")
            .contains("cargo fmt\n")
    );
    fs::remove_dir_all(root).expect("remove temporary tree");
}

#[derive(Debug)]
enum Mutation {
    Label(&'static str, Value),
    Ruleset(&'static [&'static str], Value),
    PullRequest(&'static str, Value),
    StatusCheck(&'static str, Value),
    RequiredContext(&'static str),
    RemoveRule(&'static str),
    Repository(&'static str, Value),
    Actions(&'static str, Value),
}

impl Mutation {
    fn apply(&self, github: &mut FakeGitHub) {
        match self {
            Self::Label(field, value) => {
                let label = github
                    .responses
                    .get_mut(LABELS)
                    .expect("labels")
                    .iter_mut()
                    .flat_map(|page| page.as_array_mut().expect("label list"))
                    .find(|label| label["name"] == "needs-spec")
                    .expect("managed label");
                label[field] = value.clone();
            }
            Self::Ruleset(path, value) => {
                set_path(
                    &mut github.responses.get_mut(RULESET).expect("ruleset")[0],
                    path,
                    value.clone(),
                );
            }
            Self::PullRequest(field, value) => {
                set_rule_parameter(
                    &mut github.responses.get_mut(RULESET).expect("ruleset")[0],
                    "pull_request",
                    field,
                    value.clone(),
                );
            }
            Self::StatusCheck(field, value) => {
                set_rule_parameter(
                    &mut github.responses.get_mut(RULESET).expect("ruleset")[0],
                    "required_status_checks",
                    field,
                    value.clone(),
                );
            }
            Self::RequiredContext(context) => {
                let checks = rule_parameters(
                    &mut github.responses.get_mut(RULESET).expect("ruleset")[0],
                    "required_status_checks",
                );
                checks["required_status_checks"][0]["context"] = json!(context);
            }
            Self::RemoveRule(kind) => {
                let rules = github.responses.get_mut(RULESET).expect("ruleset")[0]["rules"]
                    .as_array_mut()
                    .expect("rules");
                rules.retain(|rule| rule["type"] != *kind);
            }
            Self::Repository(field, value) => {
                github.responses.get_mut(REPOSITORY).expect("repository")[0][field] = value.clone();
            }
            Self::Actions(field, value) => {
                github.responses.get_mut(ACTIONS).expect("Actions")[0][field] = value.clone();
            }
        }
    }
}

fn rule_parameters<'a>(ruleset: &'a mut Value, kind: &str) -> &'a mut Value {
    let rules = ruleset["rules"].as_array_mut().expect("rules");
    let rule = rules
        .iter_mut()
        .find(|rule| rule["type"] == kind)
        .expect("rule");
    &mut rule["parameters"]
}

fn set_rule_parameter(ruleset: &mut Value, kind: &str, field: &str, value: Value) {
    rule_parameters(ruleset, kind)[field] = value;
}

fn set_path(value: &mut Value, path: &[&str], new_value: Value) {
    let (last, parents) = path.split_last().expect("non-empty JSON path");
    let parent = parents.iter().fold(value, |parent, key| &mut parent[*key]);
    parent[*last] = new_value;
}

fn copy_assets(root: &Path) {
    for module in builtin_modules() {
        for asset in module.assets {
            let path = root.join(asset.output_path);
            fs::create_dir_all(path.parent().expect("asset parent")).expect("asset directory");
            fs::write(path, asset.contents).expect("copy module asset");
        }
    }
    native_project::rust_cli(root);
    write_factory_resources(&agent_config(), root);
}

/// Write the managed pin only when an agent module requires it.
fn write_compiler_pin(config: &FactoryConfig, root: &Path) {
    if !(config.modules.intake.enabled()
        || config.modules.build_cloud.enabled()
        || config.modules.issue_management.enabled())
    {
        let _ = fs::remove_file(root.join("mise.toml"));
        let _ = fs::remove_file(root.join("factory/managed-files.json"));
        return;
    }
    fs::write(
        root.join("mise.toml"),
        "[tools]\n# Managed by Acme. The agent modules require this gh-aw version.\n\
         \"github:github/gh-aw\" = { version = \"1.4.8\", bin = \"gh-aw\" }\n\
         # Managed by Acme. The enabled agent modules require this version.\n\
         actionlint = \"1.7.12\"\n",
    )
    .unwrap();
    let record = json!({
        "format_version": 2,
        "acme_version": env!("CARGO_PKG_VERSION"),
        "entries": [],
        "settings": [{
            "owner": "toolchain",
            "setting": "actionlint",
            "path": "mise.toml",
            "key": ["tools", "actionlint"],
            "last_value": "1.7.12"
        }, {
            "owner": "toolchain",
            "setting": "gh-aw",
            "path": "mise.toml",
            "key": ["tools", "github:github/gh-aw"],
            "last_value": "1.4.8"
        }]
    });
    fs::create_dir_all(root.join("factory")).unwrap();
    fs::write(root.join("factory/managed-files.json"), record.to_string()).unwrap();
}

fn write_factory_resources(config: &FactoryConfig, root: &Path) {
    use acme::render::TemplateInputs;
    let Ok(mut m2) = FactoryConfig::from_toml(&shared_config::document(config)) else {
        return;
    };
    m2.modules.intake.disable();
    m2.modules.build_cloud.disable();
    let rendered = temporary_root();
    if acme::render::render_to_directory_with_compiled_inputs(&m2, root, &rendered, None).is_ok() {
        copy_dir(&rendered, root);
    }
    if rendered.exists() {
        fs::remove_dir_all(rendered).unwrap();
    }
    write_compiler_pin(config, root);
    let Ok(plan) = acme::render::build_render_plan(config) else {
        return;
    };
    for output in plan.outputs {
        let contents = match output.inputs {
            TemplateInputs::Labels { labels } => {
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::to_value(labels).unwrap()).unwrap()
                )
            }
            TemplateInputs::IssueFormPolicy {
                blank_issues_enabled,
            } => format!("blank_issues_enabled: {blank_issues_enabled}\n"),
            _ => continue,
        };
        let path = root.join(output.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

fn temporary_root() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().canonicalize().unwrap().join(format!(
        "acme-doctor-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

struct RepairGitHub {
    state: RefCell<FakeGitHub>,
    writes: RefCell<Vec<(GitHubMethod, String, Value)>>,
    fail_write: Option<usize>,
    ignore_writes: bool,
    fail_verification: bool,
}

impl RepairGitHub {
    fn matching() -> Self {
        let mut state = FakeGitHub::matching();
        let repository = &mut state.responses.get_mut(REPOSITORY).expect("repository")[0];
        repository["full_name"] = json!("tylerbutler/acme");
        repository["permissions"] = json!({"admin": true});
        repository["has_discussions"] = json!(true);
        state.responses.insert(
            RULESETS.to_owned(),
            vec![json!([{"id": 6, "name": "unmanaged"}, {"id": 7, "name": "main"}])],
        );
        Self {
            state: RefCell::new(state),
            writes: RefCell::new(Vec::new()),
            fail_write: None,
            ignore_writes: false,
            fail_verification: false,
        }
    }

    fn fix(&self, root: Option<&Path>) -> acme::DoctorReport {
        let config = agent_config();
        let fixture = AgentFixture::new(&config);
        let compiled = fixture.compiled();
        fixture.adopt(&config, &compiled);
        run_doctor_fix_with_compiled_inputs(
            &config,
            root.unwrap_or(&fixture.root),
            self,
            Some("tylerbutler/acme"),
            Some(&compiled),
        )
    }
}

#[test]
fn repairs_use_only_labels_required_by_selected_responsibilities() {
    let mut config = agent_config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    config.modules.issue_forms = acme::config::Module::Absent;
    let fixture = AgentFixture::new(&config);
    let github = RepairGitHub::matching();
    github
        .state
        .borrow_mut()
        .responses
        .insert(LABELS.into(), vec![json!([])]);
    let report = run_doctor_fix(&config, &fixture.root, &github, Some("tylerbutler/acme"));
    assert!(report.is_success(), "{report}");
    let writes = github.writes.borrow();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, GitHubMethod::Post);
    assert_eq!(writes[0].1, "repos/tylerbutler/acme/labels");
    assert_eq!(writes[0].2["name"], "needs-human-review");
}

impl GitHubTransport for RepairGitHub {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        if self.fail_verification && !self.writes.borrow().is_empty() {
            return Err(GitHubError::ApiFailure);
        }
        self.state.borrow().get(endpoint)
    }

    fn write(&self, method: GitHubMethod, endpoint: &str, body: &Value) -> Result<(), GitHubError> {
        self.writes
            .borrow_mut()
            .push((method, endpoint.to_owned(), body.clone()));
        if self.fail_write == Some(self.writes.borrow().len()) {
            return Err(GitHubError::PermissionDenied);
        }
        if self.ignore_writes {
            return Ok(());
        }
        let mut state = self.state.borrow_mut();
        match (method, endpoint) {
            (GitHubMethod::Patch, REPOSITORY) | (GitHubMethod::Put, ACTIONS) => {
                let object = &mut state.responses.get_mut(endpoint).expect("settings")[0];
                for (field, value) in body.as_object().expect("settings patch") {
                    object[field] = value.clone();
                }
            }
            (GitHubMethod::Put, RULESET) => {
                state
                    .responses
                    .insert(RULESET.to_owned(), vec![body.clone()]);
            }
            (GitHubMethod::Post, "repos/tylerbutler/acme/rulesets") => {
                state.responses.insert(
                    RULESETS.to_owned(),
                    vec![json!([{"id": 6, "name": "unmanaged"}, {"id": 7, "name": "main"}])],
                );
                state
                    .responses
                    .insert(RULESET.to_owned(), vec![body.clone()]);
            }
            (GitHubMethod::Post, "repos/tylerbutler/acme/labels") => {
                let labels = state.responses.get_mut(LABELS).expect("labels")[0]
                    .as_array_mut()
                    .expect("labels array");
                if labels.iter().any(|label| {
                    label["name"]
                        .as_str()
                        .expect("label name")
                        .eq_ignore_ascii_case(body["name"].as_str().expect("new label name"))
                }) {
                    return Err(GitHubError::ApiFailure);
                }
                labels.push(body.clone());
            }
            (GitHubMethod::Patch, endpoint)
                if endpoint.eq_ignore_ascii_case("repos/tylerbutler/acme/labels/needs-spec") =>
            {
                let label = state
                    .responses
                    .get_mut(LABELS)
                    .expect("labels")
                    .iter_mut()
                    .flat_map(|page| page.as_array_mut().expect("labels array"))
                    .find(|label| {
                        label["name"]
                            .as_str()
                            .expect("label name")
                            .eq_ignore_ascii_case("needs-spec")
                    })
                    .expect("managed label");
                for (field, value) in body.as_object().expect("label patch") {
                    label[if field == "new_name" { "name" } else { field }] = value.clone();
                }
            }
            _ => panic!("unbounded write: {method:?} {endpoint} {body}"),
        }
        Ok(())
    }
}

#[test]
fn agent_drift_never_adds_repairs_to_the_existing_bounded_plan() {
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    fs::write(
        fixture.root.join(".github/workflows/intake.md"),
        "unsafe change",
    )
    .unwrap();
    fs::write(
        fixture.root.join(".github/workflows/build-cloud.lock.yml"),
        "unsafe lock",
    )
    .unwrap();
    fs::write(
        fixture.root.join("scripts/check-build-approval.py"),
        "unsafe helper",
    )
    .unwrap();
    let github = RepairGitHub::matching();
    {
        let mut state = github.state.borrow_mut();
        Mutation::Label("color", json!("000000")).apply(&mut state);
        state.responses.get_mut(INTAKE_STATE).unwrap()[0]["state"] = json!("disabled_manually");
        state.responses.get_mut(BUILD_STATE).unwrap()[0]["state"] = json!("disabled_manually");
        set_gate(&mut state, WORKFLOW_GATE, "false");
        set_gate(&mut state, ASSIGNMENT_GATE, "false");
        state.responses.insert(
            SECRETS.to_owned(),
            vec![json!({"total_count": 0, "secrets": []})],
        );
    }
    let report = run_doctor_fix_with_compiled_inputs(
        &config,
        &fixture.root,
        &github,
        Some("tylerbutler/acme"),
        Some(&compiled),
    );
    assert!(!report.is_success());
    assert!(check(&report, "github.label.needs_spec").passed);
    assert!(
        check(&report, "local.agent.compiled-inputs").passed,
        "post-fix checks retain reviewed inputs"
    );
    assert_eq!(
        *github.writes.borrow(),
        [(
            GitHubMethod::Patch,
            format!("{REPOSITORY}/labels/needs-spec"),
            json!({"color": "D4C5F9"})
        )]
    );
    for endpoint in [INTAKE_STATE, BUILD_STATE, SECRETS] {
        assert_eq!(
            github
                .state
                .borrow()
                .calls
                .borrow()
                .iter()
                .filter(|call| *call == endpoint)
                .count(),
            2,
            "fresh metadata checks: {endpoint}"
        );
    }
    assert_eq!(
        fs::read_to_string(fixture.root.join("scripts/check-build-approval.py")).unwrap(),
        "unsafe helper"
    );
}

#[test]
fn fix_revalidates_supplied_compiled_inputs_after_a_write() {
    struct ChangingReview {
        github: RepairGitHub,
        record: PathBuf,
    }
    impl GitHubTransport for ChangingReview {
        fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
            self.github.get(endpoint)
        }

        fn write(
            &self,
            method: GitHubMethod,
            endpoint: &str,
            body: &Value,
        ) -> Result<(), GitHubError> {
            self.github.write(method, endpoint, body)?;
            fs::write(&self.record, "{}").unwrap();
            Ok(())
        }
    }
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let github = ChangingReview {
        github: RepairGitHub::matching(),
        record: compiled.join("compiled-workflows.json"),
    };
    Mutation::Label("color", json!("000000")).apply(&mut github.github.state.borrow_mut());
    let report = run_doctor_fix_with_compiled_inputs(
        &config,
        &fixture.root,
        &github,
        Some("tylerbutler/acme"),
        Some(&compiled),
    );
    assert!(
        !check(&report, "local.agent.compiled-inputs").passed,
        "{report}"
    );
    assert!(check(&report, "github.label.needs_spec").passed);
    assert_eq!(github.github.writes.borrow().len(), 1);
}

#[test]
fn old_fix_wrapper_keeps_the_no_input_failure_after_bounded_repairs() {
    let config = agent_config();
    let github = RepairGitHub::matching();
    Mutation::Label("color", json!("000000")).apply(&mut github.state.borrow_mut());
    let report = run_doctor_fix(
        &config,
        &AgentFixture::new(&config).root,
        &github,
        Some("tylerbutler/acme"),
    );
    assert!(!check(&report, "local.agent.compiled-inputs").passed);
    assert!(check(&report, "github.label.needs_spec").passed);
    assert_eq!(github.writes.borrow().len(), 1);
}

#[test]
fn fix_repairs_each_supported_setting_and_second_fix_is_a_no_op() {
    for (_, mutation) in label_mutations()
        .into_iter()
        .chain(ruleset_mutations())
        .chain(pull_request_mutations())
        .chain(status_check_mutations())
        .chain(repository_mutations())
    {
        let github = RepairGitHub::matching();
        mutation.apply(&mut github.state.borrow_mut());

        let report = github.fix(None);
        assert!(report.is_success(), "{mutation:?}\n{report}");
        assert_eq!(github.writes.borrow().len(), 1, "{mutation:?}");
        let report = github.fix(None);
        assert!(report.is_success(), "{report}");
        assert_eq!(github.writes.borrow().len(), 1, "second fix wrote state");
    }
}

#[test]
fn label_hex_color_case_is_not_drift_and_needs_no_write() {
    let github = RepairGitHub::matching();
    Mutation::Label("color", json!("d4c5f9")).apply(&mut github.state.borrow_mut());
    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let report = run_doctor_with_compiled_inputs(&config, &fixture.root, &github, Some(&compiled));
    assert!(report.is_success(), "{report}");
    let report = github.fix(None);
    assert!(report.is_success(), "{report}");
    assert!(github.writes.borrow().is_empty());
}

#[test]
fn fix_preserves_unrelated_resources_and_only_patches_drifted_settings() {
    let github = RepairGitHub::matching();
    {
        let mut state = github.state.borrow_mut();
        Mutation::Label("color", json!("000000")).apply(&mut state);
        Mutation::Repository("has_wiki", json!(true)).apply(&mut state);
        Mutation::Actions("default_workflow_permissions", json!("write")).apply(&mut state);
    }
    let before = github.state.borrow().responses.clone();
    let config = agent_config();
    assert!(!run_doctor(&config, &AgentFixture::new(&config).root, &github).is_success());
    assert!(
        github.writes.borrow().is_empty(),
        "read-only doctor wrote state"
    );

    let report = github.fix(None);
    assert!(report.is_success(), "{report}");
    let writes = github.writes.borrow();
    assert_eq!(writes.len(), 3);
    assert!(writes.contains(&(
        GitHubMethod::Patch,
        REPOSITORY.to_owned(),
        json!({"has_wiki": false})
    )));
    assert!(writes.contains(&(
        GitHubMethod::Put,
        ACTIONS.to_owned(),
        json!({"default_workflow_permissions": "read"})
    )));
    let after = &github.state.borrow().responses;
    assert_eq!(after[RULESETS], before[RULESETS]);
    assert_eq!(after[RULESET], before[RULESET]);
    assert_eq!(after[REPOSITORY][0]["has_discussions"], json!(true));
    assert_eq!(
        after[LABELS][0].as_array().expect("labels").last(),
        before[LABELS][0].as_array().expect("labels").last()
    );
}

#[test]
fn fix_creates_missing_managed_resources_without_deleting_unrelated_resources() {
    let github = RepairGitHub::matching();
    {
        let mut state = github.state.borrow_mut();
        state.responses.get_mut(LABELS).expect("labels")[0]
            .as_array_mut()
            .expect("labels")
            .retain(|label| label["name"] != "needs-spec");
        state.responses.insert(
            RULESETS.to_owned(),
            vec![json!([{"id": 6, "name": "unmanaged"}])],
        );
    }
    let report = github.fix(None);
    assert!(report.is_success(), "{report}");
    let writes = github.writes.borrow();
    assert_eq!(writes.len(), 2);
    assert!(
        writes
            .iter()
            .all(|(method, _, _)| *method == GitHubMethod::Post)
    );
    assert_eq!(
        github.state.borrow().responses[RULESETS][0][0],
        json!({"id": 6, "name": "unmanaged"})
    );
}

#[test]
fn fix_validates_the_whole_plan_before_any_write() {
    for (endpoint, response) in [
        (
            REPOSITORY,
            json!({"full_name": "other/repo", "permissions": {"admin": true}}),
        ),
        (
            REPOSITORY,
            json!({"full_name": "tylerbutler/acme", "permissions": {"admin": false}}),
        ),
        (REPOSITORY, json!({"full_name": "tylerbutler/acme"})),
        (
            RULESETS,
            json!([{"id": 7, "name": "main"}, {"id": 8, "name": "main"}]),
        ),
        (RULESETS, json!([{"name": "main"}])),
        (RULESETS, json!({"unexpected": "not an array"})),
        (ACTIONS, json!({"unexpected": "not settings"})),
    ] {
        let github = RepairGitHub::matching();
        {
            let mut state = github.state.borrow_mut();
            Mutation::Label("color", json!("000000")).apply(&mut state);
            state.responses.insert(endpoint.to_owned(), vec![response]);
        }
        let report = github.fix(None);
        assert!(!report.is_success(), "{endpoint}\n{report}");
        assert!(github.writes.borrow().is_empty(), "{endpoint}\n{report}");
    }
}

#[test]
fn fix_blocks_conflicting_checkout_identity_without_contacting_github() {
    let github = RepairGitHub::matching();
    let config = agent_config();
    let report = run_doctor_fix(
        &config,
        &AgentFixture::new(&config).root,
        &github,
        Some("other/repo"),
    );
    assert!(!report.is_success());
    assert!(report.to_string().contains("repair.plan"));
    assert!(github.writes.borrow().is_empty());
    assert!(github.state.borrow().calls.borrow().is_empty());
}

#[test]
fn fix_authentication_and_api_failures_never_write() {
    for error in [
        GitHubError::AuthenticationRequired,
        GitHubError::PermissionDenied,
        GitHubError::ApiFailure,
    ] {
        let github = RepairGitHub::matching();
        github.state.borrow_mut().error = Some(error);
        let report = github.fix(None);
        assert!(!report.is_success(), "{report}");
        assert!(github.writes.borrow().is_empty());
    }
}

#[test]
fn fix_reports_partial_application_and_rechecks_after_write_failure() {
    let mut github = RepairGitHub::matching();
    github.fail_write = Some(2);
    {
        let mut state = github.state.borrow_mut();
        Mutation::Label("color", json!("000000")).apply(&mut state);
        Mutation::Repository("has_wiki", json!(true)).apply(&mut state);
        Mutation::Actions("default_workflow_permissions", json!("write")).apply(&mut state);
    }
    let report = github.fix(None);
    assert!(!report.is_success(), "{report}");
    assert_eq!(
        github.writes.borrow().len(),
        2,
        "stop after the first failed write"
    );
    let text = report.to_string();
    assert!(text.contains("repair.apply"));
    assert!(text.contains("1 of 3"));
    assert!(text.contains("rollback"));
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "github.label.needs_spec" && check.passed })
    );
    assert!(report.checks.iter().any(|check| {
        check.id == "github.actions-defaults.default_workflow_permissions" && !check.passed
    }));
}

#[test]
fn fix_does_not_trust_successful_writes_without_verification() {
    let mut github = RepairGitHub::matching();
    github.ignore_writes = true;
    Mutation::Label("color", json!("000000")).apply(&mut github.state.borrow_mut());
    let report = github.fix(None);
    assert!(!report.is_success(), "{report}");
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "github.label.needs_spec" && !check.passed })
    );
}

#[test]
fn fix_leaves_local_drift_manual() {
    let root = temporary_root();
    copy_assets(&root);
    let form = root.join(".github/ISSUE_TEMPLATE/idea.yml");
    fs::write(&form, "name: incomplete\n").expect("change form");
    let github = RepairGitHub::matching();
    Mutation::Label("color", json!("000000")).apply(&mut github.state.borrow_mut());
    let report = github.fix(Some(&root));
    assert!(!report.is_success(), "{report}");
    assert!(
        report
            .checks
            .iter()
            .any(|check| { check.id == "github.label.needs_spec" && check.passed })
    );
    assert_eq!(
        fs::read_to_string(form).expect("read form"),
        "name: incomplete\n"
    );
    assert!(report.to_string().contains("doctor does not rewrite files"));
    fs::remove_dir_all(root).expect("remove temporary tree");
}

#[test]
fn fix_handles_pagination_and_blocks_inherited_or_ambiguous_resources() {
    let github = RepairGitHub::matching();
    {
        let mut state = github.state.borrow_mut();
        let labels = state.responses.get_mut(LABELS).expect("labels");
        let second_page = labels[0].as_array_mut().expect("labels").split_off(3);
        labels.push(json!(second_page));
        state.responses.insert(
            RULESETS.to_owned(),
            vec![
                json!([{"id": 6, "name": "unmanaged"}]),
                json!([{"id": 7, "name": "main"}]),
            ],
        );
        Mutation::Label("color", json!("000000")).apply(&mut state);
    }
    let report = github.fix(None);
    assert!(report.is_success(), "{report}");
    for (endpoint, response) in [
        (
            RULESETS,
            json!([{"id": 7, "name": "main", "source_type": "Organization"}]),
        ),
        (
            LABELS,
            json!([
                {"name": "needs-spec", "color": "000000", "description": "one"},
                {"name": "needs-spec", "color": "ffffff", "description": "two"}
            ]),
        ),
        (LABELS, json!([{"color": "000000"}])),
        (RULESET, json!(null)),
    ] {
        let github = RepairGitHub::matching();
        {
            let mut state = github.state.borrow_mut();
            Mutation::Repository("has_wiki", json!(true)).apply(&mut state);
            state.responses.insert(endpoint.to_owned(), vec![response]);
        }
        let report = github.fix(None);
        assert!(!report.is_success(), "{report}");
        assert!(github.writes.borrow().is_empty(), "{report}");
    }
}

#[test]
fn fix_fails_if_fresh_verification_cannot_read_the_remote_state() {
    let mut github = RepairGitHub::matching();
    github.fail_verification = true;
    Mutation::Label("color", json!("000000")).apply(&mut github.state.borrow_mut());
    let report = github.fix(None);
    assert!(!report.is_success(), "{report}");
    assert!(report.to_string().contains("GitHub API request failed"));
    assert_eq!(github.writes.borrow().len(), 1);
}

fn git(root: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .expect("git should start");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn checkout_identity_accepts_github_origins_and_rejects_unknown_or_conflicting_origins() {
    let root = temporary_root();
    fs::create_dir_all(&root).expect("temporary root");
    assert_eq!(checkout_repository(&root).expect("no checkout"), None);
    git(&root, &["init", "--quiet"]);
    assert!(
        checkout_repository(&root).is_err(),
        "missing origin must fail closed"
    );
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/tylerbutler/acme.git",
        ],
    );
    for url in [
        "https://github.com/tylerbutler/acme.git",
        "git@github.com:tylerbutler/acme.git",
        "ssh://git@github.com/tylerbutler/acme",
    ] {
        git(&root, &["remote", "set-url", "origin", url]);
        assert_eq!(
            checkout_repository(&root)
                .expect("GitHub identity")
                .as_deref(),
            Some("tylerbutler/acme")
        );
    }
    for url in [
        "https://other.example/tylerbutler/acme.git",
        "https://github.com/tylerbutler/acme/extra",
        "https://github.com/tylerbutler/acme?query=true",
        "https://github.com.evil.example/tylerbutler/acme",
    ] {
        git(&root, &["remote", "set-url", "origin", url]);
        assert!(checkout_repository(&root).is_err(), "{url}");
    }
    git(
        &root,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/tylerbutler/acme",
        ],
    );
    git(
        &root,
        &[
            "remote",
            "set-url",
            "--add",
            "origin",
            "https://github.com/other/repo",
        ],
    );
    assert!(checkout_repository(&root).is_err());
    fs::remove_dir_all(root).expect("remove temporary root");
}

#[cfg(unix)]
fn install_fake_gh(root: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let gh = root.join("gh");
    fs::write(
        &gh,
        r#"#!/usr/bin/env python3
import json
import os
import sys

args = sys.argv[1:]
assert args[0] == "api"
assert args[args.index("--hostname") + 1] == "github.com"
endpoint = args[-1]
path = os.environ["ACME_TEST_STATE"]
with open(path) as source:
    state = json.load(source)
if "--method" not in args:
    assert "--paginate" in args and "--slurp" in args
    print(json.dumps(state[endpoint]))
else:
    assert args[args.index("--method") + 1] == "PATCH"
    assert args[args.index("--input") + 1] == "-"
    assert endpoint == "repos/tylerbutler/acme/labels/needs-spec"
    body = json.load(sys.stdin)
    assert body == {"color": "D4C5F9"}
    for label in state["repos/tylerbutler/acme/labels?per_page=100"][0]:
        if label["name"] == "needs-spec":
            label.update(body)
    with open(path, "w") as target:
        json.dump(state, target)
    with open(path + ".writes", "a") as log:
        log.write(endpoint + "\n")
"#,
    )
    .expect("write fake gh");
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("fake gh executable");
    for tool in ["gh-aw", "actionlint"] {
        let path = root.join(tool);
        fs::write(&path, "#!/usr/bin/env python3\nimport os\nfrom pathlib import Path\nPath(os.environ['ACME_TEST_STATE'] + '.compiler-called').touch()\nraise SystemExit(99)\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn cli_uses_explicit_bounded_writes_and_verifies_with_a_fake_gh_process() {
    use std::process::Command;

    let config = agent_config();
    let fixture = AgentFixture::new(&config);
    let approved = shared_config::with_foreign(&shared_config::document(&config));
    fs::write(fixture.root.join("factory.toml"), &approved).unwrap();
    fs::create_dir_all(fixture.root.join("factory")).unwrap();
    fs::write(fixture.root.join("factory/factory.toml"), &approved).unwrap();
    let compiled = fixture.compiled();
    fixture.adopt(&config, &compiled);
    let root = fixture.root.clone();
    git(&root, &["init", "--quiet"]);
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            "git@github.com:tylerbutler/acme.git",
        ],
    );
    let github = RepairGitHub::matching();
    Mutation::Label("color", json!("000000")).apply(&mut github.state.borrow_mut());
    let state_path = root.join("state.json");
    fs::write(
        &state_path,
        serde_json::to_vec(&github.state.borrow().responses).expect("state JSON"),
    )
    .expect("write fake state");
    install_fake_gh(&root);
    let paths = std::env::join_paths(std::iter::once(root.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").expect("PATH"),
    )))
    .expect("test PATH");
    let invoke = |fix: bool, explicit: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_acme"));
        command
            .current_dir(&root)
            .env("PATH", &paths)
            .env("ACME_TEST_STATE", &state_path)
            .arg("doctor")
            .arg("--compiled-inputs")
            .arg(&compiled);
        if explicit {
            command.arg("--config").arg(root.join("factory.toml"));
        }
        if fix {
            command.arg("--fix");
        }
        command.output().expect("acme should start")
    };
    let output = invoke(false, true);
    assert!(!output.status.success());
    assert!(!root.join("state.json.writes").exists());
    for _ in 0..2 {
        let output = invoke(true, true);
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("PASS github.label.needs_spec"));
    }
    for explicit in [false, true] {
        let output = invoke(false, explicit);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("foreign-only-marker"));
        for path in ["factory.toml", "factory/factory.toml"] {
            assert_eq!(fs::read(root.join(path)).unwrap(), approved.as_bytes());
        }
    }
    assert!(!root.join("state.json.compiler-called").exists());
    assert_eq!(
        fs::read_to_string(root.join("state.json.writes"))
            .expect("write log")
            .lines()
            .count(),
        1
    );

    git(
        &root,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/other/repo",
        ],
    );
    let output = invoke(true, true);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("conflicts with the checkout"));
}
