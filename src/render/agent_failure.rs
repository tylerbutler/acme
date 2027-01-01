use super::RenderPlanError;
use crate::FactoryConfig;
use crate::agent_catalog::{AgentModuleDefinition, AgentPathKind, SourceEvent};
use serde::Serialize;
use serde_yaml_ng::Value;
use std::collections::BTreeSet;

pub const WORKFLOW: &str = ".github/workflows/acme-agent-failure.yml";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WatchedWorkflow {
    pub display_name: String,
    pub source_path: &'static str,
    pub lock_path: &'static str,
    pub source_events: &'static [SourceEvent],
}

pub fn inventory(
    config: &FactoryConfig,
    modules: &[AgentModuleDefinition],
) -> Result<Vec<WatchedWorkflow>, RenderPlanError> {
    if !config.modules.agent_failure.enabled() {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut watched = Vec::new();
    for module in modules.iter().filter(|module| module.enabled(config)) {
        let display_name = (module.display_name)(config);
        if display_name.trim().is_empty()
            || display_name.chars().any(char::is_control)
            || display_name.contains("${{")
            || !names.insert(display_name.clone())
        {
            return Err(error("invalid or duplicate agent workflow display name"));
        }
        let path = |kind| {
            let matching: Vec<_> = module
                .ownership
                .iter()
                .filter(|entry| entry.kind == kind)
                .collect();
            match matching.as_slice() {
                [entry] => Ok(entry.path),
                _ => Err(error(
                    "agent reporting requires one source and one lock path",
                )),
            }
        };
        let source_path = path(AgentPathKind::WorkflowSource)?;
        let lock_path = path(AgentPathKind::CompilerOutput)?;
        if !paths.insert(source_path) || !paths.insert(lock_path) {
            return Err(error("duplicate agent workflow reporting path"));
        }
        let mut events = BTreeSet::new();
        if module
            .source_events
            .iter()
            .any(|event| !events.insert(format!("{event:?}")))
        {
            return Err(error("duplicate agent workflow source event"));
        }
        watched.push(WatchedWorkflow {
            display_name,
            source_path,
            lock_path,
            source_events: module.source_events,
        });
    }
    watched.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    Ok(watched)
}

pub fn source(contents: &[u8], workflow: &WatchedWorkflow) -> Result<Vec<u8>, RenderPlanError> {
    let text =
        std::str::from_utf8(contents).map_err(|_| error("agent reporting source must be UTF-8"))?;
    let body = text
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
        .ok_or_else(|| error("agent reporting source requires YAML frontmatter"))?;
    let document: Value = serde_yaml_ng::from_str(body.0)
        .map_err(|_| error("agent reporting source requires valid YAML frontmatter"))?;
    if document["name"].as_str() != Some(workflow.display_name.as_str()) {
        return Err(error(
            "agent reporting display name does not match rendered source",
        ));
    }
    if !document["safe-outputs"].is_mapping() {
        return Err(error("agent reporting source requires safe-outputs"));
    }
    let mut header = format!("{}\n", body.0);
    if document["on"]["report-blocked-version"].as_bool() != Some(false) {
        set_field(&mut header, 2, "report-blocked-version", "false", "on")?;
    }
    if document["safe-outputs"]["report-issues"].as_bool() != Some(false) {
        set_field(&mut header, 2, "report-issues", "false", "safe-outputs")?;
    }
    let incomplete = &document["safe-outputs"]["report-incomplete"];
    if incomplete.as_bool() != Some(false) && incomplete["create-issue"].as_bool() != Some(false) {
        if incomplete.is_null() {
            set_field(
                &mut header,
                2,
                "report-incomplete",
                "\n    create-issue: false",
                "safe-outputs",
            )?;
        } else if incomplete.is_mapping() {
            let mut settings = incomplete.clone();
            settings
                .as_mapping_mut()
                .expect("incomplete mapping")
                .insert(Value::from("create-issue"), Value::from(false));
            let yaml = serde_yaml_ng::to_string(&settings)
                .map_err(|_| error("cannot render report-incomplete settings"))?;
            let nested = format!("\n    {}", yaml.trim_end().replace('\n', "\n    "));
            set_field(&mut header, 2, "report-incomplete", &nested, "safe-outputs")?;
        } else {
            return Err(error("unsupported report-incomplete setting"));
        }
    }
    if !workflow.source_events.is_empty() {
        let run_name = run_name(workflow, document["run-name"].as_str());
        let encoded = serde_json::to_string(&run_name)
            .map_err(|_| error("cannot render agent source run name"))?;
        set_field(&mut header, 0, "run-name", &encoded, "name")?;
    }
    Ok(format!("---\n{header}---\n{}", body.1).into_bytes())
}

fn run_name(workflow: &WatchedWorkflow, existing: Option<&str>) -> String {
    let suffix = workflow.display_name.replace('\'', "''");
    let suffix_expression = existing.map_or_else(
        || format!("'{suffix}'"),
        |name| {
            name.strip_prefix("${{")
                .and_then(|name| name.strip_suffix("}}"))
                .map_or_else(
                    || format!("'{}'", name.replace('\'', "''")),
                    |expression| format!("({})", expression.trim()),
                )
        },
    );
    let mut choices = Vec::new();
    for event in workflow.source_events {
        let (event_name, expression) = match event {
            SourceEvent::Issues => (
                "issues",
                format!(
                    "format('[acme-source:issue:{{0}}] {{1}}', github.event.issue.number, {suffix_expression})"
                ),
            ),
            SourceEvent::PullRequest => (
                "pull_request",
                format!(
                    "format('[acme-source:pr:{{0}}] {{1}}', github.event.pull_request.number, {suffix_expression})"
                ),
            ),
            SourceEvent::PullRequestTarget => (
                "pull_request_target",
                format!(
                    "format('[acme-source:pr:{{0}}] {{1}}', github.event.pull_request.number, {suffix_expression})"
                ),
            ),
            SourceEvent::IssueComment => (
                "issue_comment",
                format!(
                    "format('[acme-source:{{0}}:{{1}}] {{2}}', github.event.issue.pull_request && 'pr' || 'issue', github.event.issue.number, {suffix_expression})"
                ),
            ),
        };
        choices.push(format!(
            "github.event_name == '{event_name}' && {expression}"
        ));
    }
    format!("${{{{ {} || {suffix_expression} }}}}", choices.join(" || "))
}

fn set_field(
    header: &mut String,
    indent: usize,
    key: &str,
    value: &str,
    parent: &str,
) -> Result<(), RenderPlanError> {
    let prefix = format!("{}{key}:", " ".repeat(indent));
    let mut offset = 0;
    let mut found = None;
    for line in header.split_inclusive('\n') {
        if line.starts_with(&prefix) {
            if found.is_some() {
                return Err(error("duplicate agent reporting control"));
            }
            found = Some(offset);
        }
        offset += line.len();
    }
    let rendered = format!("{prefix} {value}\n").replace(": \n", ":\n");
    if let Some(start) = found {
        let tail = &header[start..];
        let mut end = start + tail.lines().next().map_or(0, |line| line.len() + 1);
        for line in header[end..].split_inclusive('\n') {
            if !line.trim().is_empty()
                && line.bytes().take_while(|byte| *byte == b' ').count() <= indent
            {
                break;
            }
            end += line.len();
        }
        header.replace_range(start..end, &rendered);
    } else {
        let parent_prefix = format!("{parent}:");
        let parent_start = header
            .lines()
            .find(|line| line.starts_with(&parent_prefix))
            .and_then(|line| header.find(line).map(|start| start + line.len() + 1))
            .ok_or_else(|| error("missing agent reporting control parent"))?;
        header.insert_str(parent_start, &rendered);
    }
    Ok(())
}

fn error(message: &str) -> RenderPlanError {
    RenderPlanError(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_catalog::agent_modules;

    fn config() -> FactoryConfig {
        let mut config =
            FactoryConfig::from_toml(include_str!("../../tests/fixtures/factory-no-release.toml"))
                .unwrap();
        env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
        config.modules.agent_failure =
            serde_json::from_value(serde_json::json!({"enabled": true})).unwrap();
        config
    }

    #[test]
    fn duplicate_names_and_paths_fail_during_planning_before_writes() {
        let config = config();
        let mut modules = agent_modules().to_vec();
        modules[1].display_name = modules[0].display_name;
        let error = super::super::build_render_plan_with_agents(
            &config,
            crate::builtin_modules(),
            &modules,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate agent workflow display name")
        );
        let mut modules = agent_modules().to_vec();
        modules[1].ownership = modules[0].ownership;
        assert!(
            super::super::build_render_plan_with_agents(
                &config,
                crate::builtin_modules(),
                &modules
            )
            .is_err()
        );
        assert!(
            inventory(&config, &modules)
                .unwrap_err()
                .to_string()
                .contains("duplicate")
        );
        let mut modules = agent_modules().to_vec();
        modules[0].display_name = |_| "${{ secrets.TOKEN }}".to_owned();
        assert!(inventory(&config, &modules).is_err());
    }

    #[test]
    fn source_controls_keep_disabled_tools_and_existing_run_name_expression() {
        let workflow = WatchedWorkflow {
            display_name: "Check {stable}".to_owned(),
            source_path: ".github/workflows/check.md",
            lock_path: ".github/workflows/check.lock.yml",
            source_events: &[
                SourceEvent::Issues,
                SourceEvent::PullRequest,
                SourceEvent::PullRequestTarget,
                SourceEvent::IssueComment,
            ],
        };
        let original = b"---\nname: Check {stable}\nrun-name: ${{ inputs.preview && 'Check preview' || 'Check stable' }}\non:\n  issues:\n    types: [opened]\npermissions:\n  contents: read\nsafe-outputs:\n  report-incomplete:\n    max: 2\n    create-issue: true\n  add-comment:\n    max: 1\n---\nTask\n";
        let rendered = source(original, &workflow).unwrap();
        let document: Value = serde_yaml_ng::from_str(
            std::str::from_utf8(&rendered)
                .unwrap()
                .strip_prefix("---\n")
                .unwrap()
                .split_once("\n---\n")
                .unwrap()
                .0,
        )
        .unwrap();
        let name = document["run-name"].as_str().unwrap();
        assert!(name.contains("github.event_name == 'pull_request_target'"));
        assert!(name.contains("github.event.issue.pull_request && 'pr' || 'issue'"));
        assert!(name.contains("github.event.pull_request.number"));
        assert!(name.contains("inputs.preview && 'Check preview' || 'Check stable'"));
        assert!(!name.contains("Check {stable}"));
        assert_eq!(
            document["safe-outputs"]["report-incomplete"]["max"].as_u64(),
            Some(2)
        );
        assert_eq!(
            document["safe-outputs"]["report-incomplete"]["create-issue"].as_bool(),
            Some(false)
        );
        assert_eq!(
            document["safe-outputs"]["add-comment"]["max"].as_u64(),
            Some(1)
        );
        let disabled = b"---\nname: Check {stable}\non:\n  workflow_dispatch:\nsafe-outputs:\n  report-issues: false\n  report-incomplete: false\n---\nTask\n";
        let rendered = source(disabled, &workflow).unwrap();
        assert!(
            std::str::from_utf8(&rendered)
                .unwrap()
                .contains("  report-incomplete: false\n")
        );
        let name = run_name(&workflow, None);
        assert!(name.contains("'Check {stable}'"));
        assert!(!name.contains("] Check {stable}',"));
    }
}
