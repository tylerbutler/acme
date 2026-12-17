use super::{CiStep, PlannedOutput, TemplateInputs, final_byte_plan};
use crate::FactoryConfig;
use crate::config::{
    BypassActorConfig, BypassActorType, BypassMode, CiImplementation, CiProjectCheck,
    CiReusableWorkflowCall, GleamCiConfig, RequiredStatusCheckConfig, RulesetTargetRef,
};
use crate::presets::{LibraryInputs, Preset};
use std::fmt::{self, Write as _};
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub struct RenderError(String);

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

/// Render M2-only CLI configurations; library presets, enabled agents, and enabled release-intent need root-aware APIs.
pub fn render_to_directory(config: &FactoryConfig, destination: &Path) -> Result<(), RenderError> {
    if let Ok(preset @ (Preset::RustLibrary | Preset::GleamLibrary | Preset::Mixed)) =
        crate::presets::select(config)
    {
        let name = match preset {
            Preset::RustLibrary => "Rust",
            Preset::GleamLibrary => "Gleam",
            Preset::Mixed => "Mixed-language",
            Preset::RustCli => unreachable!(),
        };
        return Err(RenderError(format!(
            "{name} library rendering requires an explicit repository root; use render_to_directory_with_compiled_inputs"
        )));
    }
    if config
        .modules
        .release_intent
        .as_ref()
        .is_some_and(|module| module.enabled)
    {
        return Err(RenderError(
            "enabled release_intent rendering requires an explicit repository root; use render_to_directory_with_compiled_inputs"
                .to_owned(),
        ));
    }
    render_to_directory_with_compiled_inputs(config, Path::new("."), destination, None)
}

/// Render the full inventory from captured, validated review bytes. Never compile.
///
/// `repository` supplies authored prerequisites. Paths resolve against the process
/// working directory. Enabled agents require `compiled_inputs`; supplied inputs
/// are always validated before creating the destination.
pub fn render_to_directory_with_compiled_inputs(
    config: &FactoryConfig,
    repository: &Path,
    destination: &Path,
    compiled_inputs: Option<&Path>,
) -> Result<(), RenderError> {
    let plan = final_byte_plan(config, repository, compiled_inputs)
        .map_err(|error| RenderError(error.to_string()))?;
    let destination =
        std::path::absolute(destination).map_err(|error| io_error(destination, &error))?;
    if destination
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(RenderError(
            "render destination must not contain parent (..) components".to_owned(),
        ));
    }
    let destination = super::resolve_os_root_alias(&destination);
    check_ancestors(&destination)?;
    match fs::read_dir(&destination) {
        Ok(mut entries) => {
            if let Some(entry) = entries.next() {
                entry.map_err(|error| io_error(&destination, &error))?;
                return Err(RenderError(format!(
                    "refusing nonempty render destination {}; use sync to update a project",
                    destination.display()
                )));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error(&destination, &error)),
    }

    create_directories(&destination)?;
    for output in plan.outputs {
        let path = destination.join(output.path);
        create_directories(path.parent().expect("planned output has a parent"))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| io_error(&path, &error))?;
        file.write_all(&output.contents)
            .map_err(|error| io_error(&path, &error))?;
    }
    Ok(())
}

