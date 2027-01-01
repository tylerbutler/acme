use super::{
    DoctorReport, GitHubTransport, UnverifiedCheck, api_failure, push, single_object, stable_path,
};
use crate::FactoryConfig;
use crate::agent_catalog::workflow::environment_selection;
use crate::agent_catalog::{AgentModule, AgentModuleDefinition, AgentPathKind, agent_modules};
use crate::render::{ValidatedCompiledInputs, read_regular};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

const REVIEW: &str =
    "Review approved config and local files; doctor does not compile or rewrite agent assets.";
const CONSENT: &str = "Ask the owner to review drift. Activation, assignment, secrets and budgets need separate approval; --fix does not repair them.";

pub(super) fn check_local(
    config: &FactoryConfig,
    root: &Path,
    compiled_inputs: Option<&Path>,
    report: &mut DoctorReport,
) {
    check_local_with_modules(config, root, compiled_inputs, report, agent_modules());
}

pub fn check_local_with_modules(
    config: &FactoryConfig,
    root: &Path,
    compiled_inputs: Option<&Path>,
    report: &mut DoctorReport,
    modules: &[AgentModuleDefinition],
) {
    if !modules.iter().any(|module| module.enabled(config)) {
        return;
    }
    // Validate the root and authored files before the source planner reads them.
    let safe = modules
        .iter()
        .filter(|module| module.enabled(config))
        .flat_map(|module| module.authored_prerequisites)
        .all(|path| matches!(read_regular(&root.join(path)), Ok(Some(_))));
    let plan = if safe {
        crate::render::agent_sources::build_agent_source_plan_with_modules(config, root, modules)
            .map_err(|error| error.to_string())
    } else {
        Err("authored prerequisites are missing, unreadable or unsafe; require regular files declared by enabled agent modules".to_owned())
    };
    push(
        report,
        "local.agent.source-plan",
        plan.is_ok(),
        "valid approved agent source plan and authored prerequisites",
        plan.as_ref()
            .map_or_else(Clone::clone, |_| "validated source plan".to_owned()),
        REVIEW,
    );
    if let Ok(plan) = &plan {
        for output in &plan.outputs {
            compare_asset(root, output.path, &output.contents, report);
        }
        super::agent_failure::check_local(config, root, modules, plan, report);
    }
    let validated = compiled_inputs.map(|directory| {
        crate::render::compiled::validate_compiled_inputs_with_modules(
            config, root, directory, modules,
        )
    });
    let observed = match &validated {
        None => "compiled inputs were not supplied".to_owned(),
        Some(Ok(_)) => "validated reviewed input inventory and captured bytes".to_owned(),
        Some(Err(error)) => error.to_string(),
    };
    push(
        report,
        "local.agent.compiled-inputs",
        matches!(&validated, Some(Ok(_))),
        "reviewed compiled inputs matching approved config, versions, inventory and hashes",
        observed,
        "Supply --compiled-inputs DIR after explicit compilation and human review. Doctor never invokes the compiler. Hashes do not prove compiler trust.",
    );
    if let Some(Ok(validated)) = &validated {
        for output in &validated.outputs {
            if output.ownership.kind == AgentPathKind::CompilerOutput {
                compare_asset(root, output.ownership.path, &output.contents, report);
            }
        }
    }
    check_models(
        config,
        validated.as_ref().and_then(|result| result.as_ref().ok()),
        report,
        modules,
    );
}

