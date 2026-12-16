use super::{
    DoctorReport, GitHubTransport, UnverifiedCheck, api_failure, push, single_object,
    split_repository,
};
use crate::presets::Preset;
use crate::{FactoryConfig, render};
use serde_json::Value;
use std::path::Path;

pub(super) fn check(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let result = crate::release::preflight(config, root);
    push(
        report,
        "local.release.inputs",
        result.is_ok(),
        "supported static project, cargo-dist, license and publisher inputs",
        result.map_or_else(
            |error| error.to_string(),
            |()| {
                "compatible static inputs; lockfile presence does not prove it is committed"
                    .to_owned()
            },
        ),
        "Review project-owned inputs and publisher handoff; doctor never repairs release inputs.",
    );
    match render::build_render_plan(config) {
        Ok(plan) => {
            for output in plan
                .outputs
                .iter()
                .filter(|output| output.module == "github-release-execution")
            {
                let expected = render::render_planned_output(output, Preset::RustCli, None);
                let actual = render::read_regular(&root.join(output.path));
                let matches = expected.as_ref().is_ok_and(|expected| {
                    actual
                        .as_ref()
                        .is_ok_and(|bytes| bytes.as_ref() == Some(expected))
                });
                push(
                    report,
                    &format!("local.release.bytes.{}", output.path),
                    matches,
                    "exact rendered release asset bytes",
                    if matches {
                        "matches"
                    } else {
                        "missing, unsafe or different"
                    },
                    "Review release assets and sync only approved bytes; no doctor repair.",
                );
                if output.path == ".github/workflows/acme-release.yml" {
                    let pinned = actual
                        .ok()
                        .flatten()
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                        .is_some_and(|text| action_pins(&text));
                    push(
                        report,
                        "local.release.action-pins",
                        pinned,
                        "SHA-pinned Actions with ratchet comments",
                        if pinned {
                            "pinned"
                        } else {
                            "missing or unpinned"
                        },
                        "Review the release workflow action pins.",
                    );
                }
            }
        }
        Err(error) => push(
            report,
            "local.release.plan",
            false,
            "valid release render plan",
            error.to_string(),
            "Review approved config.",
        ),
    }
    report.unverified.push(UnverifiedCheck {
        id: "release.assurance".into(),
        detail: "Static checks do not prove build success, committed lockfile state, effective token scopes, human identity beyond GitHub metadata, absence of other writers, or a published release. Required remote policy visibility blocks activation qualification when UNVERIFIED. Activation and publication remain owner operations.".into(),
    });
    let Some((owner, repository)) = split_repository(&config.repository) else {
        push(
            report,
            "github.release.repository",
            false,
            "literal owner/repository",
            &config.repository,
            "Review acme.repository.",
        );
        return;
    };
    let prefix = format!("repos/{owner}/{repository}");
    check_gate(github, &prefix, report);
    let default_branch = check_repository(config, github, &prefix, report);
    check_ruleset_bypass(github, &prefix, default_branch.as_deref(), report);
    // Admin doctor checks ruleset bypass_actors; runtime release.py checks effective branch rules.
    report.unverified.push(UnverifiedCheck {
        id: "github.release.activation-policy".into(),
        detail: "Doctor verifies active default-branch ruleset bypass_actors with admin gh auth, while runtime release.py verifies PR-only squash protection, required status checks (Actions app 15368), non_fast_forward and deletion under GITHUB_TOKEN where GitHub may omit bypass_actors.".into(),
    });
}

