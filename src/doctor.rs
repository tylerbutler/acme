use crate::config::CiManagement;
use crate::presets::{self, Preset};
use crate::{ConfigBinding, FactoryConfig, builtin_modules};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

mod agent_failure;
pub(crate) mod agents;
mod release;
mod release_intent;
mod repair;
mod review;
mod trellis;
pub use repair::{
    checkout_repository, run_doctor_fix, run_doctor_fix_with_compiled_inputs, supports_doctor_fix,
};

pub trait GitHubTransport {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError>;

    fn write(
        &self,
        _method: GitHubMethod,
        _endpoint: &str,
        _body: &Value,
    ) -> Result<(), GitHubError> {
        Err(GitHubError::PermissionDenied)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitHubMethod {
    Post,
    Patch,
    Put,
}

impl GitHubMethod {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Put => "PUT",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitHubError {
    AuthenticationRequired,
    PermissionDenied,
    ApiFailure,
}

impl GitHubError {
    const fn description(self) -> &'static str {
        match self {
            Self::AuthenticationRequired => "authentication required",
            Self::PermissionDenied => "insufficient permission",
            Self::ApiFailure => "GitHub API request failed",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Check {
    pub id: String,
    pub passed: bool,
    pub expected: String,
    pub observed: String,
    pub repair: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnverifiedCheck {
    pub id: String,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DoctorReport {
    pub checks: Vec<Check>,
    pub unverified: Vec<UnverifiedCheck>,
}

impl DoctorReport {
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }
}

impl std::fmt::Display for DoctorReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for check in &self.checks {
            let status = if check.passed { "PASS" } else { "FAIL" };
            writeln!(
                formatter,
                "{status} {} | expected: {:?} | observed: {:?} | repair: {}",
                check.id, check.expected, check.observed, check.repair
            )?;
        }
        for item in &self.unverified {
            writeln!(formatter, "UNVERIFIED {}: {}", item.id, item.detail)?;
        }
        writeln!(
            formatter,
            "DEFERRED deferred.path-author-enforcement: not implemented."
        )?;
        writeln!(
            formatter,
            "DEFERRED deferred.model-separation: not enforced."
        )?;
        writeln!(
            formatter,
            "DEFERRED deferred.token-scope-verification: token metadata is not verification."
        )
    }
}

#[must_use]
pub fn run_doctor(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
) -> DoctorReport {
    run_doctor_with_compiled_inputs(config, root, github, None)
}

/// Check reviewed agent inputs without compiling, activating workflows or reading secret values.
///
/// Callers must exclude concurrent filesystem writers, as with render and sync.
#[must_use]
pub fn run_doctor_with_compiled_inputs(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    compiled_inputs: Option<&Path>,
) -> DoctorReport {
    run_checks(config, root, github, compiled_inputs, DoctorMode::ReadOnly)
}

#[derive(Clone, Copy)]
enum DoctorMode {
    ReadOnly,
    Repair,
}

fn run_checks(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    compiled_inputs: Option<&Path>,
    mode: DoctorMode,
) -> DoctorReport {
    let mut report = DoctorReport {
        checks: Vec::new(),
        unverified: Vec::new(),
    };
    if let Err(error) = config.validate_local() {
        push(
            &mut report,
            "local.config",
            false,
            "valid local factory settings",
            error.to_string(),
            "Correct acme.github settings before local checks or GitHub reads.",
        );
        return report;
    }
    match crate::render::setting_checks(config, root) {
        Ok(checks) => {
            for (passed, detail) in checks {
                push(
                    &mut report,
                    "local.settings",
                    passed,
                    "configured value, marker and ownership record",
                    detail,
                    "Run acme sync for managed settings. Correct verify-only settings in the project file.",
                );
            }
        }
        Err(error) => push(
            &mut report,
            "local.settings.inputs",
            false,
            "safe setting files and valid claims",
            error.to_string(),
            "Correct the setting inputs before running acme sync.",
        ),
    }
    if crate::trellis::definitions(config).is_empty() {
        if config.modules.release.enabled() {
            release::check(config, root, github, &mut report);
        }
    } else {
        trellis::check(config, root, github, &mut report);
    }
    // Repair needs the full generated CLI inventory for its plan and fresh checks.
    let independent = matches!(mode, DoctorMode::ReadOnly)
        && !config.modules.ci.enabled()
        && !config.modules.merge.enabled();
    let preset = match presets::preflight_ci_with_settings(config, root, &BTreeMap::new()) {
        Ok((preset, _)) => preset,
        Err(error) => {
            push(
                &mut report,
                "local.ci.prerequisites",
                false,
                "supported native CI project inputs",
                error.to_string(),
                "Correct the selected CI implementation's native prerequisites.",
            );
            return report;
        }
    };
    review::check(config, github, &mut report);
    if independent
        || config.issue_automation_enabled()
        || preset != Preset::RustCli
        || config.modules.ci.management() == CiManagement::Existing
        || config.modules.release.enabled()
    {
        match crate::render::validate_config(config) {
            Ok(_) if independent || preset != Preset::RustCli => {
                run_planned_doctor(config, root, github, compiled_inputs, preset, &mut report);
                return report;
            }
            Ok(Preset::RustCli)
                if config.modules.ci.management() == CiManagement::Existing
                    || config.modules.release.enabled()
                    || config.issue_automation_enabled() =>
            {
                run_existing_cli_doctor(config, root, github, compiled_inputs, &mut report);
                return report;
            }
            Ok(_) => {}
            Err(error) => {
                push(
                    &mut report,
                    "local.preset",
                    false,
                    "supported public command preset",
                    error.to_string(),
                    "Use an approved supported CLI, Rust library, or Gleam library configuration.",
                );
                return report;
            }
        }
    }
    check_local(config, root, &mut report);
    agents::check_local(config, root, compiled_inputs, &mut report);
    release_intent::check_local(config, root, &mut report);
    check_generated_remote(config, github, &mut report);
    report
}

fn check_generated_remote(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let Some((owner, repository)) = split_repository(&config.repository) else {
        push(
            report,
            "github.repository-identity",
            false,
            "owner/repository",
            &config.repository,
            "Set acme.repository to a GitHub owner/repository name in factory.toml.",
        );
        return;
    };

    let prefix = format!("repos/{owner}/{repository}");
    check_labels(config, github, &prefix, report);
    check_ruleset(config, github, &prefix, report);
    check_repository_settings(config, github, &prefix, report);
    check_actions_settings(github, &prefix, report);
    agents::check_remote(config, github, &prefix, report);
    release_intent::check_remote(config, github, &prefix, report);
}

fn run_existing_cli_doctor(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    compiled_inputs: Option<&Path>,
    report: &mut DoctorReport,
) {
    let render_plan = match crate::render::build_render_plan_for_root(config, root) {
        Ok(plan) => plan,
        Err(error) => {
            push(
                report,
                "local.plan",
                false,
                "valid render plan for approved configuration",
                error.to_string(),
                "Review factory.toml against the existing Rust CLI contract.",
            );
            return;
        }
    };
    let selected_modules: BTreeSet<&str> = render_plan
        .modules
        .iter()
        .map(|module| module.name.as_str())
        .collect();
    let expected_ruleset = if config.modules.ci.management() == CiManagement::Existing {
        check_existing_cli_local(config, root, &render_plan, &selected_modules, report)
    } else {
        let inputs = presets::preflight_ci_with_settings(config, root, &BTreeMap::new())
            .ok()
            .and_then(|(_, inputs)| inputs);
        let expected = check_library_assets(
            root,
            &render_plan.outputs,
            Preset::RustCli,
            inputs.as_ref(),
            report,
        );
        if selected_modules.contains("ci") {
            check_ci_contract(config, root, report);
            check_action_pins(root, report);
        }
        if selected_modules.contains("issue-forms") {
            check_issue_forms(root, report);
        }
        expected
    };
    agents::check_local(config, root, compiled_inputs, report);
    release_intent::check_local(config, root, report);
    let Some((owner, repository)) = split_repository(&config.repository) else {
        push(
            report,
            "github.repository-identity",
            false,
            "owner/repository",
            &config.repository,
            "Set acme.repository to a GitHub owner/repository name in factory.toml.",
        );
        return;
    };
    let prefix = format!("repos/{owner}/{repository}");
    check_labels(config, github, &prefix, report);
    if selected_modules.contains("ruleset")
        || config
            .github
            .as_ref()
            .is_some_and(|github| github.ruleset.is_some())
    {
        check_planned_ruleset(config, expected_ruleset, github, &prefix, report);
    }
    check_repository_settings(config, github, &prefix, report);
    check_actions_settings(github, &prefix, report);
    agents::check_remote(config, github, &prefix, report);
    release_intent::check_remote(config, github, &prefix, report);
}

fn check_existing_cli_local(
    config: &FactoryConfig,
    root: &Path,
    render_plan: &crate::render::RenderPlan,
    selected_modules: &BTreeSet<&str>,
    report: &mut DoctorReport,
) -> Option<Value> {
    match presets::preflight_existing_cli(root) {
        Ok(()) => push(
            report,
            "local.cli.prerequisites",
            true,
            "supported single-package Rust 2024 CLI layout",
            "supported single-package Rust 2024 CLI layout",
            "No repair needed.",
        ),
        Err(error) => push(
            report,
            "local.cli.prerequisites",
            false,
            "supported single-package Rust 2024 CLI layout",
            error.to_string(),
            "Fix the local Rust CLI manifest, targets, lockfile, toolchain or Cargo config.",
        ),
    }
    for module in builtin_modules() {
        let Ok(manifest) = module.manifest() else {
            continue;
        };
        if !selected_modules.contains(manifest.name.as_str()) {
            continue;
        }
        push(
            report,
            &format!("local.module.{}", manifest.name),
            true,
            "valid built-in module manifest",
            "valid built-in module manifest",
            "No repair needed.",
        );
        let binding_valid = module_binding_matches(config, module.binding, &manifest.name);
        push(
            report,
            &format!("local.module.{}.config-binding", manifest.name),
            binding_valid,
            "module configuration enables its declared binding",
            if binding_valid {
                "module configuration matches its manifest"
            } else {
                "module configuration does not match its manifest"
            },
            "Review the module configuration and manifest together.",
        );
    }
    let expected_ruleset =
        check_library_assets(root, &render_plan.outputs, Preset::RustCli, None, report);
    report.unverified.push(UnverifiedCheck {
        id: "unverified.ci.existing-workflow".to_owned(),
        detail: "existing CI workflow existence, job names, event coverage, action pins, and toolchain use are not verified by doctor.".to_owned(),
    });
    report.unverified.push(UnverifiedCheck {
        id: "unverified.ci.existing-execution".to_owned(),
        detail: "existing CI MSRV execution, feature coverage, and actual run results are not verified by doctor.".to_owned(),
    });
    if selected_modules.contains("issue-forms") {
        check_issue_forms(root, report);
    }
    expected_ruleset
}

fn run_planned_doctor(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    compiled_inputs: Option<&Path>,
    preset: Preset,
    report: &mut DoctorReport,
) {
    let render_plan = match crate::render::build_render_plan_for_root(config, root) {
        Ok(plan) => plan,
        Err(error) => {
            push(
                report,
                "local.plan",
                false,
                "valid render plan for approved configuration",
                error.to_string(),
                "Review factory.toml against the selected module contracts.",
            );
            return;
        }
    };
    let selected_modules: BTreeSet<&str> = render_plan
        .modules
        .iter()
        .map(|module| module.name.as_str())
        .collect();
    let expected_ruleset = check_planned_local(
        config,
        root,
        &render_plan,
        &selected_modules,
        preset,
        report,
    );
    agents::check_local(config, root, compiled_inputs, report);
    release_intent::check_local(config, root, report);

    let Some((owner, repository)) = split_repository(&config.repository) else {
        push(
            report,
            "github.repository-identity",
            false,
            "owner/repository",
            &config.repository,
            "Set acme.repository to a GitHub owner/repository name in factory.toml.",
        );
        return;
    };

    let prefix = format!("repos/{owner}/{repository}");
    check_labels(config, github, &prefix, report);
    if selected_modules.contains("ruleset")
        || config
            .github
            .as_ref()
            .is_some_and(|github| github.ruleset.is_some())
    {
        check_planned_ruleset(config, expected_ruleset, github, &prefix, report);
    }
    check_repository_settings(config, github, &prefix, report);
    check_actions_settings(github, &prefix, report);
    agents::check_remote(config, github, &prefix, report);
    release_intent::check_remote(config, github, &prefix, report);
}

fn check_library_prerequisites(
    config: &FactoryConfig,
    root: &Path,
    preset: Preset,
    report: &mut DoctorReport,
) -> Option<presets::LibraryInputs> {
    if !config.modules.ci.enabled() {
        return None;
    }
    match presets::preflight_ci_with_settings(config, root, &BTreeMap::new()) {
        Ok((_, inputs)) => {
            push(
                report,
                "local.library.prerequisites",
                true,
                "supported native CI project layout and toolchain",
                format!("native CI kind={preset:?}, toolchain={inputs:?}"),
                "No repair needed.",
            );
            inputs
        }
        Err(error) => {
            push(
                report,
                "local.library.prerequisites",
                false,
                "supported single-package Rust 2024 library layout and toolchain",
                error.to_string(),
                "Fix the local Rust library layout, lockfile, Cargo config, or toolchain pin.",
            );
            None
        }
    }
}

fn check_planned_local(
    config: &FactoryConfig,
    root: &Path,
    render_plan: &crate::render::RenderPlan,
    selected_modules: &BTreeSet<&str>,
    preset: Preset,
    report: &mut DoctorReport,
) -> Option<Value> {
    let library_inputs = check_library_prerequisites(config, root, preset, report);

    for module in builtin_modules() {
        let Ok(manifest) = module.manifest() else {
            continue;
        };
        if !selected_modules.contains(manifest.name.as_str()) {
            continue;
        }
        push(
            report,
            &format!("local.module.{}", manifest.name),
            true,
            "valid built-in module manifest",
            "valid built-in module manifest",
            "No repair needed.",
        );
        let binding_valid = module_binding_matches(config, module.binding, &manifest.name);
        push(
            report,
            &format!("local.module.{}.config-binding", manifest.name),
            binding_valid,
            "module configuration enables its declared binding",
            if binding_valid {
                "module configuration matches its manifest"
            } else {
                "module configuration does not match its manifest"
            },
            "Review the module configuration and manifest together.",
        );
    }

    let expected_ruleset = check_library_assets(
        root,
        &render_plan.outputs,
        preset,
        library_inputs.as_ref(),
        report,
    );

    match config.modules.ci.management() {
        _ if !selected_modules.contains("ci") => {}
        CiManagement::Generated => {
            check_ci_contract(config, root, report);
            check_action_pins(root, report);
        }
        CiManagement::Existing => {
            report.unverified.push(UnverifiedCheck {
                id: "unverified.ci.existing-workflow".to_owned(),
                detail: if preset == Preset::GleamLibrary {
                    "existing CI workflow semantics, job names, event coverage, action pins, and toolchain use are not verified by doctor."
                } else {
                    "existing CI workflow existence, job names, event coverage, action pins, and toolchain use are not verified by doctor."
                }.to_owned(),
            });
            report.unverified.push(UnverifiedCheck {
                id: "unverified.ci.existing-execution".to_owned(),
                detail: if preset == Preset::GleamLibrary {
                    "existing CI coverage and actual run results are not verified by doctor."
                } else {
                    "existing CI MSRV execution, feature coverage, and actual run results are not verified by doctor."
                }.to_owned(),
            });
        }
    }

    if selected_modules.contains("issue-forms") {
        check_issue_forms(root, report);
    }
    expected_ruleset
}

fn check_library_assets(
    root: &Path,
    outputs: &[crate::render::PlannedOutput],
    preset: Preset,
    library_inputs: Option<&presets::LibraryInputs>,
    report: &mut DoctorReport,
) -> Option<Value> {
    let mut expected_ruleset = None;
    for output in outputs {
        if output.module == "release_intent" {
            continue;
        }
        if output.path == ".github/workflows/ci.yml"
            && preset == Preset::RustLibrary
            && library_inputs.is_none()
        {
            push(
                report,
                &format!("local.asset.{}", stable_path(output.path)),
                false,
                "matches the planned module asset",
                "cannot render CI asset because library prerequisites failed",
                "Fix local library prerequisites and review the CI asset; doctor does not rewrite files.",
            );
            continue;
        }
        let expected = match crate::render::render_planned_output(output, preset, library_inputs) {
            Ok(bytes) => bytes,
            Err(error) => {
                push(
                    report,
                    &format!("local.asset.{}", stable_path(output.path)),
                    false,
                    "valid planned module asset",
                    error.to_string(),
                    "Review factory.toml and local prerequisites.",
                );
                continue;
            }
        };
        if output.path == ".github/rulesets/main.json" {
            expected_ruleset = serde_json::from_slice::<Value>(&expected).ok();
        }
        let contents = crate::render::read_regular(&root.join(output.path));
        let passed = contents
            .as_ref()
            .is_ok_and(|actual| actual.as_deref() == Some(expected.as_slice()));
        push(
            report,
            &format!("local.asset.{}", stable_path(output.path)),
            passed,
            "matches the planned module asset",
            if passed {
                "matches the planned module asset".to_owned()
            } else if !matches!(&contents, Ok(Some(_))) {
                "file is missing or unreadable".to_owned()
            } else {
                "file differs from the planned module asset".to_owned()
            },
            "Review the local change against its planned asset; doctor does not rewrite files.",
        );
    }
    expected_ruleset
}

fn check_local(config: &FactoryConfig, root: &Path, report: &mut DoctorReport) {
    let plan = match crate::render::build_render_plan(config) {
        Ok(plan) => plan,
        Err(error) => {
            push(
                report,
                "local.plan",
                false,
                "valid resource composition",
                error.to_string(),
                "Review factory.toml and module declarations.",
            );
            return;
        }
    };
    for module in builtin_modules() {
        let manifest = module.manifest();
        let name = manifest
            .as_ref()
            .map_or("invalid-manifest", |value| value.name.as_str());
        if manifest.is_ok() && !plan.modules.iter().any(|selected| selected.name == name) {
            continue;
        }
        // The release doctor checks typed templates only when the release module is selected.
        if matches!(name, "github-release-execution" | "spec-issues") {
            continue;
        }
        if name == "release_intent"
            && !config
                .modules
                .release_intent
                .as_ref()
                .is_some_and(|module| module.enabled)
        {
            continue;
        }
        push(
            report,
            &format!("local.module.{name}"),
            manifest.is_ok(),
            "valid built-in module manifest",
            if manifest.is_ok() {
                "valid built-in module manifest"
            } else {
                "invalid built-in module manifest"
            },
            "Review the module manifest against the M2 contract.",
        );
        let binding_valid = manifest
            .as_ref()
            .is_ok_and(|manifest| module_binding_matches(config, module.binding, &manifest.name));
        push(
            report,
            &format!("local.module.{name}.config-binding"),
            binding_valid,
            "module configuration enables its declared binding",
            if binding_valid {
                "module configuration matches its manifest"
            } else {
                "module configuration does not match its manifest"
            },
            "Review the module configuration and manifest together.",
        );

        for asset in module.assets {
            if matches!(name, "release_intent" | "review") {
                continue;
            }
            check_local_module_asset(config, root, asset, report);
        }
    }

    let resources: Vec<_> = plan
        .outputs
        .into_iter()
        .filter(|output| {
            output.module == crate::render::resources::OWNER
                || output.path == crate::render::resources::CHOOSER
                || output.module == "review"
        })
        .collect();
    check_library_assets(root, &resources, Preset::RustCli, None, report);
    if config.modules.ci.enabled() {
        check_ci_contract(config, root, report);
        check_action_pins(root, report);
    }
    if config.modules.issue_forms_enabled() {
        check_issue_forms(root, report);
    }
}

fn uses_configurable_github_settings(config: &FactoryConfig) -> bool {
    config
        .modules
        .ci
        .as_ref()
        .is_some_and(|ci| ci.management() == CiManagement::Existing)
        || config
            .github
            .as_ref()
            .is_some_and(|github| github.repository.is_some() || github.ruleset.is_some())
}

fn check_local_module_asset(
    config: &FactoryConfig,
    root: &Path,
    asset: &crate::catalog::ModuleAsset,
    report: &mut DoctorReport,
) {
    let path = root.join(asset.output_path);
    let contents = crate::render::read_regular(&path);
    let (expected, label, repair): (std::borrow::Cow<'_, [u8]>, &str, &str) = if asset.output_path
        == ".github/rulesets/main.json"
    {
        match crate::render::expected_ruleset_bytes(config) {
            Ok(bytes) => (
                std::borrow::Cow::Owned(bytes),
                "planned module asset",
                "Review the local change against its planned asset; doctor does not rewrite files.",
            ),
            Err(error) => {
                push(
                    report,
                    &format!("local.asset.{}", stable_path(asset.output_path)),
                    false,
                    "valid planned module asset",
                    error.to_string(),
                    "Review factory.toml and local prerequisites.",
                );
                return;
            }
        }
    } else if matches!(
        asset.output_path,
        ".github/workflows/ci.yml" | ".github/actions/setup-rust/action.yml"
    ) {
        match crate::render::m2_byte_plan(config, root, &BTreeMap::new()).and_then(|plan| {
            plan.outputs
                .into_iter()
                .find(|output| output.path == asset.output_path)
                .map(|output| output.contents)
                .ok_or_else(|| crate::render::RenderPlanError("missing planned CI asset".into()))
        }) {
            Ok(bytes) => (
                std::borrow::Cow::Owned(bytes),
                "planned native CI asset",
                "Review the selected CI inputs.",
            ),
            Err(error) => {
                push(
                    report,
                    &format!("local.asset.{}", stable_path(asset.output_path)),
                    false,
                    "valid planned native CI asset",
                    error.to_string(),
                    "Correct the native CI prerequisites.",
                );
                return;
            }
        }
    } else {
        (
            std::borrow::Cow::Borrowed(asset.contents),
            "bundled module asset",
            "Review the local change against its module asset; doctor does not rewrite files.",
        )
    };
    let passed = contents
        .as_ref()
        .is_ok_and(|actual| actual.as_deref() == Some(expected.as_ref()));
    push(
        report,
        &format!("local.asset.{}", stable_path(asset.output_path)),
        passed,
        format!("matches the {label}"),
        if passed {
            format!("matches the {label}")
        } else if !matches!(&contents, Ok(Some(_))) {
            "file is missing or unreadable".to_owned()
        } else {
            format!("file differs from the {label}")
        },
        repair,
    );
}

fn check_ci_contract(config: &FactoryConfig, root: &Path, report: &mut DoctorReport) {
    let path = root.join(".github/workflows/ci.yml");
    let workflow = read_text(&path).unwrap_or_default();
    let document: serde_yaml_ng::Value = serde_yaml_ng::from_str(&workflow).unwrap_or_default();
    let jobs = document["jobs"].as_mapping();
    let checks = config.modules.ci.as_ref().unwrap().declared_checks();
    let checks_valid = !checks.is_empty()
        && checks.iter().all(|check| {
            jobs.is_some_and(|jobs| {
                jobs.values()
                    .any(|job| job["name"].as_str() == Some(check.as_str()))
            })
        });
    push(
        report,
        "local.ci.required-checks",
        checks_valid,
        "declared required checks appear in the CI workflow",
        format!("{checks:?}"),
        "Review the selected CI implementation and its declared check.",
    );

    let steps = config.modules.ci.as_ref().unwrap().steps();
    let commands_valid = !steps.is_empty()
        && steps.iter().all(|step| {
            jobs.is_some_and(|jobs| {
                jobs.values().any(|job| {
                    job["steps"].as_sequence().is_some_and(|steps| {
                        steps
                            .iter()
                            .any(|actual| actual["run"].as_str() == Some(step.command.as_str()))
                    })
                })
            })
        });
    push(
        report,
        "local.ci.steps",
        commands_valid,
        "all configured CI commands appear in the CI workflow",
        if commands_valid {
            "all configured CI commands are present".to_owned()
        } else {
            "one or more configured CI commands are missing".to_owned()
        },
        "Review the CI workflow and acme.modules.ci.steps together.",
    );
}

fn module_binding_matches(config: &FactoryConfig, binding: ConfigBinding, name: &str) -> bool {
    match binding {
        ConfigBinding::ModuleSection("modules.toolchain") => {
            name == "toolchain" && config.modules.toolchain.enabled()
        }
        ConfigBinding::ModuleSection("modules.ci") => name == "ci" && config.modules.ci.enabled(),
        ConfigBinding::ModuleSection("modules.spec_issues") => {
            name == "spec-issues" && config.modules.spec_issues.enabled()
        }
        ConfigBinding::ModuleSection("modules.next_build") => {
            name == "next_build" && config.modules.next_build.enabled()
        }
        ConfigBinding::ModuleSection("modules.agent_failure") => {
            name == "agent_failure" && config.modules.agent_failure.enabled()
        }
        ConfigBinding::ModuleSection("modules.review") => {
            name == "review" && config.modules.review.enabled()
        }
        ConfigBinding::ModuleSection("modules.issue_forms") => {
            name == "issue-forms" && config.modules.issue_forms_enabled()
        }
        ConfigBinding::ModuleSection("modules.release") => {
            name == "github-release-execution" && config.modules.release.enabled()
        }
        ConfigBinding::EnabledDependency("modules.intake") => {
            name == "issue-forms"
                && config
                    .modules
                    .issue_forms
                    .as_ref()
                    .is_some_and(|module| module.enabled)
        }
        ConfigBinding::HumanMerge => name == "ruleset" && config.modules.merge.enabled(),
        ConfigBinding::ModuleSection("modules.release_intent") => {
            name == "release_intent"
                && config
                    .modules
                    .release_intent
                    .as_ref()
                    .is_some_and(|module| module.enabled)
        }
        ConfigBinding::ModuleSection(_) | ConfigBinding::EnabledDependency(_) => false,
    }
}

fn check_action_pins(root: &Path, report: &mut DoctorReport) {
    let mut action_lines: Vec<String> = Vec::new();
    for path in [
        ".github/workflows/ci.yml",
        ".github/actions/setup-rust/action.yml",
    ] {
        if let Ok(contents) = read_text(&root.join(path)) {
            action_lines.extend(
                contents
                    .lines()
                    .filter(|line| {
                        let line = line.trim_start();
                        line.starts_with("uses:") || line.starts_with("- uses:")
                    })
                    .map(str::to_owned),
            );
        }
    }
    let pinned = !action_lines.is_empty()
        && action_lines.iter().all(|line| {
            let Some((_, action_reference)) = line.split_once("uses:") else {
                return false;
            };
            let action_reference = action_reference
                .split('#')
                .next()
                .unwrap_or_default()
                .trim();
            if action_reference.starts_with("./") {
                return true;
            }
            let Some((reference, ratchet)) = line.split_once("# ratchet:") else {
                return false;
            };
            let Some((_, version)) = reference
                .split_once("uses:")
                .and_then(|(_, reference)| reference.trim().split_once('@'))
            else {
                return false;
            };
            let sha = version.trim();
            sha.len() == 40
                && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
                && !ratchet.trim().is_empty()
        });
    push(
        report,
        "local.ci.action-pins",
        pinned,
        "all CI actions use SHA pins and ratchet comments",
        if pinned {
            "all action references are pinned"
        } else {
            "one or more action references are unpinned"
        },
        "Review action references and ratchet comments in the CI assets.",
    );
}

fn check_issue_forms(root: &Path, report: &mut DoctorReport) {
    let required_fields: [(&str, &[&str]); 4] = [
        ("idea.yml", &["goal", "acceptance", "non-goals"]),
        (
            "bug.yml",
            &["goal", "reproduction", "acceptance", "non-goals"],
        ),
        (
            "spec-request.yml",
            &["goal", "acceptance", "non-goals", "risks"],
        ),
        ("tracking.yml", &["goal", "completion", "non-goals"]),
    ];
    let form_assets: Vec<_> = builtin_modules()
        .iter()
        .filter(|module| module.binding == ConfigBinding::ModuleSection("modules.issue_forms"))
        .flat_map(|module| module.assets)
        .filter(|asset| asset.output_path.starts_with(".github/ISSUE_TEMPLATE/"))
        .collect();
    let mut actual_names: Vec<_> = form_assets
        .iter()
        .filter_map(|asset| asset.output_path.rsplit('/').next())
        .collect();
    actual_names.sort_unstable();
    let mut expected_names = vec!["bug.yml", "idea.yml", "spec-request.yml", "tracking.yml"];
    expected_names.sort_unstable();
    let inventory_valid = actual_names == expected_names;
    push(
        report,
        "local.issue-forms.inventory",
        inventory_valid,
        format!("{expected_names:?}"),
        format!("{actual_names:?}"),
        "Review the issue-form module inventory.",
    );

    for (filename, fields) in required_fields {
        let path = root.join(".github/ISSUE_TEMPLATE").join(filename);
        let contents = read_text(&path);
        let valid = contents.as_ref().is_ok_and(|form| {
            fields
                .iter()
                .all(|field| has_required_form_field(form, field))
        });
        push(
            report,
            &format!("local.issue-form.{}", filename.trim_end_matches(".yml")),
            valid,
            format!("required fields {fields:?}"),
            if contents.is_err() {
                "form is missing or unreadable".to_owned()
            } else if valid {
                format!("required fields {fields:?} are present")
            } else {
                "one or more required fields are missing or optional".to_owned()
            },
            "Review the issue form against its module asset.",
        );
    }
}

fn has_required_form_field(form: &str, field: &str) -> bool {
    let mut in_field = false;
    for line in form.lines() {
        if line.trim_start().starts_with("- type:") {
            if in_field {
                return false;
            }
            in_field = false;
        }
        if line.trim() == format!("id: {field}") {
            in_field = true;
        } else if in_field && line.trim() == "required: true" {
            return true;
        }
    }
    false
}

fn check_labels(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let expected = match crate::render::expected_labels(config) {
        Ok(labels) => labels,
        Err(error) => {
            push(
                report,
                "github.labels.expected",
                false,
                "valid composed label data",
                error.to_string(),
                "Review selected module label declarations.",
            );
            return;
        }
    };
    if expected.is_empty() {
        return;
    }
    let pages = match github.get(&format!("{prefix}/labels?per_page=100")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.labels.api", error);
            return;
        }
    };
    let observed: Vec<_> = pages
        .iter()
        .flat_map(|page| page.as_array().into_iter().flatten().cloned())
        .collect();

    for label in expected {
        let name = label.name.as_str();
        let matches: Vec<_> = observed
            .iter()
            .filter(|candidate| {
                candidate["name"]
                    .as_str()
                    .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
            })
            .collect();
        let expected_fields = json!({
            "name": name,
            "color": label.color,
            "description": label.description
        });
        let actual_fields = matches.first().map(|label| {
            json!({
                "name": label["name"],
                "color": label["color"],
                "description": label["description"]
            })
        });
        let valid = matches.len() == 1
            && actual_fields.as_ref().is_some_and(|actual| {
                actual["name"] == expected_fields["name"]
                    && actual["description"] == expected_fields["description"]
                    && semantic_equal(&expected_fields["color"], &actual["color"])
            });
        push(
            report,
            &format!("github.label.{}", stable_path(name)),
            valid,
            json_description(&expected_fields),
            actual_fields.as_ref().map_or_else(
                || format!("found {} matching labels", matches.len()),
                json_description,
            ),
            "Restore the managed label name, color, and description.",
        );
    }
}

fn check_planned_ruleset(
    config: &FactoryConfig,
    expected_ruleset: Option<Value>,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let expected_ruleset = expected_ruleset.or_else(|| {
        config
            .github
            .as_ref()
            .filter(|github| github.ruleset.is_some())
            .and_then(|_| crate::render::expected_ruleset(config).ok())
    });
    match expected_ruleset {
        Some(expected) if uses_configurable_github_settings(config) => {
            check_configured_ruleset(config, &expected, github, prefix, report);
        }
        Some(expected) => check_ruleset_against(&expected, github, prefix, report),
        None => push(
            report,
            "github.ruleset.expected",
            false,
            "valid planned ruleset data",
            "invalid planned ruleset data",
            "Review the ruleset module configuration.",
        ),
    }
}

fn check_ruleset(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let expected = crate::render::expected_ruleset(config).map_err(|_| ());
    let Ok(expected) = expected else {
        push(
            report,
            "github.ruleset.expected",
            false,
            "valid bundled ruleset data",
            "invalid bundled ruleset data",
            "Review the ruleset module asset.",
        );
        return;
    };
    if uses_configurable_github_settings(config) {
        check_configured_ruleset(config, &expected, github, prefix, report);
    } else {
        check_ruleset_against(&expected, github, prefix, report);
    }
}

fn check_configured_ruleset(
    config: &FactoryConfig,
    expected: &Value,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    add_configured_unverified(config, report);
    let pages = match github.get(&format!("{prefix}/rulesets?per_page=100")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.ruleset.api", error);
            return;
        }
    };
    let name = expected["name"].as_str().unwrap_or_default();
    let Some(id) = configured_ruleset_id(&pages, name, report) else {
        return;
    };
    let pages = match github.get(&format!("{prefix}/rulesets/{id}")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.ruleset.details", error);
            return;
        }
    };
    let Some(actual) = single_object(&pages) else {
        push(
            report,
            "github.ruleset.details",
            false,
            "one ruleset object",
            "invalid or ambiguous ruleset response",
            "Retry the read and review repository permissions if the failure continues.",
        );
        return;
    };
    compare_configured_ruleset(config, expected, actual, report);
}

fn configured_ruleset_id(pages: &[Value], name: &str, report: &mut DoctorReport) -> Option<u64> {
    if pages.is_empty() {
        push(
            report,
            "github.ruleset.list",
            false,
            "all pages of ruleset objects",
            "the API returned no pages",
            "Retry the read and review repository permissions if the failure continues.",
        );
        return None;
    }
    let mut rulesets = Vec::new();
    for page in pages {
        let Some(items) = page.as_array() else {
            push(
                report,
                "github.ruleset.list",
                false,
                "all pages contain ruleset arrays",
                "a malformed ruleset page was returned",
                "Retry the read and review repository permissions if the failure continues.",
            );
            return None;
        };
        if items
            .iter()
            .any(|item| !item.is_object() || item.get("name").and_then(Value::as_str).is_none())
        {
            push(
                report,
                "github.ruleset.list",
                false,
                "ruleset list entries with names",
                "a malformed ruleset entry was returned",
                "Retry the read and review repository permissions if the failure continues.",
            );
            return None;
        }
        rulesets.extend(items);
    }
    let matches: Vec<_> = rulesets
        .iter()
        .filter(|ruleset| ruleset["name"].as_str() == Some(name))
        .collect();
    if matches.len() != 1 {
        push(
            report,
            "github.ruleset.unique-name",
            false,
            format!("exactly one ruleset named {name:?}"),
            format!("found {} rulesets named {name:?}", matches.len()),
            "Resolve duplicate or missing configured rulesets by human-reviewed settings changes.",
        );
        return None;
    }
    push(
        report,
        "github.ruleset.unique-name",
        true,
        format!("exactly one ruleset named {name:?}"),
        format!("found exactly one ruleset named {name:?}"),
        "No repair needed.",
    );
    let Some(id) = matches[0]["id"].as_u64().filter(|id| *id > 0) else {
        push(
            report,
            "github.ruleset.details",
            false,
            "a positive numeric ruleset ID",
            "the configured ruleset has no usable ID",
            "Review the GitHub API response and repository permissions.",
        );
        return None;
    };
    Some(id)
}

fn add_configured_unverified(config: &FactoryConfig, report: &mut DoctorReport) {
    let settings = config.effective_ruleset_settings();
    let unpinned: Vec<_> = settings
        .required_status_checks
        .iter()
        .filter(|check| check.integration_id.is_none())
        .map(|check| check.context.as_str())
        .collect();
    if !settings.required_review_thread_resolution {
        report.unverified.push(UnverifiedCheck {
            id: "unverified.ruleset.thread-resolution".to_owned(),
            detail: "this ruleset does not require thread resolution.".to_owned(),
        });
    }
    if config
        .effective_repository_settings()
        .has_projects
        .is_none()
    {
        report.unverified.push(UnverifiedCheck {
            id: "unverified.repository.has-projects".to_owned(),
            detail: "the repository setting was not checked.".to_owned(),
        });
    }
    if !unpinned.is_empty() {
        report.unverified.push(UnverifiedCheck {
            id: "unverified.ruleset.check-integrations".to_owned(),
            detail: format!(
                "check contexts {unpinned:?} use context-only comparison; their app identities were not verified."
            ),
        });
    }
    report.unverified.push(UnverifiedCheck {
        id: "unverified.ruleset.unsupported-parameters".to_owned(),
        detail: "unmodeled parameters and other rulesets' effective protection were not verified."
            .to_owned(),
    });
}

fn compare_configured_ruleset(
    config: &FactoryConfig,
    expected: &Value,
    actual: &Value,
    report: &mut DoctorReport,
) {
    compare_exact_field(
        report,
        "github.ruleset.name",
        &expected["name"],
        &actual["name"],
        "Restore the configured ruleset name.",
    );
    for field in ["target", "enforcement"] {
        compare_exact_field(
            report,
            &format!("github.ruleset.{field}"),
            &expected[field],
            &actual[field],
            "Restore the configured ruleset field.",
        );
    }
    compare_field(
        report,
        "github.ruleset.branch-conditions",
        &normalized_array(&expected["conditions"]["ref_name"]),
        &normalized_array(&actual["conditions"]["ref_name"]),
        "Restore the configured branch conditions.",
    );

    let Some(expected_rules) = strict_rule_map(&expected["rules"]) else {
        push(
            report,
            "github.ruleset.expected",
            false,
            "valid planned ruleset rules",
            "malformed planned rules",
            "Review the ruleset module configuration.",
        );
        return;
    };
    let Some(actual_rules) = strict_rule_map(&actual["rules"]) else {
        push(
            report,
            "github.ruleset.rule-types",
            false,
            "unique supported rules with string types",
            "missing, malformed or duplicate rules",
            "Restore the configured rules in the named ruleset.",
        );
        return;
    };
    let expected_types: Vec<_> = expected_rules.keys().copied().collect();
    let actual_types: Vec<_> = actual_rules.keys().copied().collect();
    compare_field(
        report,
        "github.ruleset.rule-types",
        &json!(expected_types),
        &json!(actual_types),
        "Restore the configured rules in the named ruleset.",
    );

    compare_rule_parameters(&expected_rules, &actual_rules, "configured", report);
    compare_configured_bypass_actors(&expected["bypass_actors"], &actual["bypass_actors"], report);
    compare_configured_status_checks(config, &expected_rules, &actual_rules, report);
}

fn strict_rule_map(value: &Value) -> Option<BTreeMap<&str, &Value>> {
    let rules = value.as_array()?;
    let mut result = BTreeMap::new();
    for rule in rules {
        if !rule.is_object() {
            return None;
        }
        let kind = rule["type"].as_str()?;
        if result.insert(kind, rule).is_some() {
            return None;
        }
    }
    Some(result)
}

fn compare_rule_parameters(
    expected_rules: &BTreeMap<&str, &Value>,
    actual_rules: &BTreeMap<&str, &Value>,
    adjective: &str,
    report: &mut DoctorReport,
) {
    if let (Some(expected_pr), Some(actual_pr)) = (
        expected_rules.get("pull_request"),
        actual_rules.get("pull_request"),
    ) {
        let expected_parameters = &expected_pr["parameters"];
        let actual_parameters = &actual_pr["parameters"];
        for field in [
            "required_approving_review_count",
            "dismiss_stale_reviews_on_push",
            "require_code_owner_review",
            "require_last_push_approval",
            "require_extra_approval_for_unattributed_changes",
            "required_review_thread_resolution",
        ] {
            compare_field(
                report,
                &format!("github.ruleset.pull-request.{field}"),
                &expected_parameters[field],
                &actual_parameters[field],
                &format!("Restore the {adjective} pull-request review setting."),
            );
        }
        compare_field(
            report,
            "github.ruleset.pull-request.merge-methods",
            &normalized_array(&expected_parameters["allowed_merge_methods"]),
            &normalized_array(&actual_parameters["allowed_merge_methods"]),
            &format!("Restore the {adjective} allowed merge methods."),
        );
    }
    if let (Some(expected_checks), Some(actual_checks)) = (
        expected_rules.get("required_status_checks"),
        actual_rules.get("required_status_checks"),
    ) {
        let expected_parameters = &expected_checks["parameters"];
        let actual_parameters = &actual_checks["parameters"];
        for field in [
            "strict_required_status_checks_policy",
            "do_not_enforce_on_create",
        ] {
            compare_field(
                report,
                &format!("github.ruleset.status-checks.{field}"),
                &expected_parameters[field],
                &actual_parameters[field],
                &format!("Restore the {adjective} required-status-check setting."),
            );
        }
    }
}

fn compare_configured_bypass_actors(expected: &Value, actual: &Value, report: &mut DoctorReport) {
    let expected = bypass_actor_tuples(expected);
    let actual = bypass_actor_tuples(actual);
    let passed = expected.is_some() && actual.is_some() && expected == actual;
    push(
        report,
        "github.ruleset.bypass-actors",
        passed,
        expected.as_ref().map_or_else(
            || "valid actor tuples".to_owned(),
            |tuples| format!("{tuples:?}"),
        ),
        actual.as_ref().map_or_else(
            || "missing or malformed actor tuples".to_owned(),
            |tuples| format!("{tuples:?}"),
        ),
        if passed {
            "No repair needed."
        } else {
            "Restore the configured bypass actor tuples."
        },
    );
}

fn bypass_actor_tuples(value: &Value) -> Option<Vec<(String, i64, String)>> {
    let mut tuples = Vec::new();
    let mut identities = BTreeSet::new();
    for actor in value.as_array()? {
        let actor_type = actor["actor_type"].as_str()?;
        let actor_id = actor["actor_id"].as_i64()?;
        let mode = actor["bypass_mode"].as_str()?;
        if actor_id <= 0
            || !matches!(actor_type, "Integration" | "RepositoryRole" | "Team")
            || !matches!(mode, "always" | "pull_request")
            || !identities.insert((actor_type.to_owned(), actor_id))
        {
            return None;
        }
        tuples.push((actor_type.to_owned(), actor_id, mode.to_owned()));
    }
    tuples.sort_unstable();
    Some(tuples)
}

fn planned_status_contexts<'a>(
    checks: &'a [Value],
    report: &mut DoctorReport,
) -> Option<BTreeMap<&'a str, Option<i64>>> {
    let mut expected_by_context = BTreeMap::new();
    for check in checks {
        let Some(context) = check["context"].as_str() else {
            push(
                report,
                "github.ruleset.required-ci",
                false,
                "status entries with string contexts",
                "malformed planned context",
                "Review the ruleset module configuration.",
            );
            return None;
        };
        if expected_by_context
            .insert(context, check["integration_id"].as_i64())
            .is_some()
        {
            push(
                report,
                "github.ruleset.required-ci",
                false,
                "unique planned status contexts",
                format!("duplicate context {context:?}"),
                "Review the ruleset module configuration.",
            );
            return None;
        }
    }
    Some(expected_by_context)
}

