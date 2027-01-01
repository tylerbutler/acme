use super::{DoctorReport, GitHubTransport, UnverifiedCheck, api_failure, push, single_object};
use crate::FactoryConfig;
use crate::agent_catalog::AgentModuleDefinition;
use crate::presets::Preset;
use crate::render::{AgentSourcePlan, agent_failure, read_regular};
use serde_yaml_ng::Value;
use std::path::Path;

const REVIEW: &str = "Review approved config and reporter/source bytes. Doctor never compiles, writes, activates or publishes.";

pub(super) fn check_local(
    config: &FactoryConfig,
    root: &Path,
    modules: &[AgentModuleDefinition],
    source_plan: &AgentSourcePlan,
    report: &mut DoctorReport,
) {
    if source_plan.failure_inventory.is_empty() {
        return;
    }
    let expected =
        crate::render::build_render_plan_with_agents(config, crate::builtin_modules(), modules)
            .and_then(|plan| {
                plan.outputs
                    .iter()
                    .find(|output| output.path == agent_failure::WORKFLOW)
                    .ok_or_else(|| {
                        crate::render::RenderPlanError("missing reporter output".to_owned())
                    })
                    .and_then(|output| {
                        crate::render::render_planned_output(output, Preset::RustCli, None)
                    })
            });
    let actual = read_regular(&root.join(agent_failure::WORKFLOW));
    let matches = expected.as_ref().is_ok_and(|expected| {
        actual
            .as_ref()
            .is_ok_and(|actual| actual.as_ref() == Some(expected))
    });
    push(
        report,
        "local.agent-failure.workflow-bytes",
        matches,
        "exact planned reporter bytes",
        if matches {
            "exact bytes match"
        } else {
            "missing, unsafe or different reporter bytes"
        },
        REVIEW,
    );
    let watched = actual
        .ok()
        .flatten()
        .and_then(|bytes| serde_yaml_ng::from_slice::<Value>(&bytes).ok());
    let names: Vec<_> = source_plan
        .failure_inventory
        .iter()
        .map(|entry| entry.display_name.as_str())
        .collect();
    let names_match = watched.as_ref().is_some_and(|workflow| {
        workflow["on"]["workflow_run"]["workflows"]
            .as_sequence()
            .is_some_and(|actual| {
                actual.iter().map(Value::as_str).collect::<Vec<_>>()
                    == names.iter().copied().map(Some).collect::<Vec<_>>()
            })
    });
    push(
        report,
        "local.agent-failure.watch-list",
        names_match,
        format!("derived sorted workflow names: {names:?}"),
        if names_match {
            "exact watch names match"
        } else {
            "watch names are missing or different"
        },
        REVIEW,
    );
    for entry in &source_plan.failure_inventory {
        let expected = source_plan
            .outputs
            .iter()
            .find(|output| output.path == entry.source_path);
        let actual = read_regular(&root.join(entry.source_path)).ok().flatten();
        let parsed = actual.as_deref().and_then(frontmatter);
        let expected = expected.and_then(|output| frontmatter(&output.contents));
        let suppressed = parsed.as_ref().is_some_and(|source| {
            let incomplete = &source["safe-outputs"]["report-incomplete"];
            source["on"]["report-blocked-version"].as_bool() == Some(false)
                && source["safe-outputs"]["report-issues"].as_bool() == Some(false)
                && (incomplete.as_bool() == Some(false)
                    || incomplete["create-issue"].as_bool() == Some(false))
                && expected
                    .as_ref()
                    .is_some_and(|expected| source["run-name"] == expected["run-name"])
        });
        push(
            report,
            &format!("local.agent-failure.suppression.{}", entry.display_name),
            suppressed,
            "native reporting disabled and definition-derived source metadata",
            if suppressed {
                "native suppression and run-name match"
            } else {
                "native suppression or run-name differs"
            },
            REVIEW,
        );
    }
}

