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
    GleamLibrary,
    Mixed,
}

pub fn select(config: &FactoryConfig) -> Result<Preset, RenderPlanError> {
    let preset = select_combination(config)?;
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
        .validate(
            &config.profile,
            &config.languages,
            &config.effective_ruleset_settings().bypass_actors,
        )
        .map_err(|message| RenderPlanError(message.to_owned()))?;
    let ci = &config.modules.ci;
    match ci.management {
        CiManagement::Generated => {
            if preset == Preset::GleamLibrary {
                return Err(RenderPlanError(
                    "Gleam generated CI is unsupported; configure existing CI".into(),
                ));
            }
            if preset != Preset::RustCli && (!ci.enabled || !has_strict_guardrails(config)) {
                return Err(RenderPlanError(
                    "library requires L3, disabled automatic dispatch and review, enabled CI and human merge".into(),
                ));
            }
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
        CiManagement::Existing => validate_existing_ci(config)?,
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

fn select_combination(config: &FactoryConfig) -> Result<Preset, RenderPlanError> {
    Ok(
        match (config.profile.as_str(), config.languages.as_slice()) {
            ("cli", [language]) if language == "rust" => Preset::RustCli,
            ("library", [language]) if language == "rust" => Preset::RustLibrary,
            ("library", [language]) if language == "gleam" => Preset::GleamLibrary,
            ("cli", [language]) if language == "gleam" => {
                return Err(RenderPlanError(
                    "Gleam CLI is unsupported; use the Gleam library preset with existing CI"
                        .into(),
                ));
            }
            ("cli" | "library", [first, second])
                if (first == "gleam" && second == "rust")
                    || (first == "rust" && second == "gleam") =>
            {
                Preset::Mixed
            }
            _ => {
                return Err(RenderPlanError(
                "unsupported render preset: use Rust CLI, Rust library, Gleam library, or mixed Gleam/Rust".into(),
            ));
            }
        },
    )
}

#[allow(
    clippy::redundant_pub_crate,
    reason = "preflight is an internal contract"
)]
pub(crate) fn preflight_mixed(
    root: &std::path::Path,
    languages: &[String],
) -> Result<(), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "mixed")?;
    crate::render::read_regular(&root.join(".github/workflows/ci.yml"))?.ok_or_else(|| {
        crate::render::SyncError(
            "missing .github/workflows/ci.yml; prepare the authored file".into(),
        )
    })?;
    if languages.iter().any(|language| language == "gleam") {
        crate::render::read_regular(&root.join("gleam.toml"))?.ok_or_else(|| {
            crate::render::SyncError("missing gleam.toml; prepare the authored file".into())
        })?;
    }
    if languages.iter().any(|language| language == "rust") {
        crate::render::read_regular(&root.join("Cargo.toml"))?.ok_or_else(|| {
            crate::render::SyncError("missing Cargo.toml; prepare the authored file".into())
        })?;
    }
    Ok(())
}

#[allow(
    clippy::redundant_pub_crate,
    reason = "preflight is an internal contract"
)]
pub(crate) fn preflight_gleam(root: &std::path::Path) -> Result<(), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "library")?;
    for path in ["gleam.toml", ".github/workflows/ci.yml"] {
        crate::render::read_regular(&root.join(path))?.ok_or_else(|| {
            crate::render::SyncError(format!("missing {path}; prepare the authored file"))
        })?;
    }
    Ok(())
}

fn has_strict_guardrails(config: &FactoryConfig) -> bool {
    config.autonomy == "L3"
        && !config.coordinator.automatic_dispatch
        && config.modules.merge.enabled
        && !config.engines.review.enabled
}

fn validate_existing_ci(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    let ci = &config.modules.ci;
    if !ci.enabled {
        if config.modules.merge.enabled {
            return Err(RenderPlanError("existing CI requires enabled CI".into()));
        }
        return Ok(());
    }
    if !has_strict_guardrails(config) {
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