type ObservedStatusContexts<'a> = (BTreeMap<&'a str, Option<Value>>, Vec<(&'a str, Value)>);

fn observed_status_contexts<'a>(
    checks: &'a [Value],
    check_integration_ids: bool,
    report: &mut DoctorReport,
) -> Option<ObservedStatusContexts<'a>> {
    let mut actual_by_context = BTreeMap::new();
    let mut invalid_ids = Vec::new();
    for check in checks {
        if !check.is_object() {
            push(
                report,
                "github.ruleset.required-ci",
                false,
                "status entries with contexts",
                "malformed status entry",
                "Restore well-formed required status check entries.",
            );
            return None;
        }
        let Some(context) = check["context"].as_str() else {
            push(
                report,
                "github.ruleset.required-ci",
                false,
                "status entries with string contexts",
                "malformed status context",
                "Restore well-formed required status check entries.",
            );
            return None;
        };
        let integration_id = check.get("integration_id");
        if check_integration_ids {
            if let Some(id) = integration_id {
                if !id.is_null()
                    && !id.as_number().is_some_and(|number| {
                        number.as_i64().is_some() || number.as_u64().is_some()
                    })
                {
                    invalid_ids.push((context, id.clone()));
                }
            }
        }
        if actual_by_context
            .insert(context, integration_id.cloned())
            .is_some()
        {
            push(
                report,
                "github.ruleset.required-ci",
                false,
                "unique observed required status contexts",
                format!("duplicate context {context:?}"),
                "Remove duplicate required status check entries.",
            );
            return None;
        }
    }
    Some((actual_by_context, invalid_ids))
}