fn check_gate(github: &impl GitHubTransport, prefix: &str, report: &mut DoctorReport) {
    match github.get(&format!("{prefix}/actions/variables?per_page=100")) {
        Ok(pages) => {
            let mut gates = Vec::new();
            let mut count = 0_u64;
            let mut total = None;
            let valid = pages.iter().all(|page| {
                let Some(variables) = page["variables"].as_array() else {
                    return false;
                };
                let Some(page_total) = page["total_count"].as_u64() else {
                    return false;
                };
                if total.is_some_and(|total| total != page_total) {
                    return false;
                }
                total = Some(page_total);
                count += u64::try_from(variables.len()).unwrap_or(u64::MAX);
                for variable in variables {
                    if variable["name"].as_str().is_none_or(str::is_empty)
                        || variable["value"].as_str().is_none()
                    {
                        return false;
                    }
                    if variable["name"] == "ACME_GITHUB_RELEASE_ENABLED" {
                        gates.push(variable["value"].as_str());
                    }
                }
                true
            }) && total == Some(count)
                && gates.len() <= 1
                && gates.iter().all(Option::is_some);
            let active = valid && gates == [Some("true")];
            push(
                report,
                "github.release.gate",
                valid,
                "complete variable inventory; only literal true enables execution",
                if !valid {
                    "unknown or ambiguous gate"
                } else if active {
                    "ACTIVE: owner-reviewed activation handoff required; not publication success"
                } else {
                    "inactive: gate absent or not true"
                },
                "Only the owner may change ACME_GITHUB_RELEASE_ENABLED; doctor is read-only.",
            );
        }
        Err(error) => api_failure(report, "github.release.gate", error),
    }
}

fn check_repository(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) -> Option<String> {
    match github.get(prefix) {
        Ok(pages) => {
            let actual = single_object(&pages);
            let default_branch = actual
                .and_then(|repo| repo["default_branch"].as_str())
                .filter(|branch| !branch.is_empty())
                .map(str::to_owned);
            let valid = actual.is_some_and(|repo| {
                repo["full_name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&config.repository))
                    && repo["id"].as_u64().is_some()
                    && default_branch.is_some()
                    && repo["allow_squash_merge"] == true
                    && repo["allow_merge_commit"] == false
                    && repo["allow_rebase_merge"] == false
            });
            push(
                report,
                "github.release.repository",
                valid,
                "authenticated repository identity, default branch and squash-only merge",
                if valid {
                    "supported identity and merge settings"
                } else {
                    "missing identity or unsupported merge settings"
                },
                "Owner must review repository settings.",
            );
            default_branch
        }
        Err(error) => {
            api_failure(report, "github.release.repository", error);
            None
        }
    }
}

fn push_bypass_failure(report: &mut DoctorReport, observed: impl Into<String>, repair: &str) {
    push(
        report,
        "github.release.ruleset-bypass",
        false,
        "explicit empty bypass_actors on every active default-branch ruleset",
        observed,
        repair,
    );
}

fn check_ruleset_bypass(
    github: &impl GitHubTransport,
    prefix: &str,
    default_branch: Option<&str>,
    report: &mut DoctorReport,
) {
    let Some(default_branch) = default_branch else {
        push_bypass_failure(
            report,
            "default branch is unavailable",
            "Verify repository metadata and rerun acme doctor with admin gh access.",
        );
        return;
    };
    let pages = match github.get(&format!(
        "{prefix}/rulesets?includes_parents=true&per_page=100"
    )) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.release.ruleset-bypass", error);
            return;
        }
    };
    let mut matched = 0_usize;
    for page in &pages {
        let Some(items) = page.as_array() else {
            push_bypass_failure(
                report,
                "rulesets response did not return an array page",
                "Inspect repository rulesets with admin gh access.",
            );
            return;
        };
        for summary in items {
            match check_ruleset_summary(github, prefix, default_branch, summary, report) {
                RulesetCheck::Skipped => {}
                RulesetCheck::MatchedEmpty => matched += 1,
                RulesetCheck::Failed => return,
            }
        }
    }
    let passed = matched > 0;
    push(
        report,
        "github.release.ruleset-bypass",
        passed,
        "explicit empty bypass_actors on every active default-branch ruleset",
        if passed {
            format!("verified empty bypass_actors on {matched} active default-branch ruleset(s)")
        } else {
            format!("no active branch ruleset protects {default_branch}")
        },
        if passed {
            "No repair needed."
        } else {
            "Configure an active branch ruleset with empty bypass_actors protecting the default branch."
        },
    );
}

enum RulesetCheck {
    Skipped,
    MatchedEmpty,
    Failed,
}

