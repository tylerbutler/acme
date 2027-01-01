#[path = "support/shared_config.rs"]
mod shared_config;

use acme::{FactoryConfig, config::Module};
use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const FULL: &str = include_str!("fixtures/factory-cargo-dist.toml");
const EXISTING: &str = include_str!("fixtures/factory-v2-no-agents.toml");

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
    assert_eq!(text, map(FULL, &["--format", "text"]));
    assert!(text.contains("8 modules enabled"));
    assert!(text.contains("Not verified against GitHub"));
    let rows: Vec<_> = text.lines().filter(|line| line.contains('→')).collect();
    assert_eq!(rows.len(), 8, "{text}");
    for (row, parts) in rows.iter().zip([
        ["Selected module", "Toolchain", "native Mise pins"],
        ["Contributor", "Issue forms", "New issue"],
        ["admin", "Intake", "Triage"],
        ["ready-for-agent", "Build-cloud", "assignment"],
        ["PR", "CI", "Check results"],
        ["checks", "Merge", "Merged"],
        ["fragments", "Release intent", "Release PR"],
        ["Merged release PR", "Release", "handoff"],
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
fn review_has_an_independent_advisory_handoff() {
    let source = format!(
        "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"example/project\"\n\
         [acme.modules.review]\nenabled = true\n\
         [acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\n",
        env!("CARGO_PKG_VERSION")
    );
    let text = map(&source, &["--module", "review"]);
    for detail in ["Review", "Copilot", "[agent]", "Advisory review findings"] {
        assert!(text.contains(detail), "{text}");
    }
    let graph = map(&source, &["--format", "mermaid"]);
    assert!(graph.contains("pr --> review"), "{graph}");
    assert!(graph.contains("review --> review_findings"), "{graph}");
    assert!(!graph.contains("merge"), "{graph}");
    let disabled = source.replace("enabled = true", "enabled = false");
    assert!(!map(&disabled, &[]).contains("Review"));
    assert!(map(&disabled, &["--module", "review"]).contains("[off]"));
}

#[test]
fn spec_issues_links_a_spec_to_an_issue() {
    let config = format!("{EXISTING}\n[acme.modules.spec_issues]\nenabled = true\n");
    let text = map(&config, &[]);
    let row = text
        .lines()
        .find(|line| line.contains("Spec issues"))
        .unwrap();
    for part in ["Spec PR", "[auto]", "Implementation issue links"] {
        assert!(row.contains(part), "{row}");
    }
    let graph = map(&config, &["--format", "mermaid"]);
    assert!(graph.contains("--> spec_issues"), "{graph}");
    assert!(graph.contains("spec_issues --> issue"), "{graph}");
}

#[test]
fn mermaid_connects_work_products_not_installation_dependencies() {
    let graph = map(FULL, &["--format", "mermaid"]);
    assert_eq!(graph, map(FULL, &["--format", "mermaid"]));
    assert!(graph.starts_with("flowchart TB\n"));
    for handoff in [
        "issue_forms --> issue",
        "issue -->|\"New issue by admin\"| intake",
        "intake -.->|\"Triage\"| issue",
        "issue -->|\"Owner adds ready-for-agent\"| build_cloud",
        "build_cloud --> builder",
        "builder --> pr",
        "pr --> ci",
        "ci -->|\"Required checks pass\"| merge",
        "merge --> main",
        "main -->|\"Changie fragments\"| release_intent",
        "release_intent --> release_pr",
        "release_pr --> release_merge",
        "release_merge --> release",
        "cargo-dist",
        "Not verified against GitHub",
    ] {
        assert!(graph.contains(handoff), "missing {handoff}: {graph}");
    }
    for absent in [
        "ci --> build_cloud",
        "intake --> build_cloud",
        "issue --> spec",
        "Gate:",
        "GH_PAT",
        "```",
    ] {
        assert!(!graph.contains(absent), "{graph}");
    }
}

#[test]
fn mermaid_existing_ci_and_empty_factories_do_not_invent_work() {
    let graph = map(EXISTING, &["--format", "mermaid"]);
    assert!(graph.contains("Existing CI") && graph.contains("Human merge"));
    assert_eq!(graph.matches("-->").count(), 3, "{graph}");
    for absent in ["Copilot", "Intake", "Release", "Rust", "GitHub Actions"] {
        assert!(!graph.contains(absent), "{graph}");
    }
    let mut config = FactoryConfig::from_toml(EXISTING).unwrap();
    config.modules.merge.disable();
    config.modules.ci.disable();
    let empty = map(&shared_config::document(&config), &["--format", "mermaid"]);
    assert!(
        empty.contains("No enabled modules") && !empty.contains("-->"),
        "{empty}"
    );
}

#[test]
fn mermaid_disabled_modules_do_not_connect_to_the_active_flow() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    config.modules.release.disable();
    let graph = map(
        &shared_config::document(&config),
        &["--format", "mermaid", "--all"],
    );
    for state in [
        "Intake [off]",
        "Build-cloud [off]",
        "Release [off]",
        "Issue management [off]",
    ] {
        assert!(graph.contains(state), "{graph}");
    }
    for absent in ["builder", "release_merge", "Triage", "Copilot assignment"] {
        assert!(!graph.contains(absent), "{graph}");
    }
    for line in graph.lines().filter(|line| line.contains("->")) {
        assert!(
            !line
                .split_whitespace()
                .any(|id| matches!(id, "intake" | "build_cloud" | "release")),
            "{line}"
        );
    }
    let off = map(
        &shared_config::document(&config),
        &["--format", "mermaid", "--module", "build_cloud"],
    );
    assert!(off.contains("Build-cloud [off]") && !off.contains("Copilot") && !off.contains("-->"));
}

#[test]
fn mermaid_build_handoff_does_not_require_forms_intake_or_spec() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.modules.intake.disable();
    config.modules.issue_forms.disable();
    config.modules.release_intent.disable();
    config.modules.release.disable();
    let graph = map(&shared_config::document(&config), &["--format", "mermaid"]);
    for handoff in [
        "issue -->|\"Owner adds ready-for-agent\"| build_cloud",
        "build_cloud --> builder",
        "builder --> pr",
    ] {
        assert!(graph.contains(handoff), "missing {handoff}: {graph}");
    }
    for absent in ["spec", "Intake", "Issue forms"] {
        assert!(!graph.contains(absent), "{graph}");
    }
}