fn compare_configured_status_checks(
    _config: &FactoryConfig,
    expected_rules: &BTreeMap<&str, &Value>,
    actual_rules: &BTreeMap<&str, &Value>,
    report: &mut DoctorReport,
) {
    let expected = expected_rules
        .get("required_status_checks")
        .and_then(|rule| rule["parameters"]["required_status_checks"].as_array());
    let actual = actual_rules
        .get("required_status_checks")
        .and_then(|rule| rule["parameters"]["required_status_checks"].as_array());
    let Some((expected, actual)) = expected.zip(actual) else {
        push(
            report,
            "github.ruleset.required-ci",
            false,
            "well-formed planned and observed required status checks",
            "missing or malformed required status checks",
            "Restore the configured required status checks.",
        );
        return;
    };
    let Some(expected_by_context) = planned_status_contexts(expected, report) else {
        return;
    };
    let Some((actual_by_context, invalid_ids)) = observed_status_contexts(actual, true, report)
    else {
        return;
    };
    let mut expected_contexts: Vec<_> = expected_by_context.keys().copied().collect();
    let mut actual_contexts: Vec<_> = actual_by_context.keys().copied().collect();
    expected_contexts.sort_unstable();
    actual_contexts.sort_unstable();
    let contexts_match = expected_contexts == actual_contexts;
    push(
        report,
        "github.ruleset.required-ci",
        contexts_match,
        format!("{expected_contexts:?}"),
        format!("{actual_contexts:?}"),
        if contexts_match {
            "No repair needed."
        } else {
            "Restore the configured required status check contexts."
        },
    );

    compare_configured_integration_ids(
        &expected_by_context,
        &actual_by_context,
        &invalid_ids,
        report,
    );
}

