use super::{DoctorReport, GitHubTransport, UnverifiedCheck, push};
use crate::FactoryConfig;
use crate::config::{ChangiePinManagement, ReleaseIntentImplementation, ReleaseIntentModuleConfig};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const WORKFLOWS: [&str; 2] = [
    ".github/workflows/changelog-check.yml",
    ".github/workflows/release-intent.yml",
];

#[allow(clippy::items_after_statements, clippy::too_many_lines)]
pub(super) fn check_local(config: &FactoryConfig, root: &Path, report: &mut DoctorReport) {
    if enabled(config).is_none() {
        check_changie_pin(config, root, report);
        return;
    }

    let prerequisites = crate::release_intent::preflight_authored_inputs(config, root);
    push(
        report,
        "local.release-intent.prerequisites",
        prerequisites.is_ok(),
        "regular UTF-8 release-tool inputs",
        prerequisites.as_ref().map_or_else(Clone::clone, |()| {
            "validated authored prerequisites".to_owned()
        }),
        "Fix the selected tool's authored inputs and exact root mise pin; doctor never runs release tools.",
    );
    check_changie_pin(config, root, report);

    let expected_workflows = expected_release_intent_workflows(config);
    for path in WORKFLOWS {
        let expected = expected_workflows
            .as_ref()
            .and_then(|workflows| workflows.get(path))
            .map(Vec::as_slice);
        let actual = crate::render::read_regular(&root.join(path));
        let byte_match = expected.is_some()
            && actual
                .as_ref()
                .is_ok_and(|actual| actual.as_deref() == expected);
        let pins_valid = expected.is_some_and(valid_action_pins)
            && actual
                .as_ref()
                .is_ok_and(|actual| actual.as_deref().is_some_and(valid_action_pins));
        let passed = byte_match && pins_valid;
        push(
            report,
            if path == WORKFLOWS[0] {
                "local.release-intent.changelog-workflow"
            } else {
                "local.release-intent.release-workflow"
            },
            passed,
            "exact planned workflow bytes with full SHA pins and ratchet comments",
            if passed {
                "matches planned bytes and every action pin is valid"
            } else {
                "missing, unsafe, drifted, or not renderable from approved config"
            },
            "Review the workflow against the approved configuration, then run acme sync.",
        );
    }

    fn check_changie_pin(config: &FactoryConfig, root: &Path, report: &mut DoctorReport) {
        let active_changie = enabled(config)
            .filter(|module| module.implementation == ReleaseIntentImplementation::Changie);
        let Some(module) = active_changie else {
            match crate::render::release_intent_pin_claim(root) {
                Ok(Some(_)) => {
                    push(
                        report,
                        "local.release-intent.pin.claim",
                        false,
                        "no setting claim while Changie pin management is inactive",
                        "a managed setting claim remains",
                        "Run acme sync to relinquish the claim without changing the pin.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.pending",
                        false,
                        "no Changie pin ownership changes pending",
                        "the managed setting claim must be relinquished",
                        "Review `acme sync --check`, then run acme sync.",
                    );
                }
                Ok(None) => {}
                Err(error) => {
                    push(
                        report,
                        "local.release-intent.pin.claim",
                        false,
                        "valid setting ownership record with no active Changie claim",
                        error.to_string(),
                        "Run acme sync after reviewing the ownership record.",
                    );
                }
            }
            return;
        };
        let changie = module.changie.as_ref().expect("validated Changie config");
        let managed = changie.pin_management == ChangiePinManagement::Managed;
        let mise = crate::mise_pin::read_root(root);
        let (path, bytes) = match mise {
            Ok(mise) => mise,
            Err(error) => {
                push(
                    report,
                    "local.release-intent.pin.compatibility",
                    false,
                    "one exact Changie pin in the sole regular root mise file",
                    error,
                    "Fix the root mise file and exact Changie version; doctor does not write.",
                );
                if managed {
                    push(
                        report,
                        "local.release-intent.pin.claim",
                        false,
                        "matching release_intent setting claim",
                        "root mise file cannot be inspected",
                        "Run acme sync after correcting the root mise file.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.drift",
                        false,
                        "managed pin matches its recorded value and marker",
                        "root mise file cannot be inspected",
                        "Run acme sync after correcting the root mise file.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.pending",
                        false,
                        "no managed pin or ownership changes pending",
                        "the managed setting plan cannot be inspected",
                        "Run acme sync after correcting the root mise file.",
                    );
                }
                return;
            }
        };
        let current = crate::mise_pin::exact_pin(&path, &bytes);
        let compatible = current
            .as_ref()
            .is_ok_and(|version| crate::release_intent::is_exact_tool_version(version));
        push(
            report,
            "local.release-intent.pin.compatibility",
            compatible,
            "one exact Changie pin in the sole regular root mise file",
            current
                .as_ref()
                .map_or_else(Clone::clone, |version| format!("Changie pin is {version}")),
            "Set one exact Changie version in the root mise file; doctor does not write.",
        );

        let claim = crate::render::release_intent_pin_claim(root);
        let claim = match claim {
            Ok(claim) => claim,
            Err(error) => {
                if managed {
                    push(
                        report,
                        "local.release-intent.pin.claim",
                        false,
                        "matching release_intent setting claim",
                        error.to_string(),
                        "Run acme sync after reviewing the ownership record.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.drift",
                        false,
                        "managed pin matches its recorded value and marker",
                        "the ownership record is invalid",
                        "Run acme sync after reviewing the ownership record.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.pending",
                        false,
                        "no managed pin or ownership changes pending",
                        "the ownership record is invalid",
                        "Run acme sync after reviewing the ownership record.",
                    );
                }
                return;
            }
        };

        if managed {
            let configured = changie
                .pin_version
                .as_deref()
                .expect("validated managed pin configuration");
            let observed = crate::mise_pin::observe(&path, &bytes);
            let (form, value, marker) = match observed {
                Ok(state) => (state.form, state.value, state.marker),
                Err(error) => {
                    push(
                        report,
                        "local.release-intent.pin.claim",
                        false,
                        "matching release_intent setting claim",
                        error,
                        "Run acme sync after correcting the root mise file.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.drift",
                        false,
                        "managed pin matches its recorded value and marker",
                        "the Changie setting cannot be inspected",
                        "Run acme sync after correcting the root mise file.",
                    );
                    push(
                        report,
                        "local.release-intent.pin.pending",
                        false,
                        "no managed pin or ownership changes pending",
                        "the Changie setting cannot be inspected",
                        "Run acme sync after correcting the root mise file.",
                    );
                    return;
                }
            };
            let claim_matches = claim.as_ref().is_some_and(|claim| claim.path == path);
            push(
                report,
                "local.release-intent.pin.claim",
                claim_matches,
                "format-2 release_intent claim for this root file and tools.changie",
                if claim_matches {
                    "setting claim is present"
                } else {
                    "setting claim is missing or targets another root file"
                },
                "Run acme sync to record or repair the setting claim.",
            );
            let drifted = claim.as_ref().is_some_and(|claim| {
                value.as_deref() != Some(&claim.last_value) || form != Some(claim.form) || !marker
            });
            push(
                report,
                "local.release-intent.pin.drift",
                claim_matches && !drifted,
                "managed pin matches its recorded value and marker",
                if !claim_matches {
                    "no matching setting claim"
                } else if drifted {
                    "setting value, form, or marker differs from its record"
                } else {
                    "setting matches its record and marker"
                },
                "Run acme sync to reconcile the managed pin.",
            );
            let planned = crate::mise_pin::manage(&path, &bytes, configured);
            let pending = planned.as_ref() != Ok(&bytes)
                || claim
                    .as_ref()
                    .is_none_or(|claim| claim.last_value != configured || Some(claim.form) != form);
            push(
                report,
                "local.release-intent.pin.pending",
                !pending,
                "no managed pin or ownership changes pending",
                if pending {
                    "approved pin, marker, form, or ownership record needs sync"
                } else {
                    "managed setting and ownership record match config"
                },
                "Review `acme sync --check`, then run acme sync.",
            );
        } else if claim.is_some() {
            push(
                report,
                "local.release-intent.pin.claim",
                false,
                "no setting claim while pin management is validated or unmanaged",
                "a managed setting claim remains",
                "Run acme sync to relinquish the claim without changing the pin.",
            );
            push(
                report,
                "local.release-intent.pin.pending",
                false,
                "no setting ownership changes pending",
                "the managed setting claim must be relinquished",
                "Review `acme sync --check`, then run acme sync.",
            );
        }
    }

    report.unverified.extend([
        UnverifiedCheck {
            id: "unverified.release-intent.authored-semantics".to_owned(),
            detail:
                "Changie/Trellis authored configuration semantics are not executed or verified."
                    .to_owned(),
        },
        UnverifiedCheck {
            id: "unverified.release-intent.comment-delivery".to_owned(),
            detail: "Sticky comment delivery and fork-event behavior are not verified locally."
                .to_owned(),
        },
        UnverifiedCheck {
            id: "unverified.release-intent.execution".to_owned(),
            detail: "Release-PR execution and its proposed file changes are not verified."
                .to_owned(),
        },
        UnverifiedCheck {
            id: "unverified.release-intent.other-writers".to_owned(),
            detail: "Other automations writing the configured release branch are not discovered."
                .to_owned(),
        },
    ]);
}

