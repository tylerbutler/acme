use super::{
    DoctorReport, GitHubTransport, UnverifiedCheck, api_failure, push, single_object,
    split_repository,
};
use crate::presets::Preset;
use crate::{FactoryConfig, render};
use std::path::Path;

pub(super) fn check(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let result = crate::release::preflight(root);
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
    check_repository(config, github, &prefix, report);
    // Managed ruleset/Actions checks run in the calling doctor; not all effective policy is visible.
    report.unverified.push(UnverifiedCheck {
        id: "github.release.activation-policy".into(),
        detail: "Activation qualification requires the execution validator's effective branch policy, inherited rules, required-check application identities and token permissions. Normal doctor does not establish that full policy.".into(),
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
) {
    match github.get(prefix) {
        Ok(pages) => {
            let actual = single_object(&pages);
            let valid = actual.is_some_and(|repo| {
                repo["full_name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&config.repository))
                    && repo["id"].as_u64().is_some()
                    && repo["default_branch"]
                        .as_str()
                        .is_some_and(|branch| !branch.is_empty())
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
        }
        Err(error) => api_failure(report, "github.release.repository", error),
    }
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