fn compare_configured_integration_ids(
    expected_by_context: &BTreeMap<&str, Option<i64>>,
    actual_by_context: &BTreeMap<&str, Option<Value>>,
    invalid_ids: &[(&str, Value)],
    report: &mut DoctorReport,
) {
    let pinned: Vec<_> = expected_by_context
        .iter()
        .filter_map(|(context, id)| id.map(|id| (*context, id)))
        .collect();
    if !pinned.is_empty() {
        let observed: Vec<_> = pinned
            .iter()
            .map(|(context, _)| (*context, actual_by_context.get(context).cloned().flatten()))
            .collect();
        let unpinned_invalid: Vec<_> = invalid_ids
            .iter()
            .filter(|(context, _)| !pinned.iter().any(|(pinned_ctx, _)| pinned_ctx == context))
            .collect();
        let ids_match = invalid_ids.is_empty()
            && pinned.iter().all(|(context, expected)| {
                actual_by_context
                    .get(context)
                    .is_some_and(|actual| actual.as_ref() == Some(&json!(expected)))
            });
        let (expected_detail, observed_detail) = if unpinned_invalid.is_empty() {
            (format!("{pinned:?}"), format!("{observed:?}"))
        } else {
            (
                format!(
                    "{pinned:?}; missing, null or integer integration IDs for unpinned contexts"
                ),
                format!("{observed:?}; malformed integration IDs: {unpinned_invalid:?}"),
            )
        };
        push(
            report,
            "github.ruleset.integration-ids",
            ids_match,
            expected_detail,
            observed_detail,
            if ids_match {
                "No repair needed."
            } else {
                "Restore the configured GitHub App integration IDs for required checks."
            },
        );
    } else if !invalid_ids.is_empty() {
        push(
            report,
            "github.ruleset.integration-ids",
            false,
            "missing, null or integer integration IDs for unpinned contexts",
            format!("malformed integration IDs: {invalid_ids:?}"),
            "Use an integer GitHub App ID or omit the integration_id claim.",
        );
    }
}