pub(super) fn check_remote(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let Some(module) = enabled(config) else {
        return;
    };
    let id = "github.release-intent.secret-names";
    let endpoint = format!("{prefix}/actions/secrets?per_page=100");
    let pages = match github.get(&endpoint) {
        Ok(pages) => pages,
        Err(error) => {
            report.unverified.push(UnverifiedCheck {
                id: id.to_owned(),
                detail: format!(
                    "UNVERIFIED: cannot read repository secret names ({}).",
                    error.description()
                ),
            });
            return;
        }
    };
    let Some(names) = secret_names(&pages) else {
        push(
            report,
            id,
            false,
            "complete paginated repository secret-name metadata",
            "invalid, incomplete or ambiguous secret-name response",
            "Grant repository Secrets: read access and retry doctor; values are never read.",
        );
        return;
    };
    for (field, name) in [
        ("app-id", module.app_id_secret.as_str()),
        ("app-private-key", module.app_private_key_secret.as_str()),
    ] {
        let present = names.contains(&name.to_ascii_uppercase());
        push(
            report,
            &format!("github.release-intent.secret.{field}"),
            present,
            format!("configured repository secret name {name} is present"),
            if present {
                "name is present; App scope and permissions remain unverified"
            } else {
                "configured repository secret name is absent"
            },
            "Add the configured repository secret name without exposing its value.",
        );
    }
}