#[test]
fn mermaid_details_and_focus_show_the_configured_trigger_and_gate() {
    let graph = map(FULL, &["--format", "mermaid", "--module", "build_cloud"]);
    for detail in [
        "Owner adds ready-for-agent",
        "Copilot assignment",
        "owner-ready-for-agent",
        "Trigger:",
        "Gate:",
    ] {
        assert!(graph.contains(detail), "{graph}");
    }
    assert!(!graph.contains("GH_PAT") && !graph.contains("Intake"));
    let graph = map(EXISTING, &["--format", "mermaid", "--details"]);
    assert!(graph.contains("Defined by the project's existing CI"));
    assert!(!graph.contains("```") && !graph.contains("main -->"));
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
fn trellis_modules_show_the_release_pr_handoff() {
    let source = format!(
        "{EXISTING}
[acme.modules.release_intent]
enabled = true
implementation = 'trellis'
[acme.modules.release]
enabled = true
implementation = 'trellis'
"
    );
    let text = map(&source, &["--module", "release", "--details"]);
    assert!(text.contains("Trellis"), "{text}");
    assert!(text.contains("Human merges"), "{text}");
    let graph = map(&source, &["--format", "mermaid", "--details"]);
    assert!(graph.contains("Trellis changes"), "{graph}");
    assert!(graph.contains("Human merge of qualifying PR"), "{graph}");
}

#[test]
fn module_focus_shows_trigger_and_prerequisites_not_other_modules_or_secrets() {
    let text = map(FULL, &["--module", "build_cloud"]);
    for detail in [
        "Copilot",
        "ready-for-agent",
        "owner-ready-for-agent",
        "ci",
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
    let config = FactoryConfig::from_toml(FULL).unwrap();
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
    for name in ["Build-cloud", "Intake", "Issue management"] {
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
    let text = map(&shared_config::document(&config), &["--module", "intake"]);
    assert!(text.contains("write"));
    assert!(!text.contains("admin"));
    assert!(!text.contains("staged"));
    assert!(!text.contains("workflow off"));
}

#[test]
fn selected_build_cloud_reports_its_assignment_contract() {
    let config = FactoryConfig::from_toml(FULL).unwrap();
    let text = map(&shared_config::document(&config), &[]);
    let row = text
        .lines()
        .find(|line| line.contains("Build-cloud"))
        .unwrap();
    assert!(row.contains("assignment"), "{row}");
    assert!(!row.contains(" off"), "{row}");
}

#[test]
fn inspecting_another_version_does_not_authorize_rendering() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.version = "999.0.0".into();
    let text = map(&shared_config::document(&config), &[]);
    assert!(text.contains("Changie") && text.contains("cargo-dist"));
    let error = acme::render::build_render_plan(&config).unwrap_err();
    assert!(error.to_string().contains("matching running"), "{error}");
}

#[test]
fn invalid_config_missing_provider_and_unknown_module_fail_without_partial_output() {
    let mut config = FactoryConfig::from_toml(FULL).unwrap();
    config.modules.ci.disable();
    for (output, reason) in [
        (run("invalid", &[]), "invalid TOML"),
        (run(&shared_config::document(&config), &[]), "CI"),
        (run(FULL, &["--module", "typo"]), "typo"),
        (run(FULL, &["--format", "svg"]), "svg"),
        (
            run(FULL, &["--format", "mermaid", "--module", "typo"]),
            "typo",
        ),
        (run("invalid", &["--format", "mermaid"]), "invalid TOML"),
    ] {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(reason), "{error}");
    }
}