fn check_ruleset_against(
    expected: &Value,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let pages = match github.get(&format!("{prefix}/rulesets?per_page=100")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.ruleset.api", error);
            return;
        }
    };
    let rulesets: Vec<_> = pages
        .iter()
        .flat_map(|page| page.as_array().into_iter().flatten().cloned())
        .collect();
    let matches: Vec<_> = rulesets
        .iter()
        .filter(|ruleset| ruleset["name"].as_str() == Some("main"))
        .collect();
    if matches.len() != 1 {
        push(
            report,
            "github.ruleset.unique-main",
            false,
            "exactly one ruleset named main",
            format!("found {} rulesets named main", matches.len()),
            "Resolve duplicate or missing main rulesets by human-reviewed settings changes.",
        );
        return;
    }
    push(
        report,
        "github.ruleset.unique-main",
        true,
        "exactly one ruleset named main",
        "found exactly one ruleset named main",
        "No repair needed.",
    );
    let Some(id) = matches[0]["id"].as_u64() else {
        push(
            report,
            "github.ruleset.details",
            false,
            "a ruleset ID",
            "the main ruleset has no usable ID",
            "Review the GitHub API response and repository permissions.",
        );
        return;
    };
    let pages = match github.get(&format!("{prefix}/rulesets/{id}")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.ruleset.details", error);
            return;
        }
    };
    let Some(actual) = single_object(&pages) else {
        push(
            report,
            "github.ruleset.details",
            false,
            "one ruleset object",
            "invalid or ambiguous ruleset response",
            "Retry the read and review repository permissions if the failure continues.",
        );
        return;
    };
    compare_ruleset(expected, actual, report);
}

