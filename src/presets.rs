use crate::FactoryConfig;
use crate::config::CiManagement;
use crate::render::RenderPlanError;

mod existing_cli;
mod library;
pub use existing_cli::preflight_existing_cli;
pub use library::{LibraryInputs, preflight_library};

pub const LIBRARY_COMMANDS: [&str; 4] = [
    "cargo fmt --all -- --check",
    "cargo clippy --locked --all-targets --all-features -- -D warnings",
    "cargo test --locked --all-features",
    "cargo doc --locked --no-deps --all-features",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset {
    RustCli,
    RustLibrary,
}

pub fn select(config: &FactoryConfig) -> Result<Preset, RenderPlanError> {
    let preset = match (config.profile.as_str(), config.languages.as_slice()) {
        ("cli", [language]) if language == "rust" => Preset::RustCli,
        ("library", [language]) if language == "rust" => Preset::RustLibrary,
        _ => {
            return Err(RenderPlanError(
                "unsupported render preset: require profile cli and languages [rust]".into(),
            ));
        }
    };
    for (name, enabled) in [
        ("review", config.modules.review.enabled),
        ("holdout", config.modules.holdout.enabled),
        ("build_local", config.modules.build_local.enabled),
        ("ops", config.modules.ops.enabled),
    ] {
        if enabled {
            return Err(RenderPlanError(format!(
                "unsupported enabled module {name}"
            )));
        }
    }
    config
        .modules
        .release
        .validate(&config.profile, &config.languages)
        .map_err(|message| RenderPlanError(message.to_owned()))?;
    let ci = &config.modules.ci;
    if ci.management == CiManagement::Existing {
        validate_existing_ci(config)?;
    }
    if preset == Preset::RustLibrary
        && (config.autonomy != "L3"
            || config.coordinator.automatic_dispatch
            || !ci.enabled
            || !config.modules.merge.enabled
            || config.engines.review.enabled)
    {
        return Err(RenderPlanError("Rust library requires L3, disabled automatic dispatch and review, enabled CI and human merge".into()));
    }
    match ci.management {
        CiManagement::Generated => {
            if ci.enabled
                && (ci.gate != "required-status-check"
                    || ci.required_checks.len() != 1
                    || ci.required_checks[0].trim().is_empty()
                    || ci.commands.is_empty()
                    || ci.commands.len() != ci.step_names.len()
                    || ci
                        .commands
                        .iter()
                        .chain(&ci.step_names)
                        .any(|value| value.trim().is_empty()))
            {
                return Err(RenderPlanError(
                    "unsupported CI gate or inputs: use required-status-check, one required check, and one nonempty step name per command".into()
                ));
            }
            if preset == Preset::RustLibrary && ci.commands != LIBRARY_COMMANDS {
                return Err(RenderPlanError(
                    "generated library CI requires the four fixed library commands in order".into(),
                ));
            }
        }
        CiManagement::Existing => {}
    }
    let merge = &config.modules.merge;
    if merge.enabled
        && (ci.required_checks.is_empty()
            || ci
                .required_checks
                .iter()
                .any(|check| check.trim().is_empty()))
    {
        return Err(RenderPlanError(
            "required-CI merge gate needs nonempty required check names".into(),
        ));
    }
    if merge.enabled
        && (merge.implementation != "human"
            || merge.gate != "required-ci-and-resolved-threads"
            || merge.auto_merge)
    {
        return Err(RenderPlanError(
            "unsupported merge gate: require human merge, required CI and resolved threads; auto_merge must be false".into()
        ));
    }
    Ok(preset)
}

fn validate_existing_ci(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    let ci = &config.modules.ci;
    if !ci.enabled {
        return Err(RenderPlanError("existing CI requires enabled CI".into()));
    }
    if config.autonomy != "L3"
        || config.coordinator.automatic_dispatch
        || !config.modules.merge.enabled
        || config.engines.review.enabled
    {
        return Err(RenderPlanError(
            "existing CI requires L3, disabled automatic dispatch and review, and human merge"
                .into(),
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    if ci.gate != "required-status-check"
        || ci.required_checks.is_empty()
        || ci.required_checks.iter().any(|name| {
            name.is_empty()
                || name.trim() != name
                || name.chars().any(char::is_control)
                || !names.insert(name)
        })
        || !ci.commands.is_empty()
        || !ci.step_names.is_empty()
    {
        return Err(RenderPlanError("existing CI requires distinct literal required-check names and empty commands and step_names".into()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/support/presets.rs"]
mod tests;