fn check_ruleset_summary(
    github: &impl GitHubTransport,
    prefix: &str,
    default_branch: &str,
    summary: &Value,
    report: &mut DoctorReport,
) -> RulesetCheck {
    if summary["enforcement"].as_str() != Some("active")
        || summary
            .get("target")
            .and_then(Value::as_str)
            .is_some_and(|target| target != "branch")
    {
        return RulesetCheck::Skipped;
    }
    let Some(id) = summary["id"].as_u64() else {
        push_bypass_failure(
            report,
            "active branch ruleset is missing a numeric id",
            "Inspect repository rulesets with admin gh access.",
        );
        return RulesetCheck::Failed;
    };
    let detail_pages = match github.get(&format!("{prefix}/rulesets/{id}")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.release.ruleset-bypass", error);
            return RulesetCheck::Failed;
        }
    };
    let Some(detail) = single_object(&detail_pages) else {
        push_bypass_failure(
            report,
            format!("ruleset {id} did not return a single ruleset object"),
            "Inspect repository rulesets with admin gh access.",
        );
        return RulesetCheck::Failed;
    };
    if detail["target"].as_str() != Some("branch")
        || detail["enforcement"].as_str() != Some("active")
        || !ruleset_matches_branch(detail, default_branch)
    {
        return RulesetCheck::Skipped;
    }
    let name = detail["name"].as_str().unwrap_or("unnamed");
    match detail.get("bypass_actors").and_then(Value::as_array) {
        Some(actors) if actors.is_empty() => RulesetCheck::MatchedEmpty,
        Some(actors) => {
            push_bypass_failure(
                report,
                format!(
                    "active default-branch ruleset {name} permits {} bypass actor(s)",
                    actors.len()
                ),
                "Remove all bypass_actors from active default-branch rulesets before activating release execution.",
            );
            RulesetCheck::Failed
        }
        None => {
            push_bypass_failure(
                report,
                format!(
                    "active default-branch ruleset {name} omitted bypass_actors; admin gh auth is required"
                ),
                "Run acme doctor with authenticated repository-administration gh access to verify empty bypass_actors.",
            );
            RulesetCheck::Failed
        }
    }
}

fn ruleset_matches_branch(detail: &Value, default_branch: &str) -> bool {
    let ref_name = &detail["conditions"]["ref_name"];
    let Some(include_patterns) = ref_name["include"].as_array() else {
        return false;
    };
    let exclude_patterns = ref_name["exclude"].as_array();
    let reference = format!("refs/heads/{default_branch}");
    let matches_pattern = |pattern: &str| {
        pattern == "~DEFAULT_BRANCH" || pattern == "~ALL" || glob_matches(pattern, &reference)
    };
    let matched_include = include_patterns
        .iter()
        .filter_map(Value::as_str)
        .any(matches_pattern);
    let matched_exclude = exclude_patterns
        .is_some_and(|items| items.iter().filter_map(Value::as_str).any(matches_pattern));
    matched_include && !matched_exclude
}

const fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern_bytes = pattern.as_bytes();
    let text_bytes = text.as_bytes();
    let (mut p_idx, mut t_idx) = (0, 0);
    let (mut star_idx, mut match_idx) = (None, 0);
    while t_idx < text_bytes.len() {
        if p_idx < pattern_bytes.len()
            && (pattern_bytes[p_idx] == b'?' || pattern_bytes[p_idx] == text_bytes[t_idx])
        {
            p_idx += 1;
            t_idx += 1;
        } else if p_idx < pattern_bytes.len() && pattern_bytes[p_idx] == b'*' {
            star_idx = Some(p_idx);
            match_idx = t_idx;
            p_idx += 1;
        } else if let Some(star) = star_idx {
            p_idx = star + 1;
            match_idx += 1;
            t_idx = match_idx;
        } else {
            return false;
        }
    }
    while p_idx < pattern_bytes.len() && pattern_bytes[p_idx] == b'*' {
        p_idx += 1;
    }
    p_idx == pattern_bytes.len()
}

fn action_pins(text: &str) -> bool {
    let lines: Vec<_> = text
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("uses:") || line.starts_with("- uses:")
        })
        .collect();
    !lines.is_empty()
        && lines.iter().all(|line| {
            let Some((reference, comment)) = line.split_once("# ratchet:") else {
                return false;
            };
            let Some((_, sha)) = reference.split_once('@') else {
                return false;
            };
            sha.trim().len() == 40
                && sha.trim().bytes().all(|byte| byte.is_ascii_hexdigit())
                && !comment.trim().is_empty()
        })
}