fn compare_ruleset(expected: &Value, actual: &Value, report: &mut DoctorReport) {
    for field in ["name", "target", "enforcement"] {
        compare_field(
            report,
            &format!("github.ruleset.{field}"),
            &expected[field],
            &actual[field],
            "Restore the managed main ruleset field.",
        );
    }
    compare_field(
        report,
        "github.ruleset.no-bypass",
        &json!([]),
        actual.get("bypass_actors").unwrap_or(&Value::Null),
        "Remove bypass actors from the managed main ruleset.",
    );
    compare_field(
        report,
        "github.ruleset.branch-conditions",
        &normalized_array(&expected["conditions"]["ref_name"]),
        &normalized_array(&actual["conditions"]["ref_name"]),
        "Restore the managed main branch conditions.",
    );

    let expected_rules = rule_map(expected);
    let actual_rules = rule_map(actual);
    let expected_types: Vec<_> = expected_rules.keys().copied().collect();
    let actual_types: Vec<_> = actual_rules.keys().copied().collect();
    compare_field(
        report,
        "github.ruleset.rule-types",
        &json!(expected_types),
        &json!(actual_types),
        "Restore the managed rules in the main ruleset.",
    );

    compare_rule_parameters(&expected_rules, &actual_rules, "managed", report);
    if let (Some(expected_checks), Some(actual_checks)) = (
        expected_rules.get("required_status_checks"),
        actual_rules.get("required_status_checks"),
    ) {
        let expected_contexts =
            status_contexts(&expected_checks["parameters"]["required_status_checks"]);
        let actual_contexts =
            status_contexts(&actual_checks["parameters"]["required_status_checks"]);
        compare_field(
            report,
            "github.ruleset.required-ci",
            &json!(expected_contexts),
            &json!(actual_contexts),
            "Require CI in the main ruleset.",
        );
        if let (Some(expected), Some(actual)) = (
            expected_checks["parameters"]["required_status_checks"].as_array(),
            actual_checks["parameters"]["required_status_checks"].as_array(),
        ) && let Some(expected) = planned_status_contexts(expected, report)
            && let Some((actual, invalid)) = observed_status_contexts(actual, true, report)
        {
            compare_configured_integration_ids(&expected, &actual, &invalid, report);
        }
    }
}

