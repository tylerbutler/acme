use super::{DoctorReport, GitHubTransport, UnverifiedCheck, push};
use crate::FactoryConfig;
use crate::config::{
    ReleaseIntentImplementation, ReleaseIntentModuleConfig, ReleaseIntentSettings,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const WORKFLOWS: [&str; 2] = [
    ".github/workflows/changelog-check.yml",
    ".github/workflows/release-intent.yml",
];

const CHANGELOG_SCRIPT: &str = ".github/acme/link-changelog-prs.py";

pub(super) fn check_local(config: &FactoryConfig, root: &Path, report: &mut DoctorReport) {
    let Some(module) = enabled(config) else {
        return;
    };

    let prerequisites = crate::release_intent::preflight(config, root);
    push(
        report,
        "local.release-intent.prerequisites",
        prerequisites.is_ok(),
        "regular UTF-8 release-tool inputs and exact mise pins",
        prerequisites.as_ref().map_or_else(Clone::clone, |()| {
            "validated authored prerequisites".to_owned()
        }),
        "Fix the selected tool's authored inputs and exact root mise pin; doctor never runs release tools.",
    );

    let expected_outputs = expected_release_intent_outputs(config, root);
    for path in WORKFLOWS {
        let expected = expected_outputs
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

    let expected_script = expected_outputs
        .as_ref()
        .and_then(|outputs| outputs.get(CHANGELOG_SCRIPT))
        .map(Vec::as_slice);
    let script_matches = expected_script.is_some()
        && crate::render::read_regular(&root.join(CHANGELOG_SCRIPT))
            .is_ok_and(|actual| actual.as_deref() == expected_script);
    push(
        report,
        "local.release-intent.changelog-script",
        script_matches,
        "exact planned script bytes",
        if script_matches {
            "matches planned bytes"
        } else {
            "missing, unsafe or drifted"
        },
        "Review the script, then run acme sync.",
    );

    if crate::release_intent::load_native_changie(root, &BTreeMap::new())
        .is_ok_and(|native| !native.links_prs())
    {
        report.unverified.push(UnverifiedCheck {
            id: "unverified.release-intent.changelog-links".to_owned(),
            detail: format!(
                "Changelog entries will not link to their PRs. To link them, add this to changeFormat in .changie.yaml: {{{{with .Custom.PR}}}} ([#{{{{.}}}}](https://github.com/{}/pull/{{{{.}}}})){{{{end}}}}",
                config.repository
            ),
        });
    }

    report.unverified.extend([
        UnverifiedCheck {
            id: "unverified.release-intent.authored-semantics".to_owned(),
            detail: "Changie authored configuration semantics are not executed or verified."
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

    let _ = module;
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
    let ReleaseIntentSettings::Changie {
        app_id_secret,
        app_private_key_secret,
        ..
    } = &module.settings
    else {
        return;
    };
    let id = "github.release-intent.secret-names";
    let Some(names) = repository_secrets(github, prefix, id, report) else {
        return;
    };
    for (field, name) in [
        ("app-id", app_id_secret),
        ("app-private-key", app_private_key_secret),
    ] {
        push_secret(
            report,
            &format!("github.release-intent.secret.{field}"),
            &names,
            name,
        );
    }
}

/// Read repository secret names. Report a failure when GitHub does not list them.
pub(super) fn repository_secrets(
    github: &impl GitHubTransport,
    prefix: &str,
    id: &str,
    report: &mut DoctorReport,
) -> Option<BTreeSet<String>> {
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
            return None;
        }
    };
    let names = secret_names(&pages);
    if names.is_none() {
        push(
            report,
            id,
            false,
            "complete paginated repository secret-name metadata",
            "invalid, incomplete or ambiguous secret-name response",
            "Grant repository Secrets: read access and retry doctor; values are never read.",
        );
    }
    names
}

pub(super) fn push_secret(
    report: &mut DoctorReport,
    id: &str,
    names: &BTreeSet<String>,
    name: &str,
) {
    let present = names.contains(&name.to_ascii_uppercase());
    push(
        report,
        id,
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

fn enabled(config: &FactoryConfig) -> Option<&ReleaseIntentModuleConfig> {
    config
        .modules
        .release_intent
        .as_ref()
        .filter(|module| module.enabled)
        .filter(|module| module.implementation() == ReleaseIntentImplementation::Changie)
}

fn expected_release_intent_outputs(
    config: &FactoryConfig,
    root: &Path,
) -> Option<BTreeMap<&'static str, Vec<u8>>> {
    let preset = crate::presets::select(config).ok()?;
    let plan = crate::render::build_render_plan_for_root(config, root).ok()?;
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