fn check_models(
    config: &FactoryConfig,
    validated: Option<&ValidatedCompiledInputs>,
    report: &mut DoctorReport,
    modules: &[AgentModuleDefinition],
) {
    for module in modules {
        let Some(settings) = (module.settings)(config) else {
            continue;
        };
        let name = module.workflow_name;
        for (role, model) in [
            ("controller", settings.controller_model),
            ("detection", settings.detection_model),
        ] {
            information(
                report,
                &format!("agent.models.{name}.{role}.configured"),
                model.unwrap_or("omitted; gh-aw runtime defaults"),
            );
        }
        let lock_path = format!(".github/workflows/{name}.lock.yml");
        let lock = validated
            .and_then(|inputs| {
                inputs
                    .outputs
                    .iter()
                    .find(|output| output.ownership.path == lock_path)
            })
            .and_then(|output| std::str::from_utf8(&output.contents).ok());
        for (role, job) in [("controller", "agent"), ("detection", "detection")] {
            let selection = lock.and_then(|lock| environment_selection(lock, job, "COPILOT_MODEL"));
            information(
                report,
                &format!("agent.models.{name}.{role}.runtime-selection"),
                selection.unwrap_or("unavailable; no unambiguous validated runtime selection"),
            );
        }
        let fallback =
            lock.and_then(|lock| environment_selection(lock, "detection", "GH_AW_MODEL_FALLBACK"));
        information(
            report,
            &format!("agent.models.{name}.detection.runtime-fallback"),
            fallback.unwrap_or("unavailable; no validated runtime fallback"),
        );
        for model in settings.extra_models {
            information(
                report,
                &format!("agent.models.{name}.{}.configured", model.role),
                model.configured.as_str(),
            );
            let selection = lock.and_then(model.runtime_selection);
            information(
                report,
                &format!("agent.models.{name}.{}.runtime-selection", model.role),
                selection
                    .as_deref()
                    .unwrap_or("unavailable; no validated assignment model selection"),
            );
        }
        information(
            report,
            &format!("agent.models.{name}.usage-evidence"),
            "observed usage evidence unavailable; serving model unknown for every role; model separation is not verified",
        );
    }
}

fn information(report: &mut DoctorReport, id: &str, observed: &str) {
    push(
        report,
        id,
        true,
        "report selection metadata only, not serving-model or usage verification",
        observed,
        "No inference or workflow-log requests are made. Configured IDs and runtime expressions do not prove serving models or separation.",
    );
}

fn compare_asset(root: &Path, path: &str, expected: &[u8], report: &mut DoctorReport) {
    let actual = read_regular(&root.join(path));
    let passed = actual
        .as_ref()
        .is_ok_and(|actual| actual.as_deref() == Some(expected));
    push(
        report,
        &format!("local.agent.asset.{}", stable_path(path)),
        passed,
        "exact approved source/helper bytes or validated compiled lock bytes",
        if passed {
            "exact bytes match"
        } else if matches!(actual, Ok(Some(_))) {
            "file bytes differ"
        } else {
            "file is missing, unreadable or unsafe; require regular files and directory components"
        },
        REVIEW,
    );
}

pub(super) fn check_remote(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    check_remote_with_modules(config, github, prefix, report, agent_modules());
}

pub fn check_remote_with_modules(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
    modules: &[AgentModuleDefinition],
) {
    if !modules.iter().any(|module| module.enabled(config)) {
        return;
    }
    for module in modules {
        if module.enabled(config) {
            check_workflow(github, prefix, module.workflow_name, true, report);
        }
    }
    check_secrets(config, github, prefix, report, modules);
    super::agent_failure::check_remote(config, github, prefix, modules, report);
}

fn check_workflow(
    github: &impl GitHubTransport,
    prefix: &str,
    name: &str,
    active: bool,
    report: &mut DoctorReport,
) {
    let id = format!("github.agent.{name}.workflow-state");
    let pages = match github.get(&format!("{prefix}/actions/workflows/{name}.lock.yml")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, &id, error);
            return;
        }
    };
    let state = single_object(&pages).and_then(|object| object["state"].as_str());
    let passed = if active {
        state == Some("active")
    } else {
        matches!(
            state,
            Some("disabled_manually" | "disabled_inactivity" | "disabled_fork")
        )
    };
    push(
        report,
        &id,
        passed,
        if active {
            "active"
        } else {
            "disabled_manually, disabled_inactivity or disabled_fork"
        },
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
            .unwrap_or("invalid or ambiguous workflow state response"),
        CONSENT,
    );
}