pub(super) fn render_output(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<u8>, RenderError> {
    if let TemplateInputs::Release { repository, label } = &output.inputs {
        return render_release(output.template, repository, label.as_str());
    }
    if let TemplateInputs::ReleaseDist { binary, include } = &output.inputs {
        return render_release_dist(output.template, binary.as_str(), include);
    }
    if let TemplateInputs::Ci {
        required_check,
        steps,
        implementation,
        msrv,
        gleam,
        project_checks,
        workflows,
    } = &output.inputs
    {
        if *implementation != CiImplementation::Rust
            || msrv.is_some()
            || !project_checks.is_empty()
            || !workflows.is_empty()
        {
            return render_ci_workflow(
                required_check,
                steps,
                *implementation,
                msrv.as_deref(),
                gleam.as_ref(),
                project_checks,
                workflows,
                preset,
                library_inputs,
            );
        }
    }
    let substitutions = output_substitutions(output, preset, library_inputs)?;
    let pin_substitutions = crate::action_pins::substitutions().map_err(RenderError)?;
    let template_bytes = match (&output.inputs, output.path) {
        (
            TemplateInputs::ReleaseIntent {
                config:
                    crate::config::ReleaseIntentModuleConfig {
                        implementation: crate::config::ReleaseIntentImplementation::Trellis,
                        ..
                    },
            },
            ".github/workflows/changelog-check.yml",
        ) => {
            &include_bytes!("../../modules/release-intent/assets/changelog-check-trellis.yml.tmpl")
                [..]
        }
        (
            TemplateInputs::ReleaseIntent {
                config:
                    crate::config::ReleaseIntentModuleConfig {
                        implementation: crate::config::ReleaseIntentImplementation::Trellis,
                        ..
                    },
            },
            ".github/workflows/release-intent.yml",
        ) => {
            &include_bytes!("../../modules/release-intent/assets/release-intent-trellis.yml.tmpl")[..]
        }
        _ => output.template,
    };
    let template = std::str::from_utf8(template_bytes)
        .map_err(|error| RenderError(format!("invalid template for {}: {error}", output.path)))?;
    let template = template.replace("\r\n", "\n").replace('\r', "\n");
    let mut remaining = template.as_str();
    let mut rendered = String::new();
    while let Some((before, after)) = remaining.split_once("@@ACME_") {
        rendered.push_str(before);
        let (key, rest) = after.split_once("@@").ok_or_else(|| {
            RenderError(format!(
                "unclosed placeholder in template for {}",
                output.path
            ))
        })?;
        let value = substitutions
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
            .or_else(|| {
                pin_substitutions
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.as_str())
            })
            .ok_or_else(|| RenderError(format!("unknown placeholder {key} in {}", output.path)))?;
        rendered.push_str(value);
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn render_release(template: &[u8], repository: &str, label: &str) -> Result<Vec<u8>, RenderError> {
    let template = std::str::from_utf8(template)
        .map_err(|error| RenderError(format!("invalid release template: {error}")))?;
    // Use one pass to prevent the renderer from treating inserted data as a token.
    let mut rendered = String::new();
    let mut remaining = template;
    while let Some((before, after)) = remaining.split_once("__ACME_") {
        rendered.push_str(before);
        let (key, rest) = after
            .split_once("__")
            .ok_or_else(|| RenderError("unclosed release placeholder".to_owned()))?;
        rendered.push_str(&match key {
            "REPOSITORY" => json_string(repository),
            "RELEASE_LABEL" => json_string(label),
            _ => return Err(RenderError(format!("unknown release placeholder {key}"))),
        });
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn render_release_dist(
    template: &[u8],
    binary: &str,
    include: &[crate::config::ReleaseIncludePath],
) -> Result<Vec<u8>, RenderError> {
    let template = std::str::from_utf8(template)
        .map_err(|error| RenderError(format!("invalid release dist template: {error}")))?;
    let rendered_include = format!(
        "[{}]",
        include
            .iter()
            .map(|entry| json_string(entry.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let rendered_binary = json_string(binary);
    // Use one pass so inserted values cannot expand into additional placeholders.
    let mut rendered = String::new();
    let mut remaining = template;
    while let Some((before, after)) = remaining.split_once("__ACME_") {
        rendered.push_str(before);
        let (key, rest) = after
            .split_once("__")
            .ok_or_else(|| RenderError("unclosed release dist placeholder".to_owned()))?;
        rendered.push_str(match key {
            "DIST_INCLUDE" => &rendered_include,
            "DIST_BINARY" => &rendered_binary,
            _ => {
                return Err(RenderError(format!(
                    "unknown release dist placeholder {key}"
                )));
            }
        });
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn output_substitutions(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    match &output.inputs {
        TemplateInputs::Static
        | TemplateInputs::Release { .. }
        | TemplateInputs::ReleaseDist { .. } => Ok(Vec::new()),
        TemplateInputs::Ci {
            required_check,
            steps,
            ..
        } => ci_substitutions(required_check, steps, preset, library_inputs),
        TemplateInputs::Ruleset {
            name,
            target_ref,
            required_checks,
            bypass_actors,
            required_linear_history,
            dismiss_stale_reviews_on_push,
            required_review_thread_resolution,
            required_approvals,
            require_extra_approval_for_unattributed_changes,
        } => Ok(ruleset_substitutions(
            name,
            *target_ref,
            required_checks,
            bypass_actors,
            *required_linear_history,
            *dismiss_stale_reviews_on_push,
            *required_review_thread_resolution,
            *required_approvals,
            *require_extra_approval_for_unattributed_changes,
        )),
        TemplateInputs::ReleaseIntent { config } => release_intent_substitutions(config),
    }
}

fn ci_substitutions(
    required_check: &str,
    steps: &[CiStep],
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    let (toolchain, components) = match preset {
        Preset::RustCli => ("1.85".to_owned(), "rustfmt,clippy".to_owned()),
        Preset::RustLibrary => {
            let inputs = library_inputs.ok_or_else(|| {
                RenderError(
                    "Rust library generated CI requires captured project toolchain inputs"
                        .to_owned(),
                )
            })?;
            (inputs.channel.clone(), inputs.components.join(","))
        }
        Preset::GleamLibrary | Preset::Mixed => {
            return Err(RenderError("Gleam generated CI is unsupported".to_owned()));
        }
    };
    let rendered_steps = steps
        .iter()
        .map(|step| {
            format!(
                "      - name: {}\n        run: {}",
                yaml_scalar(&step.name),
                yaml_scalar(&step.command)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(vec![
        ("CI_CHECK", yaml_scalar(required_check)),
        ("RUST_TOOLCHAIN", yaml_scalar(&toolchain)),
        ("RUST_COMPONENTS", yaml_scalar(&components)),
        ("CI_STEPS", rendered_steps),
    ])
}

fn action_pin<'a>(pins: &'a [(String, String)], key: &str) -> Result<&'a str, RenderError> {
    pins.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
        .ok_or_else(|| RenderError(format!("missing action pin {key}")))
}

fn ci_job_id(prefix: &str, name: &str, index: usize) -> String {
    let slug: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("{prefix}-{index}")
    } else {
        format!("{prefix}-{index}-{trimmed}")
    }
}

#[allow(clippy::too_many_arguments)]
fn render_ci_workflow(
    required_check: &str,
    steps: &[CiStep],
    implementation: CiImplementation,
    msrv: Option<&str>,
    gleam: Option<&GleamCiConfig>,
    project_checks: &[CiProjectCheck],
    workflows: &[CiReusableWorkflowCall],
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<u8>, RenderError> {
    let pins = crate::action_pins::substitutions().map_err(RenderError)?;
    let checkout = action_pin(pins, "PIN_ACTIONS_CHECKOUT")?;
    let mise = action_pin(pins, "PIN_JDX_MISE_ACTION")?;
    let rust_toolchain = action_pin(pins, "PIN_DTOLNAY_RUST_TOOLCHAIN")?;
    let rust_cache = action_pin(pins, "PIN_SWATINEM_RUST_CACHE")?;

    let mut yaml = String::from(
        "name: CI\n\non:\n  pull_request:\n  push:\n    branches:\n      - main\n\npermissions:\n  contents: read\n\njobs:\n",
    );
    let mut gate_needs: Vec<String> = Vec::new();

    match implementation {
        CiImplementation::Rust => {
            let (toolchain, components) = match preset {
                Preset::RustCli => ("1.85".to_owned(), "rustfmt,clippy".to_owned()),
                Preset::RustLibrary => {
                    let inputs = library_inputs.ok_or_else(|| {
                        RenderError(
                            "Rust library generated CI requires captured project toolchain inputs"
                                .to_owned(),
                        )
                    })?;
                    (inputs.channel.clone(), inputs.components.join(","))
                }
                Preset::GleamLibrary | Preset::Mixed => {
                    return Err(RenderError("Rust CI requires a Rust preset".to_owned()));
                }
            };
            let multi_job = msrv.is_some() || !workflows.is_empty();
            let primary_id = if multi_job { "rust" } else { "ci" };
            let primary_name = if multi_job { "Rust" } else { required_check };
            let _ = writeln!(yaml, "  {primary_id}:");
            let _ = writeln!(yaml, "    name: {}", yaml_scalar(primary_name));
            let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
            let _ = writeln!(yaml, "    steps:");
            let _ = writeln!(yaml, "      - uses: {checkout}");
            let _ = writeln!(yaml, "      - uses: ./.github/actions/setup-rust");
            let _ = writeln!(yaml, "        with:");
            let _ = writeln!(yaml, "          toolchain: {}", yaml_scalar(&toolchain));
            let _ = writeln!(yaml, "          components: {}", yaml_scalar(&components));
            for step in steps {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&step.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&step.command));
            }
            for check in project_checks {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&check.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&check.command));
            }
            if multi_job {
                gate_needs.push(primary_id.to_owned());
            }
            if let Some(msrv_version) = msrv {
                let _ = writeln!(yaml, "\n  msrv:");
                let _ = writeln!(yaml, "    name: {}", yaml_scalar(&format!("MSRV ({msrv_version})")));
                let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
                let _ = writeln!(yaml, "    steps:");
                let _ = writeln!(yaml, "      - uses: {checkout}");
                let _ = writeln!(yaml, "      - uses: {rust_toolchain}");
                let _ = writeln!(yaml, "        with:");
                let _ = writeln!(yaml, "          toolchain: {}", yaml_scalar(msrv_version));
                let _ = writeln!(yaml, "      - uses: {rust_cache}");
                let _ = writeln!(yaml, "      - name: Check MSRV");
                let _ = writeln!(yaml, "        run: cargo check --locked --all-targets");
                gate_needs.push("msrv".to_owned());
            }
        }
        CiImplementation::Gleam => {
            let _ = writeln!(yaml, "  checks:");
            let _ = writeln!(yaml, "    name: Checks");
            let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
            let _ = writeln!(yaml, "    steps:");
            let _ = writeln!(yaml, "      - uses: {checkout}");
            let _ = writeln!(yaml, "      - uses: {mise}");
            for step in steps {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&step.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&step.command));
            }
            for check in project_checks {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&check.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&check.command));
            }
            gate_needs.push("checks".to_owned());

            let erlang_versions: Vec<String> = gleam
                .filter(|cfg| !cfg.erlang_versions.is_empty())
                .map_or_else(|| vec!["27".to_owned()], |cfg| cfg.erlang_versions.clone());
            let otp_list = erlang_versions
                .iter()
                .map(|v| json_string(v))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(yaml, "\n  erlang:");
            let _ = writeln!(yaml, "    name: Test Erlang (OTP ${{{{ matrix.otp }}}})");
            let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
            let _ = writeln!(yaml, "    strategy:");
            let _ = writeln!(yaml, "      fail-fast: false");
            let _ = writeln!(yaml, "      matrix:");
            let _ = writeln!(yaml, "        otp: [{otp_list}]");
            let _ = writeln!(yaml, "    steps:");
            let _ = writeln!(yaml, "      - uses: {checkout}");
            let _ = writeln!(yaml, "      - uses: {mise}");
            let _ = writeln!(yaml, "        env:");
            let _ = writeln!(yaml, "          MISE_ERLANG_VERSION: ${{{{ matrix.otp }}}}");
            let _ = writeln!(yaml, "      - name: Test Erlang");
            let _ = writeln!(yaml, "        run: gleam test --target erlang");
            gate_needs.push("erlang".to_owned());

            if let Some(node_versions) = gleam
                .map(|cfg| &cfg.node_versions)
                .filter(|versions| !versions.is_empty())
            {
                let node_list = node_versions
                    .iter()
                    .map(|v| json_string(v))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(yaml, "\n  javascript:");
                let _ = writeln!(yaml, "    name: Test JavaScript (Node ${{{{ matrix.node }}}})");
                let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
                let _ = writeln!(yaml, "    strategy:");
                let _ = writeln!(yaml, "      fail-fast: false");
                let _ = writeln!(yaml, "      matrix:");
                let _ = writeln!(yaml, "        node: [{node_list}]");
                let _ = writeln!(yaml, "    steps:");
                let _ = writeln!(yaml, "      - uses: {checkout}");
                let _ = writeln!(yaml, "      - uses: {mise}");
                let _ = writeln!(yaml, "        env:");
                let _ = writeln!(yaml, "          MISE_NODE_VERSION: ${{{{ matrix.node }}}}");
                let _ = writeln!(yaml, "      - name: Test JavaScript");
                let _ = writeln!(yaml, "        run: gleam test --target javascript");
                gate_needs.push("javascript".to_owned());
            }
        }
        CiImplementation::TrellisWorkspace => {
            let _ = writeln!(yaml, "  workspace:");
            let _ = writeln!(yaml, "    name: Workspace");
            let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
            let _ = writeln!(yaml, "    steps:");
            let _ = writeln!(yaml, "      - uses: {checkout}");
            let _ = writeln!(yaml, "      - uses: {mise}");
            for step in steps {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&step.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&step.command));
            }
            for check in project_checks {
                let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&check.name));
                let _ = writeln!(yaml, "        run: {}", yaml_scalar(&check.command));
            }
            gate_needs.push("workspace".to_owned());

            if let Some(erlang_versions) = gleam
                .map(|cfg| &cfg.erlang_versions)
                .filter(|versions| !versions.is_empty())
            {
                let otp_list = erlang_versions
                    .iter()
                    .map(|v| json_string(v))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(yaml, "\n  erlang:");
                let _ = writeln!(yaml, "    name: Test Erlang (OTP ${{{{ matrix.otp }}}})");
                let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
                let _ = writeln!(yaml, "    strategy:");
                let _ = writeln!(yaml, "      fail-fast: false");
                let _ = writeln!(yaml, "      matrix:");
                let _ = writeln!(yaml, "        otp: [{otp_list}]");
                let _ = writeln!(yaml, "    steps:");
                let _ = writeln!(yaml, "      - uses: {checkout}");
                let _ = writeln!(yaml, "      - uses: {mise}");
                let _ = writeln!(yaml, "        env:");
                let _ = writeln!(yaml, "          MISE_ERLANG_VERSION: ${{{{ matrix.otp }}}}");
                let _ = writeln!(yaml, "      - name: Workspace Erlang tests");
                let _ = writeln!(yaml, "        run: trellis test");
                gate_needs.push("erlang".to_owned());
            }

            if let Some(node_versions) = gleam
                .map(|cfg| &cfg.node_versions)
                .filter(|versions| !versions.is_empty())
            {
                let node_list = node_versions
                    .iter()
                    .map(|v| json_string(v))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(yaml, "\n  javascript:");
                let _ = writeln!(yaml, "    name: Test JavaScript (Node ${{{{ matrix.node }}}})");
                let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
                let _ = writeln!(yaml, "    strategy:");
                let _ = writeln!(yaml, "      fail-fast: false");
                let _ = writeln!(yaml, "      matrix:");
                let _ = writeln!(yaml, "        node: [{node_list}]");
                let _ = writeln!(yaml, "    steps:");
                let _ = writeln!(yaml, "      - uses: {checkout}");
                let _ = writeln!(yaml, "      - uses: {mise}");
                let _ = writeln!(yaml, "        env:");
                let _ = writeln!(yaml, "          MISE_NODE_VERSION: ${{{{ matrix.node }}}}");
                let _ = writeln!(yaml, "      - name: Workspace JavaScript tests");
                let _ = writeln!(yaml, "        run: trellis test --target javascript");
                gate_needs.push("javascript".to_owned());
            }
        }
    }

    for (index, workflow) in workflows.iter().enumerate() {
        let job_id = ci_job_id("workflow", &workflow.name, index);
        let _ = writeln!(yaml, "\n  {job_id}:");
        let _ = writeln!(yaml, "    name: {}", yaml_scalar(&workflow.name));
        let _ = writeln!(yaml, "    uses: {}", workflow.path);
        if let Some(ref_input) = &workflow.ref_input {
            let _ = writeln!(yaml, "    with:");
            let _ = writeln!(yaml, "      {ref_input}: ${{{{ github.sha }}}}");
        }
        gate_needs.push(job_id);
    }

    if !gate_needs.is_empty() {
        let _ = writeln!(yaml, "\n  ci:");
        let _ = writeln!(yaml, "    name: {}", yaml_scalar(required_check));
        let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
        let _ = writeln!(yaml, "    needs: [{}]", gate_needs.join(", "));
        let _ = writeln!(yaml, "    steps:");
        let _ = writeln!(yaml, "      - name: Required CI gate");
        let _ = writeln!(yaml, "        run: \"true\"");
    }

    Ok(yaml.into_bytes())
}