fn check_repository_settings(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let pages = match github.get(prefix) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.repository-settings.api", error);
            return;
        }
    };
    let Some(actual) = single_object(&pages) else {
        push(
            report,
            "github.repository-settings.api",
            false,
            "one repository object",
            "invalid or ambiguous repository response",
            "Retry the read and review repository permissions if the failure continues.",
        );
        return;
    };

    let expected = config.effective_repository_settings();
    for (field, expected) in [
        ("allow_auto_merge", expected.allow_auto_merge),
        ("allow_merge_commit", expected.allow_merge_commit),
        ("allow_rebase_merge", expected.allow_rebase_merge),
        ("allow_squash_merge", expected.allow_squash_merge),
        ("delete_branch_on_merge", expected.delete_branch_on_merge),
        ("has_wiki", expected.has_wiki),
    ] {
        compare_field(
            report,
            &format!("github.repository.{field}"),
            &json!(expected),
            &actual[field],
            "Restore the documented repository merge settings.",
        );
    }
    if let Some(expected) = expected.has_projects {
        compare_field(
            report,
            "github.repository.has_projects",
            &json!(expected),
            &actual["has_projects"],
            "Restore the configured has_projects repository setting.",
        );
    }
}

fn check_actions_settings(github: &impl GitHubTransport, prefix: &str, report: &mut DoctorReport) {
    let pages = match github.get(&format!("{prefix}/actions/permissions/workflow")) {
        Ok(pages) => pages,
        Err(error) => {
            api_failure(report, "github.actions-defaults.api", error);
            return;
        }
    };
    let Some(actual) = single_object(&pages) else {
        push(
            report,
            "github.actions-defaults.api",
            false,
            "one Actions permissions object",
            "invalid or ambiguous Actions permissions response",
            "Retry the read and review repository permissions if the failure continues.",
        );
        return;
    };
    for (field, expected) in [
        ("default_workflow_permissions", json!("read")),
        ("can_approve_pull_request_reviews", json!(false)),
    ] {
        compare_field(
            report,
            &format!("github.actions-defaults.{field}"),
            &expected,
            &actual[field],
            "Restore the documented read-only Actions defaults.",
        );
    }
}

