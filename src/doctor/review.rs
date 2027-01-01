use super::{
    DoctorReport, GitHubTransport, UnverifiedCheck, api_failure, compare_exact_field, push,
    single_object, split_repository,
};
use crate::FactoryConfig;
use crate::config::CopilotCodeReviewConfig;
use serde_json::{Value, json};

pub(super) fn check(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let Some(module) = config
        .modules
        .review
        .as_ref()
        .filter(|module| module.enabled)
    else {
        return;
    };
    let Some(reviewer) = module.reviewers.values().next() else {
        return;
    };
    for (id, detail) in [
        (
            "approvals",
            "The API does not expose either Copilot approval setting. Turn off both settings in the repository's Copilot settings page.",
        ),
        (
            "access",
            "Configured review settings do not prove Copilot access.",
        ),
        ("credits", "Remaining Copilot credits were not verified."),
        (
            "other-triggers",
            "Other rulesets and personal settings can request reviews. These triggers were not verified.",
        ),
    ] {
        report.unverified.push(UnverifiedCheck {
            id: format!("github.review.{id}"),
            detail: detail.into(),
        });
    }
    let Some((owner, repository)) = split_repository(&config.repository) else {
        push(
            report,
            "github.review.repository",
            false,
            "owner/repository",
            &config.repository,
            "Correct acme.repository before checking review settings.",
        );
        return;
    };
    let prefix = format!("repos/{owner}/{repository}");
    check_ruleset(reviewer, github, &prefix, report);
    check_settings(reviewer, github, &prefix, report);
}

fn check_ruleset(
    reviewer: &CopilotCodeReviewConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let pages = match github.get(&format!(
        "{prefix}/rulesets?per_page=100&includes_parents=false"
    )) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.review.ruleset.list", error);
            return;
        }
    };
    if pages.is_empty()
        || pages.iter().any(|page| {
            page.as_array()
                .is_none_or(|items| items.iter().any(|item| !item.is_object()))
        })
    {
        push(
            report,
            "github.review.ruleset.list",
            false,
            "all pages of ruleset objects",
            "invalid ruleset list response",
            "Retry the read and check repository permissions.",
        );
        return;
    }
    let matches: Vec<_> = pages
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|ruleset| ruleset["name"] == "acme-review")
        .collect();
    let expected_count = usize::from(reviewer.automatic);
    push(
        report,
        "github.review.ruleset.presence",
        matches.len() == expected_count,
        format!("{expected_count} rulesets named acme-review"),
        format!("{} rulesets named acme-review", matches.len()),
        "Apply the reviewed acme-review ruleset manually, or delete it when automatic review is off. Resolve duplicates manually.",
    );
    if !reviewer.automatic || matches.len() != 1 {
        return;
    }
    let Some(id) = matches[0]["id"].as_u64() else {
        push(
            report,
            "github.review.ruleset.details",
            false,
            "a numeric ruleset ID",
            "invalid ruleset ID",
            "Retry the read and check repository permissions.",
        );
        return;
    };
    let pages = match github.get(&format!("{prefix}/rulesets/{id}")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.review.ruleset.details", error);
            return;
        }
    };
    let Some(actual) = single_object(&pages) else {
        push(
            report,
            "github.review.ruleset.details",
            false,
            "one ruleset object",
            "invalid or ambiguous ruleset response",
            "Retry the read and check repository permissions.",
        );
        return;
    };
    let expected = crate::render::review_ruleset(reviewer);
    for field in [
        "name",
        "target",
        "enforcement",
        "bypass_actors",
        "conditions",
        "rules",
    ] {
        compare_exact_field(
            report,
            &format!("github.review.ruleset.{field}"),
            &expected[field],
            &actual[field],
            "Apply the rendered acme-review ruleset through a human-reviewed settings change.",
        );
    }
}

fn check_settings(
    reviewer: &CopilotCodeReviewConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let settings = [
        ("effort", reviewer.effort.map(|value| json!(value.as_str()))),
        (
            "min_severity",
            reviewer
                .min_severity
                .map(|value| json!(value.severity_filter())),
        ),
        (
            "custom_instructions_enabled",
            reviewer.custom_instructions_enabled.map(Value::Bool),
        ),
        ("mcp_enabled", reviewer.mcp_enabled.map(Value::Bool)),
        (
            "cross_repo_context_enabled",
            reviewer.cross_repo_context_enabled.map(Value::Bool),
        ),
    ];
    let response = github.get(&format!("{prefix}/copilot/code-review/settings"));
    for (name, expected) in settings {
        let id = format!("github.review.settings.{name}");
        let Some(expected) = expected else {
            report.unverified.push(UnverifiedCheck {
                id,
                detail: "The setting is omitted from approved config and was not checked.".into(),
            });
            continue;
        };
        let pages = match &response {
            Ok(pages) => pages,
            Err(error) => {
                api_failure(report, &id, *error);
                continue;
            }
        };
        let Some(actual) = single_object(pages) else {
            push(
                report,
                &id,
                false,
                expected.to_string(),
                "invalid or ambiguous settings response",
                "Retry the read and check repository permissions.",
            );
            continue;
        };
        let observed = match name {
            "effort" => &actual["review_effort"]["configured"],
            "min_severity" => &actual["severity_filter"],
            _ => &actual[name],
        };
        compare_exact_field(
            report,
            &id,
            &expected,
            observed,
            "Apply the approved value manually in the repository's Copilot settings.",
        );
    }
}