#[allow(clippy::fn_params_excessive_bools, clippy::too_many_arguments)]
fn ruleset_substitutions(
    name: &str,
    target_ref: RulesetTargetRef,
    required_checks: &[RequiredStatusCheckConfig],
    bypass_actors: &[BypassActorConfig],
    required_linear_history: bool,
    dismiss_stale_reviews_on_push: bool,
    required_review_thread_resolution: bool,
    required_approvals: u32,
    require_extra_approval_for_unattributed_changes: bool,
) -> Vec<(&'static str, String)> {
    let checks = required_checks
        .iter()
        .map(|check| {
            check.integration_id.map_or_else(
                || format!("          {{\"context\": {}}}", json_string(&check.context)),
                |integration_id| {
                    format!(
                        "          {{\"context\": {}, \"integration_id\": {integration_id}}}",
                        json_string(&check.context)
                    )
                },
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    let bypass_actors = if bypass_actors.is_empty() {
        "[]".to_owned()
    } else {
        format!(
            "[\n{}\n  ]",
            bypass_actors
                .iter()
                .map(render_bypass_actor)
                .collect::<Vec<_>>()
                .join(",\n")
        )
    };
    vec![
        ("RULESET_NAME", json_string(name)),
        ("TARGET_REF", json_string(target_ref.as_str())),
        ("BYPASS_ACTORS", bypass_actors),
        (
            "LINEAR_HISTORY",
            if required_linear_history {
                ",\n    {\"type\": \"required_linear_history\"}".to_owned()
            } else {
                String::new()
            },
        ),
        ("REQUIRED_CHECKS", checks),
        (
            "DISMISS_STALE_REVIEWS_ON_PUSH",
            dismiss_stale_reviews_on_push.to_string(),
        ),
        (
            "REQUIRED_REVIEW_THREAD_RESOLUTION",
            required_review_thread_resolution.to_string(),
        ),
        ("REQUIRED_APPROVALS", required_approvals.to_string()),
        (
            "EXTRA_APPROVAL",
            require_extra_approval_for_unattributed_changes.to_string(),
        ),
    ]
}

fn release_intent_substitutions(
    config: &crate::config::ReleaseIntentModuleConfig,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    let runs_on = match config.runs_on {
        crate::config::ReleaseRunner::Ubuntu2604 => "ubuntu-26.04",
        crate::config::ReleaseRunner::Ubuntu2404 => "ubuntu-24.04",
        crate::config::ReleaseRunner::Ubuntu2204 => "ubuntu-22.04",
    };
    let mut values = vec![
        ("RUNS_ON", yaml_scalar(runs_on)),
        ("APP_ID_SECRET", config.app_id_secret.clone()),
        (
            "APP_PRIVATE_KEY_SECRET",
            config.app_private_key_secret.clone(),
        ),
    ];
    match config.implementation {
        crate::config::ReleaseIntentImplementation::Changie => {
            let changie = config.changie.as_ref().ok_or_else(|| {
                RenderError("Changie release intent requires a changie table".to_owned())
            })?;
            values.extend([
                ("BASE_BRANCH", yaml_scalar("main")),
                (
                    "MISSING_HINT",
                    yaml_scalar(changie.missing_entry_hint.as_deref().unwrap_or("")),
                ),
                ("PR_TITLE_TEMPLATE", yaml_scalar(&changie.pr_title_template)),
                (
                    "VERSION_FILES",
                    changie
                        .version_files
                        .iter()
                        .map(|path| format!("            {path}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                (
                    "LOCK_REFRESH",
                    match (changie.update_cargo_lock, changie.prepare_command.as_deref()) {
                        (true, None) => {
                            "\n          post-batch-command: cargo update --workspace".to_owned()
                        }
                        (false, None) => String::new(),
                        (true, Some(command)) => format!(
                            "\n          post-batch-command: {}",
                            yaml_scalar(&format!("cargo update --workspace && {command}"))
                        ),
                        (false, Some(command)) => {
                            format!("\n          post-batch-command: {}", yaml_scalar(command))
                        }
                    },
                ),
            ]);
        }
        crate::config::ReleaseIntentImplementation::Trellis => {
            let trellis = config.trellis.as_ref().ok_or_else(|| {
                RenderError("Trellis release intent requires a trellis table".to_owned())
            })?;
            values.extend([
                ("BASE_BRANCH", yaml_scalar(&trellis.base_branch)),
                ("RELEASE_BRANCH", yaml_scalar(&trellis.release_branch)),
                (
                    "RELEASE_MODE",
                    yaml_scalar(match trellis.release_mode {
                        crate::config::TrellisReleaseMode::Hex => "hex",
                        crate::config::TrellisReleaseMode::GitOnly => "git_only",
                        crate::config::TrellisReleaseMode::Mixed => "mixed",
                    }),
                ),
            ]);
        }
    }
    Ok(values)
}

fn render_bypass_actor(actor: &BypassActorConfig) -> String {
    let actor_type = match actor.actor_type {
        BypassActorType::Integration => "Integration",
        BypassActorType::RepositoryRole => "RepositoryRole",
        BypassActorType::Team => "Team",
    };
    let bypass_mode = match actor.bypass_mode {
        BypassMode::Always => "always",
        BypassMode::PullRequest => "pull_request",
    };
    format!(
        "    {{\"actor_type\": {}, \"actor_id\": {}, \"bypass_mode\": {}}}",
        json_string(actor_type),
        actor.actor_id,
        json_string(bypass_mode)
    )
}

fn yaml_scalar(value: &str) -> String {
    let reserved = ["true", "false", "null", "yes", "no", "on", "off", "y", "n"];
    if value.starts_with(|character: char| character.is_ascii_alphabetic())
        && value.trim() == value
        && !reserved.contains(&value.to_ascii_lowercase().as_str())
        && !value.contains([':', '#', '\\', '@', '`', '{', '}', '[', ']'])
        && !value.chars().any(needs_unicode_escape)
    {
        value.to_owned()
    } else {
        json_string(value)
    }
}

fn json_string(value: &str) -> String {
    let mut escaped = String::new();
    for character in serde_json::to_string(value)
        .expect("serialize string")
        .chars()
    {
        if needs_unicode_escape(character) {
            write!(escaped, "\\u{:04x}", u32::from(character)).expect("write to string");
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn needs_unicode_escape(character: char) -> bool {
    character.is_control() || matches!(character, '\u{2028}' | '\u{2029}' | '\u{fffe}' | '\u{ffff}')
}

fn check_ancestors(path: &Path) -> Result<(), RenderError> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => {}
            Ok(_) => {
                return Err(RenderError(format!(
                    "render destination component is not a real directory: {}",
                    ancestor.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(ancestor, &error)),
        }
    }
    Ok(())
}

fn create_directories(path: &Path) -> Result<(), RenderError> {
    let mut directory = PathBuf::new();
    for component in path.components() {
        directory.push(component);
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&directory)
                    .map_err(|error| io_error(&directory, &error))?;
                if !metadata.is_dir() || metadata.is_symlink() {
                    return Err(RenderError(format!(
                        "render destination component is not a real directory: {}",
                        directory.display()
                    )));
                }
            }
            Err(error) => return Err(io_error(&directory, &error)),
        }
    }
    Ok(())
}

fn io_error(path: &Path, error: &io::Error) -> RenderError {
    RenderError(format!(
        "render I/O failure at {}: {error}; output may be incomplete",
        path.display()
    ))
}