fn split_repository(repository: &str) -> Option<(&str, &str)> {
    let (owner, name) = repository.split_once('/')?;
    let valid_segment = |segment: &str| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    };
    (valid_segment(owner) && valid_segment(name) && !name.contains('/')).then_some((owner, name))
}

fn asset_json(path: &str) -> Result<Value, ()> {
    let bytes = builtin_modules()
        .iter()
        .flat_map(|module| module.assets)
        .find(|asset| asset.output_path == path)
        .ok_or(())?
        .contents;
    serde_json::from_slice(bytes).map_err(|_| ())
}

const fn single_object(pages: &[Value]) -> Option<&Value> {
    match pages {
        [Value::Object(_)] => pages.first(),
        _ => None,
    }
}

fn rule_map(value: &Value) -> BTreeMap<&str, &Value> {
    value["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|rule| rule["type"].as_str().map(|kind| (kind, rule)))
        .collect()
}

fn status_contexts(statuses: &Value) -> Vec<String> {
    let mut contexts: Vec<_> = statuses
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|status| status["context"].as_str().map(str::to_owned))
        .collect();
    contexts.sort_unstable();
    contexts
}

fn normalized_array(value: &Value) -> Value {
    if let Some(values) = value.as_array() {
        let mut values = values.clone();
        values.sort_by_key(Value::to_string);
        return Value::Array(values);
    }
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    let mut normalized = object.clone();
    for key in ["include", "exclude", "allowed_merge_methods"] {
        if let Some(values) = normalized.get_mut(key).and_then(Value::as_array_mut) {
            values.sort_by_key(Value::to_string);
        }
    }
    Value::Object(normalized)
}

fn semantic_equal(expected: &Value, actual: &Value) -> bool {
    if let (Some(expected), Some(actual)) = (expected.as_str(), actual.as_str()) {
        return expected.eq_ignore_ascii_case(actual);
    }
    expected == actual
}

fn compare_field(
    report: &mut DoctorReport,
    id: &str,
    expected: &Value,
    observed: &Value,
    repair: &str,
) {
    let passed = semantic_equal(expected, observed);
    push(
        report,
        id,
        passed,
        json_description(expected),
        json_description(observed),
        if passed { "No repair needed." } else { repair },
    );
}

fn compare_exact_field(
    report: &mut DoctorReport,
    id: &str,
    expected: &Value,
    observed: &Value,
    repair: &str,
) {
    let passed = expected == observed;
    push(
        report,
        id,
        passed,
        json_description(expected),
        json_description(observed),
        if passed { "No repair needed." } else { repair },
    );
}

fn json_description(value: &Value) -> String {
    value.to_string()
}

fn push(
    report: &mut DoctorReport,
    id: &str,
    passed: bool,
    expected: impl Into<String>,
    observed: impl Into<String>,
    repair: &str,
) {
    report.checks.push(Check {
        id: id.to_owned(),
        passed,
        expected: expected.into(),
        observed: observed.into(),
        repair: repair.to_owned(),
    });
}

fn api_failure(report: &mut DoctorReport, id: &str, error: GitHubError) {
    push(
        report,
        id,
        false,
        "successful read-only GitHub API response",
        error.description(),
        match error {
            GitHubError::AuthenticationRequired => {
                "Authenticate gh with access to the configured repository."
            }
            GitHubError::PermissionDenied => {
                "Ask a repository administrator to grant read access to this setting."
            }
            GitHubError::ApiFailure => "Retry the read and review GitHub API availability.",
        },
    );
}

fn stable_path(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn read_text(path: &Path) -> Result<String, ()> {
    let bytes = crate::render::read_regular(path)
        .map_err(|_| ())?
        .ok_or(())?;
    String::from_utf8(bytes).map_err(|_| ())
}
