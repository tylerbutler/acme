use super::{
    DoctorReport, GitHubTransport, UnverifiedCheck, push, single_object, split_repository,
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
        "supported static project and project-owned cargo-dist integration inputs",
        result.map_or_else(
            |error| error.to_string(),
            |()| {
                "compatible static inputs; lockfile presence does not prove it is committed"
                    .to_owned()
            },
        ),
        "Review project-owned inputs and publisher handoff; doctor never repairs release inputs.",
    );
    let plan = render::build_render_plan_for_root(config, root);
    match &plan {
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
                if output.path.starts_with(".github/workflows/") {
                    let pinned = actual
                        .ok()
                        .flatten()
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                        .is_some_and(|text| action_pins(&text, &[]));
                    push(
                        report,
                        &format!("local.release.action-pins.{}", output.path),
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
    check_ownership(config, root, plan.as_ref().ok(), report);
    check_config(config, root, github, report);
    report.unverified.push(UnverifiedCheck {
        id: "release.generation".into(),
        detail: format!("Static reads do not prove generation consistency. Run `{}` and review .github/workflows/release.yml and other generated files. The Acme release-check workflow runs generation --check and a non-publishing plan. Cargo-dist-generated plan/build jobs inherit contents: write; Acme does not limit those tokens.", crate::release::generate()),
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
    let default_branch = check_repository(config, github, &prefix, report);
    check_ruleset_bypass(github, &prefix, default_branch.as_deref(), report);
    // Admin doctor checks bypass actors. The handoff checks effective branch rules.
    report.unverified.push(UnverifiedCheck {
        id: "github.release.activation-policy".into(),
        detail: "Doctor verifies active default-branch ruleset bypass_actors with admin gh auth, while runtime release.py verifies PR-only squash protection, required status checks (Actions app 15368), non_fast_forward and deletion under GITHUB_TOKEN where GitHub may omit bypass_actors.".into(),
    });
}

fn check_ownership(
    config: &FactoryConfig,
    root: &Path,
    plan: Option<&render::RenderPlan>,
    report: &mut DoctorReport,
) {
    let ownership = crate::release::ownership_handoff(config, root).and_then(|removed| {
        if removed.is_empty() {
            return Ok(());
        }
        let Some(ci) = plan.and_then(|plan| {
            plan.outputs
                .iter()
                .find(|o| o.path == ".github/workflows/ci.yml")
        }) else {
            return Ok(());
        };
        let preset =
            crate::presets::select(config).map_err(|e| render::SyncError(e.to_string()))?;
        let inputs = (preset == Preset::RustLibrary)
            .then(|| crate::presets::preflight_library(root))
            .transpose()?;
        let bytes = render::render_planned_output(ci, preset, inputs.as_ref())
            .map_err(|e| render::SyncError(e.to_string()))?;
        crate::release::check_references(Path::new(ci.path), &bytes, &removed)
    });
    push(
        report,
        "local.release.ownership",
        ownership.is_ok(),
        "project/cargo-dist ownership and safe Acme asset removal",
        ownership.map_or_else(
            |error| error.to_string(),
            |()| "compatible ownership".into(),
        ),
        "Review legacy ownership and project-owned references manually; preserve project files.",
    );
}

fn check_generated_workflow(root: &Path, called: &[String], report: &mut DoctorReport) {
    let compatible = render::read_regular(&root.join(".github/workflows/release.yml"))
        .ok()
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .is_some_and(|text| {
            text.starts_with("# This file was autogenerated by dist:")
                && text.contains("workflow_dispatch:")
                && action_pins(&text, called)
        });
    push(
        report,
        "local.release.cargo-dist-workflow",
        compatible,
        "cargo-dist-generated dispatch workflow with complete SHA/ratchet Action coverage",
        if compatible {
            "static workflow markers match; generation consistency remains unverified"
        } else {
            "missing, unsafe, incompatible or unpinned generated workflow"
        },
        &format!(
            "Run `{}` and review generated files; Acme never rewrites them.",
            crate::release::generate()
        ),
    );
}

fn check_config(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    if config.modules.release.implementation()
        != Some(crate::config::ReleaseImplementation::CargoDist)
    {
        return;
    }
    let dist = crate::release::effective_dist(config, root);
    check_generated_workflow(
        root,
        dist.as_ref()
            .map_or(&[], |dist| dist.called_workflows.as_slice()),
        report,
    );
    let external = crate::external::verify(config, root);
    push(
        report,
        "local.release.external-files",
        external.is_ok(),
        "external tool identity, input hashes and output hashes match the recorded baseline",
        external.map_or_else(
            |error| error.to_string(),
            |()| "matches the validated snapshot; not generator authenticity".into(),
        ),
        "Review external changes and run acme sync with the pinned cargo-dist installed.",
    );
    push(
        report,
        "release.handoff",
        true,
        "fixed release-label handoff from a qualifying human-merged release PR",
        "configured handoff contract; live execution is not verified; direct native releases remain independent",
        "Review the handoff workflows. Doctor never activates handoff or cancels publication.",
    );
    if let Ok(dist) = dist {
        push(
            report,
            "release.dist",
            true,
            "effective project-owned source/version/targets",
            format!(
                "{}; cargo-dist {}; targets: {}",
                dist.source,
                dist.version,
                dist.targets.join(", ")
            ),
            "Edit project-owned cargo-dist configuration, then run its pinned generator.",
        );
        if let Some(tap) = dist.tap {
            let endpoint = format!("repos/{tap}");
            match github.get(&endpoint) {
                Ok(pages) => push(
                    report,
                    "github.release.homebrew-tap",
                    single_object(&pages).is_some_and(|repository| {
                        repository["full_name"]
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case(&tap))
                    }),
                    "existing configured Homebrew tap",
                    &tap,
                    "Create or select the tap separately; doctor does not provision it.",
                ),
                Err(error) => api_failure(report, "github.release.homebrew-tap", error),
            }
            check_homebrew_secrets(config, github, report);
        }
    }
}

fn check_homebrew_secrets(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let Some(app) = config.modules.release.homebrew_app() else {
        check_homebrew_tap_token(config, github, report);
        return;
    };
    for (id, detail) in [
        (
            "github.release.homebrew-app-installation",
            "Secret names do not prove that the GitHub App is installed on the tap.",
        ),
        (
            "github.release.homebrew-app-permissions",
            "Secret names do not prove that the GitHub App has contents: write access to the tap.",
        ),
        (
            "github.release.homebrew-branch-rules",
            "Static checks do not prove that tap branch rules allow the GitHub App to push.",
        ),
    ] {
        report.unverified.push(UnverifiedCheck {
            id: id.into(),
            detail: format!("{detail} The owner must verify this separately."),
        });
    }
    let metadata = github.get(&format!(
        "repos/{}/actions/secrets?per_page=100",
        config.repository
    ));
    for (id, name) in [
        (
            "github.release.homebrew-app-id-secret",
            app.app_id_secret
                .as_deref()
                .expect("validated App ID secret"),
        ),
        (
            "github.release.homebrew-app-private-key-secret",
            app.app_private_key_secret
                .as_deref()
                .expect("validated App private key secret"),
        ),
    ] {
        match &metadata {
            Ok(pages) if !pages.is_empty() && pages.iter().all(|page| page["secrets"].is_array()) => {
                let present = pages
                    .iter()
                    .filter_map(|page| page["secrets"].as_array())
                    .flatten()
                    .any(|secret| secret["name"] == name);
                push(
                    report,
                    id,
                    present,
                    format!("{name} name present"),
                    if present { "name present; value not read" } else { "name absent" },
                    &format!("Owner supplies {name} separately for the Homebrew GitHub App."),
                );
            }
            Ok(_) => report.unverified.push(UnverifiedCheck {
                id: id.into(),
                detail: format!("Secret-name metadata is unavailable or malformed; verify {name} with an administrator."),
            }),
            Err(error) => api_failure(report, id, *error),
        }
    }
}

fn check_homebrew_tap_token(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    match github.get(&format!("repos/{}/actions/secrets?per_page=100", config.repository)) {
        Ok(pages) if pages.iter().all(|page| page["secrets"].is_array()) => {
            let present = pages.iter().filter_map(|page| page["secrets"].as_array()).flatten().any(|secret| secret["name"] == "HOMEBREW_TAP_TOKEN");
            push(report, "github.release.homebrew-secret", present, "HOMEBREW_TAP_TOKEN name present", if present { "name present; value not read" } else { "name absent" }, "Owner supplies HOMEBREW_TAP_TOKEN separately with tap push access.");
        }
        Ok(_) => report.unverified.push(UnverifiedCheck { id: "github.release.homebrew-secret".into(), detail: "Secret-name metadata is unavailable or malformed; verify HOMEBREW_TAP_TOKEN with an administrator.".into() }),
        Err(error) => api_failure(report, "github.release.homebrew-secret", error),
    }
    report.unverified.push(UnverifiedCheck {
        id: "github.release.homebrew-permissions".into(),
        detail: "A secret name does not prove token push access or compatibility with tap branch rules. Owner must verify both; doctor never reads the value. GitHub publication can succeed while the tap fails.".into(),
    });
}

fn api_failure(report: &mut DoctorReport, id: &str, error: super::GitHubError) {
    report.unverified.push(UnverifiedCheck { id: id.into(), detail: format!("Read-only GitHub visibility unavailable ({error:?}); authenticate with appropriate read access and retry. This is not a passing prerequisite.") });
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
        report.unverified.push(UnverifiedCheck { id: "github.release.ruleset-bypass".into(), detail: "Default branch visibility is unavailable; verify repository metadata and retry with admin read access.".into() });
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
            report.unverified.push(UnverifiedCheck { id: "github.release.ruleset-bypass".into(), detail: format!("Active default-branch ruleset {name} omitted bypass_actors; retry with admin read access to verify this prerequisite.") });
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

fn action_pins(text: &str, called: &[String]) -> bool {
    let lines: Vec<_> = text
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("uses:") || line.starts_with("- uses:")
        })
        .collect();
    !lines.is_empty()
        && lines.iter().all(|line| {
            let reference = line.trim_start();
            let reference = reference.strip_prefix("- ").unwrap_or(reference);
            if reference
                .strip_prefix("uses:")
                .and_then(|value| value.trim().strip_prefix("$/"))
                .is_some_and(|path| called.iter().any(|workflow| workflow == path))
            {
                return true;
            }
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