fn frontmatter(bytes: &[u8]) -> Option<Value> {
    let header = std::str::from_utf8(bytes)
        .ok()?
        .strip_prefix("---\n")?
        .split_once("\n---\n")?
        .0;
    serde_yaml_ng::from_str(header).ok()
}

pub(super) fn check_remote(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    modules: &[AgentModuleDefinition],
    report: &mut DoctorReport,
) {
    let Ok(inventory) = agent_failure::inventory(config, modules) else {
        return;
    };
    if inventory.is_empty() {
        return;
    }

    let id = "github.agent-failure.workflow-state";
    match github.get(&format!(
        "{prefix}/actions/workflows/acme-agent-failure.yml"
    )) {
        Ok(pages) => {
            let state = single_object(&pages).and_then(|object| object["state"].as_str());
            push(
                report,
                id,
                state == Some("active"),
                "active reporter workflow on the default branch",
                state
                    .filter(|state| {
                        matches!(
                            *state,
                            "active"
                                | "disabled_manually"
                                | "disabled_inactivity"
                                | "disabled_fork"
                                | "deleted"
                        )
                    })
                    .unwrap_or("invalid workflow state response"),
                REVIEW,
            );
        }
        Err(error) => api_failure(report, id, error),
    }
    for (name, detail) in [
        (
            "event-delivery",
            "completed failure, timed_out and startup_failure event delivery",
        ),
        (
            "token-access",
            "effective GITHUB_TOKEN access to Actions and issue comments",
        ),
        (
            "publication",
            "successful source comment publication and consistent reservation metadata",
        ),
    ] {
        report.unverified.push(UnverifiedCheck {
            id: format!("unverified.agent-failure.{name}"),
            detail: format!("UNVERIFIED: {detail}; doctor does not run the reporter."),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_catalog::agent_modules;
    use crate::doctor::GitHubError;
    use serde_json::json;
    use std::cell::RefCell;

    struct GitHub {
        requests: RefCell<Vec<String>>,
        state: &'static str,
    }

    impl GitHubTransport for GitHub {
        fn get(&self, endpoint: &str) -> Result<Vec<serde_json::Value>, GitHubError> {
            self.requests.borrow_mut().push(endpoint.to_owned());
            Ok(vec![json!({"state": self.state})])
        }
    }

    #[test]
    fn remote_reporting_checks_only_targets_and_keeps_delivery_unverified() {
        let mut config =
            FactoryConfig::from_toml(include_str!("../../tests/fixtures/factory-no-release.toml"))
                .unwrap();
        let github = GitHub {
            requests: RefCell::new(Vec::new()),
            state: "active",
        };
        let mut report = DoctorReport {
            checks: Vec::new(),
            unverified: Vec::new(),
        };
        check_remote(
            &config,
            &github,
            "repos/first/project",
            agent_modules(),
            &mut report,
        );
        assert!(github.requests.borrow().is_empty());
        assert!(report.checks.is_empty());
        assert!(report.unverified.is_empty());
        config.modules.agent_failure = serde_json::from_value(json!({"enabled": true})).unwrap();
        check_remote(
            &config,
            &github,
            "repos/first/project",
            agent_modules(),
            &mut report,
        );
        assert_eq!(
            *github.requests.borrow(),
            ["repos/first/project/actions/workflows/acme-agent-failure.yml"]
        );
        assert!(report.checks[0].passed);
        assert_eq!(report.unverified.len(), 3);
        for name in ["event-delivery", "token-access", "publication"] {
            assert!(
                report
                    .unverified
                    .iter()
                    .any(|check| check.id.ends_with(name))
            );
        }
        config.modules.intake.disable();
        config.modules.build_cloud.disable();
        github.requests.borrow_mut().clear();
        let mut report = DoctorReport {
            checks: Vec::new(),
            unverified: Vec::new(),
        };
        check_remote(
            &config,
            &github,
            "repos/first/project",
            agent_modules(),
            &mut report,
        );
        assert!(github.requests.borrow().is_empty());
        assert!(report.checks.is_empty());
        assert!(report.unverified.is_empty());
    }
}
