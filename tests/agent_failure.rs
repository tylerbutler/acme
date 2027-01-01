use acme::FactoryConfig;
use acme::render::{build_agent_source_plan, build_render_plan};
use serde_json::json;
use serde_yaml_ng::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/native_project.rs"]
mod native_project;

const REPORTER: &str = ".github/workflows/acme-agent-failure.yml";
const INTAKE: &str = ".github/workflows/intake.md";
const BUILD: &str = ".github/workflows/build-cloud.md";
const MANAGEMENT: &str = ".github/workflows/issue-management.md";

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "target/agent-failure-tests/{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        native_project::rust_cli(&root);
        fs::write(root.join("AGENTS.md"), "Human-owned instructions.\n").unwrap();
        fs::write(
            root.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        Self(root)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn config(mask: u8, reporting: bool) -> FactoryConfig {
    let mut config =
        FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    if mask & 1 == 0 {
        config.modules.intake.disable();
    }
    if mask & 2 == 0 {
        config.modules.build_cloud.disable();
    }
    if mask & 4 != 0 {
        config.modules.issue_management =
            serde_json::from_value(json!({"enabled": true, "report_issue": 7})).unwrap();
    }
    if reporting {
        config.modules.agent_failure = serde_json::from_value(json!({"enabled": true})).unwrap();
    }
    config
}

fn header(bytes: &[u8]) -> Value {
    serde_yaml_ng::from_str(
        std::str::from_utf8(bytes)
            .unwrap()
            .strip_prefix("---\n")
            .unwrap()
            .split_once("\n---\n")
            .unwrap()
            .0,
    )
    .unwrap()
}

fn source_body(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes)
        .unwrap()
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap()
        .1
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_agent_subset_uses_one_sorted_inventory_and_preserves_off_state() {
    let workspace = Workspace::new();
    for mask in 0..8 {
        let disabled = config(mask, false);
        let mut explicit_off = config(mask, false);
        explicit_off.modules.agent_failure =
            serde_json::from_value(json!({"enabled": false})).unwrap();
        let original = build_agent_source_plan(&disabled, &workspace.0).unwrap();
        assert_eq!(
            original,
            build_agent_source_plan(&explicit_off, &workspace.0).unwrap(),
            "mask {mask}"
        );
        assert!(original.failure_inventory.is_empty());
        let enabled = config(mask, true);
        let plan = build_agent_source_plan(&enabled, &workspace.0).unwrap();
        let expected: Vec<_> = [(2, "Build cloud"), (1, "Intake"), (4, "Issue management")]
            .into_iter()
            .filter_map(|(bit, name)| (mask & bit != 0).then_some(name))
            .collect();
        assert_eq!(
            plan.failure_inventory
                .iter()
                .map(|entry| entry.display_name.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            build_render_plan(&enabled)
                .unwrap()
                .outputs
                .iter()
                .filter(|output| output.path == REPORTER)
                .count(),
            usize::from(mask != 0)
        );
        assert_eq!(plan.ownership, original.ownership);
        for output in &plan.outputs {
            let before = original
                .outputs
                .iter()
                .find(|before| before.path == output.path)
                .unwrap();
            if output.path == MANAGEMENT {
                let mut after = header(&output.contents);
                assert_eq!(after["on"]["report-blocked-version"].as_bool(), Some(false));
                after["on"]
                    .as_mapping_mut()
                    .unwrap()
                    .remove("report-blocked-version");
                assert_eq!(after, header(&before.contents));
                assert_eq!(source_body(&output.contents), source_body(&before.contents));
                continue;
            }
            if ![INTAKE, BUILD].contains(&output.path) {
                assert_eq!(
                    output.contents, before.contents,
                    "mask {mask}: {}",
                    output.path
                );
                continue;
            }
            let mut after = header(&output.contents);
            assert_eq!(after["on"]["report-blocked-version"].as_bool(), Some(false));
            after["on"]
                .as_mapping_mut()
                .unwrap()
                .remove("report-blocked-version");
            assert_eq!(
                after["safe-outputs"]["report-issues"].as_bool(),
                Some(false)
            );
            assert_eq!(
                after["safe-outputs"]["report-incomplete"]["create-issue"].as_bool(),
                Some(false)
            );
            let name = after["name"].as_str().unwrap();
            let run_name = after["run-name"].as_str().unwrap();
            assert!(
                run_name.contains("[acme-source:issue:{0}] {1}"),
                "{run_name}"
            );
            assert!(run_name.contains("github.event.issue.number"), "{run_name}");
            assert!(run_name.contains(name), "{run_name}");
            assert!(!run_name.contains("github.event.issue.title"));
            after.as_mapping_mut().unwrap().remove("run-name");
            after["safe-outputs"]
                .as_mapping_mut()
                .unwrap()
                .remove("report-issues");
            after["safe-outputs"]
                .as_mapping_mut()
                .unwrap()
                .remove("report-incomplete");
            assert_eq!(
                after,
                header(&before.contents),
                "ordinary controls mask {mask}: {}",
                output.path
            );
            assert_eq!(source_body(&output.contents), source_body(&before.contents));
        }
        assert_inventory_ownership(&plan);
    }
}

fn assert_inventory_ownership(plan: &acme::render::AgentSourcePlan) {
    for entry in &plan.failure_inventory {
        assert!(
            plan.outputs
                .iter()
                .any(|output| output.path == entry.source_path)
        );
        assert!(
            plan.ownership
                .iter()
                .any(|owned| owned.path == entry.lock_path)
        );
        assert_eq!(
            entry.source_events.len(),
            usize::from(entry.source_path != MANAGEMENT)
        );
    }
}
