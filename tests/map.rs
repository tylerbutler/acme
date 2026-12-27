#[path = "support/shared_config.rs"]
mod shared_config;

use acme::{FactoryConfig, config::Module};
use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const FULL: &str = include_str!("fixtures/factory-cargo-dist.toml");
const EXISTING: &str = include_str!("fixtures/factory-v1-no-agents.toml");

fn run(source: &str, args: &[&str]) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "acme-map-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    fs::write(root.join("approved.toml"), source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&root)
        .env("PATH", "")
        .args(["map", "--config", "approved.toml"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(root.join("approved.toml")).unwrap(),
        source
    );
    fs::remove_dir_all(root).unwrap();
    output
}

fn map(source: &str, args: &[&str]) -> String {
    let output = run(source, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains('\x1b'));
    text
}

#[test]
fn overview_groups_selected_inputs_and_outputs_without_internal_providers() {
    let text = map(FULL, &[]);
    assert_eq!(text, map(FULL, &[]));
    assert!(text.contains("8 modules enabled"));
    assert!(text.contains("Not verified against GitHub"));
    let rows: Vec<_> = text.lines().filter(|line| line.contains('→')).collect();
    assert_eq!(rows.len(), 8, "{text}");
    for (row, parts) in rows.iter().zip([
        ["Contributor", "Issue forms", "New issue"],
        ["admin", "Intake", "Triage"],
        ["Issue", "Spec", "scope"],
        ["ready-for-agent", "Build-cloud", "assignment"],
        ["PR", "CI", "Check results"],
        ["checks", "Merge", "Merged"],
        ["fragments", "Release intent", "Release PR"],
        ["Merged release PR", "Release", "handoff off"],
    ]) {
        let cells: Vec<_> = row.split('→').collect();
        assert_eq!(cells.len(), 3);
        for (cell, part) in cells.iter().zip(parts) {
            assert!(cell.contains(part), "{part:?} missing from {row}");
        }
    }
    for label in [
        "[human]",
        "[agent]",
        "[auto]",
        "Rust",
        "Changie",
        "cargo-dist",
    ] {
        assert!(text.contains(label), "{text}");
    }
    assert!(!text.contains("Gate:"));
}

#[test]
fn existing_ci_reports_project_ownership_not_generated_triggers() {
    let text = map(EXISTING, &["--details"]);
    assert!(text.contains("owner/project"));
    assert!(text.contains("2 modules enabled"));
    assert!(text.contains("Existing CI"));
    assert!(text.contains("required-ci-and-resolved-threads"));
    assert!(text.contains("ci, ruleset"));
    for absent in ["Intake", "Release intent", "push to main", "merge group"] {
        assert!(!text.contains(absent), "{text}");
    }
    assert_eq!(
        map(EXISTING, &["--module", "CI"]),
        map(EXISTING, &["--module", "ci"])
    );
}

#[test]
fn non_main_trellis_intent_requires_manual_dispatch_on_the_selected_branch() {
    let source = format!(
        "{EXISTING}
[acme.modules.release_intent]
enabled = true
implementation = 'trellis'
[acme.modules.release_intent.trellis]
release_mode = 'git_only'
base_branch = 'stable'
"
    );
    let text = map(&source, &["--module", "release_intent"]);
    assert!(text.contains("Trellis"));
    assert!(text.contains("Manual run on stable"));
    assert!(!text.contains("Push"));
}

#[test]
fn module_focus_shows_trigger_and_prerequisites_not_other_modules_or_secrets() {
    let text = map(FULL, &["--module", "build_cloud"]);
    for detail in [
        "Copilot",
        "ready-for-agent",
        "owner-ready-for-agent",
        "approved-spec, ci",
        "gh-aw",
    ] {
        assert!(text.contains(detail), "{text}");
    }
    assert_eq!(text.lines().filter(|line| line.contains('→')).count(), 1);
    assert!(!text.contains("GH_PAT"));
    assert_eq!(text, map(FULL, &["--module", "build-cloud", "--details"]));
}

#[test]
fn details_show_only_the_selected_release_tools_and_handoff() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    let acme::config::ReleaseSettings::CargoDist { cargo_dist } =
        &mut config.modules.release.as_mut().unwrap().settings
    else {
        panic!("expected the cargo-dist fixture");
    };
    cargo_dist.automatic_handoff_enabled = true;
    let text = map(&shared_config::document(&config), &["--details"]);
    assert!(text.contains("changie ="));
    assert!(text.contains("cargo-dist ="));
    assert!(!text.contains("trellis"));
    assert!(!text.contains("handoff off"));
}

#[test]
fn disabled_retained_and_absent_modules_do_not_supply_active_settings() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.modules.build_cloud.disable();
    config.modules.intake = Module::Absent;
    let source = shared_config::document(&config);
    let text = map(&source, &["--all", "--details"]);
    assert!(text.contains("6 modules enabled"));
    for name in [
        "Build-cloud",
        "Intake",
        "Issue management",
        "Review",
        "Holdout",
        "Build-local",
        "Ops",
    ] {
        assert!(
            text.lines()
                .any(|line| line.contains(name) && line.contains("[off]")),
            "{text}"
        );
    }
    assert!(!text.contains("Copilot"));
    let focused = map(&source, &["--module", "build_cloud"]);
    assert!(focused.contains("[off]"));
    assert!(!focused.contains("assignment"));
}

#[test]
fn configured_agent_inputs_and_gates_follow_the_selected_settings() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    let intake = config.modules.intake.as_mut().unwrap();
    intake.roles = vec!["write".into()];
    intake.staged = true;
    intake.workflow_enabled = false;
    let text = map(&shared_config::document(&config), &["--module", "intake"]);
    assert!(text.contains("write"));
    assert!(!text.contains("admin"));
    assert!(text.contains("staged"));
    assert!(text.contains("workflow off"));
}

#[test]
fn disabled_assignment_takes_precedence_over_staging() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    let build = config.modules.build_cloud.as_mut().unwrap();
    build.staged = true;
    build.assignment_enabled = false;
    let text = map(&shared_config::document(&config), &[]);
    let row = text
        .lines()
        .find(|line| line.contains("Build-cloud"))
        .unwrap();
    assert!(row.contains("Assignment off"), "{row}");
}

#[test]
fn inspecting_bootstrap_selection_does_not_authorize_release_preparation() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.toolchain.acme.bootstrap = true;
    config.toolchain.acme.version = "HEAD".into();
    let text = map(&shared_config::document(&config), &[]);
    assert!(text.contains("Changie") && text.contains("cargo-dist"));
    let error = acme::render::build_render_plan(&config).unwrap_err();
    assert!(error.to_string().contains("non-bootstrap"));
}

#[test]
fn invalid_config_missing_provider_and_unknown_module_fail_without_partial_output() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.modules.spec.disable();
    for (output, reason) in [
        (run("invalid", &[]), "invalid TOML"),
        (run(&shared_config::document(&config), &[]), "approved-spec"),
        (run(FULL, &["--module", "typo"]), "typo"),
    ] {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(reason), "{error}");
    }
}