fn check_secrets(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
    modules: &[AgentModuleDefinition],
) {
    let id = "github.agent.secret-names";
    let pages = match github.get(&format!("{prefix}/actions/secrets?per_page=100")) {
        Ok(pages) => pages,
        // Spec 0023 reports unreadable names as unverified. The other modules require them.
        Err(error)
            if modules
                .iter()
                .filter(|module| module.enabled(config))
                .all(|module| module.module == AgentModule::IssueManagement) =>
        {
            report.unverified.push(UnverifiedCheck {
                id: id.to_owned(),
                detail: format!(
                    "UNVERIFIED: cannot read repository secret names ({}).",
                    error.description()
                ),
            });
            return;
        }
        Err(error) => {
            api_failure(report, id, error);
            return;
        }
    };
    let Some(names) = secret_names(&pages) else {
        push(
            report,
            id,
            false,
            "complete paginated secret-name metadata",
            "invalid, incomplete or ambiguous secret-name response",
            CONSENT,
        );
        return;
    };
    push(
        report,
        id,
        true,
        "repository secret names only",
        format!("{names:?}; presence does not verify scopes or assignment capability"),
        CONSENT,
    );
    let required = modules
        .iter()
        .filter_map(|module| (module.settings)(config).map(|settings| (module, settings)))
        .flat_map(|(module, settings)| {
            std::iter::once(("inference", settings.inference_secret))
                .chain(settings.extra_secrets)
                .map(move |(role, name)| (format!("{}.{role}", module.workflow_name), name))
        });
    for (role, name) in required {
        let present = names.contains(&name.to_ascii_uppercase());
        push(
            report,
            &format!("github.agent.secret.{role}"),
            present,
            format!("configured secret name {name} is present"),
            if present {
                "name is present; scopes and assignment capability are unverified"
            } else {
                "configured secret name is absent"
            },
            CONSENT,
        );
    }
}

fn secret_names(pages: &[Value]) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let total = pages.first()?.get("total_count")?.as_u64()?;
    for page in pages {
        if page.get("total_count")?.as_u64()? != total {
            return None;
        }
        for secret in page.get("secrets")?.as_array()? {
            let name = secret.get("name")?.as_str()?;
            if name.is_empty()
                || name.len() > 255
                || name.starts_with(|character: char| character.is_ascii_digit())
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

#[cfg(test)]
mod tests {
    use super::environment_selection;

    #[test]
    fn model_selection_uses_job_names_when_detection_appears_first() {
        let lock = "jobs:\n  detection:\n    env:\n      COPILOT_MODEL: detector-choice\n  agent:\n    env:\n      COPILOT_MODEL: controller-choice\n";
        assert_eq!(
            environment_selection(lock, "agent", "COPILOT_MODEL"),
            Some("controller-choice")
        );
        assert_eq!(
            environment_selection(lock, "detection", "COPILOT_MODEL"),
            Some("detector-choice")
        );
    }

    #[test]
    fn missing_model_selection_does_not_use_another_jobs_value() {
        for (lock, controller, detection) in [
            (
                "jobs:\n  agent:\n    env:\n      OTHER: none\n  detection:\n    env:\n      COPILOT_MODEL: detector-choice\n",
                None,
                Some("detector-choice"),
            ),
            (
                "jobs:\n  agent:\n    env:\n      COPILOT_MODEL: controller-choice\n  detection:\n    env:\n      OTHER: none\n",
                Some("controller-choice"),
                None,
            ),
            (
                "jobs:\n  detection:\n    env:\n      COPILOT_MODEL: detector-choice\n",
                None,
                Some("detector-choice"),
            ),
        ] {
            assert_eq!(
                environment_selection(lock, "agent", "COPILOT_MODEL"),
                controller
            );
            assert_eq!(
                environment_selection(lock, "detection", "COPILOT_MODEL"),
                detection
            );
        }
    }
}