fn enabled(config: &FactoryConfig) -> Option<&ReleaseIntentModuleConfig> {
    config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
}

fn expected_release_intent_workflows(
    config: &FactoryConfig,
) -> Option<BTreeMap<&'static str, Vec<u8>>> {
    let preset = crate::presets::select(config).ok()?;
    let plan = crate::render::build_render_plan(config).ok()?;
    let mut workflows = BTreeMap::new();
    for output in &plan.outputs {
        if output.module == "release_intent" {
            let bytes = crate::render::render_planned_output(output, preset, None).ok()?;
            workflows.insert(output.path, bytes);
        }
    }
    Some(workflows)
}

fn valid_action_pins(contents: &[u8]) -> bool {
    let Ok(contents) = std::str::from_utf8(contents) else {
        return false;
    };
    let mut count = 0;
    for line in contents.lines().map(str::trim_start) {
        if !line.starts_with("uses:") && !line.starts_with("- uses:") {
            continue;
        }
        count += 1;
        let Some((_, reference)) = line.split_once("uses:") else {
            return false;
        };
        let Some((action, ratchet)) = reference.split_once("# ratchet:") else {
            return false;
        };
        let Some((_, sha)) = action.trim().rsplit_once('@') else {
            return false;
        };
        let sha = sha.trim();
        if sha.len() != 40
            || !sha.bytes().all(|byte| byte.is_ascii_hexdigit())
            || ratchet.trim().is_empty()
        {
            return false;
        }
    }
    count > 0
}

fn secret_names(pages: &[Value]) -> Option<BTreeSet<String>> {
    let total = pages.first()?.get("total_count")?.as_u64()?;
    let mut names = BTreeSet::new();
    for page in pages {
        if page.get("total_count")?.as_u64()? != total {
            return None;
        }
        for secret in page.get("secrets")?.as_array()? {
            let name = secret.get("name")?.as_str()?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                || !names.insert(name.to_ascii_uppercase())
            {
                return None;
            }
        }
    }
    (u64::try_from(names.len()).ok()? == total).then_some(names)
}
