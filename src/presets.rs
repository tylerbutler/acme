use crate::FactoryConfig;
use crate::config::{CiImplementation, CiManagement};
use crate::render::RenderPlanError;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

mod existing_cli;
mod library;
pub use existing_cli::{preflight_existing_cli, preflight_existing_cli_with_settings};
pub use library::{
    LibraryInputs, preflight_library, preflight_library_with_settings,
    validate_cargo_config_with_settings,
};

// The settings planner has already checked the target paths. Other prerequisites
// (including lockfiles and workflows) must still come from the checkout.
pub fn read_with_settings<'a>(
    root: &Path,
    path: &str,
    settings: &'a BTreeMap<String, Vec<u8>>,
) -> Result<Option<Cow<'a, [u8]>>, crate::render::SyncError> {
    if Path::new(path).extension().is_some_and(|ext| ext == "toml")
        && let Some(bytes) = settings.get(path)
    {
        return Ok(Some(Cow::Borrowed(bytes)));
    }
    Ok(crate::render::read_regular(&root.join(path))?.map(Cow::Owned))
}

pub fn preflight_native_rust_with_settings(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(bool, Vec<std::path::PathBuf>, LibraryInputs), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "Rust project")?;
    let manifest = library::read_toml(&root, "Cargo.toml", settings)?;
    let package = manifest
        .get("package")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| library::error("Cargo.toml requires a root package"))?;
    library::literal(package, "name")?;
    let binaries = existing_cli::binary_target_paths(&root, &manifest, package)?;
    let has_library = manifest.get("lib").is_some()
        || package.get("autolib").and_then(toml::Value::as_bool) != Some(false)
            && crate::render::read_regular(&root.join("src/lib.rs"))?.is_some();
    let inputs = if binaries.is_empty() {
        preflight_library_with_settings(&root, settings)?
    } else {
        preflight_existing_cli_with_settings(&root, settings)?;
        let msrv = library::version(library::literal(package, "rust-version")?)?;
        library::validate_toolchain(&root, msrv, settings)?
    };
    Ok((has_library, binaries, inputs))
}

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
        ("review", config.modules.review.enabled()),
        ("holdout", config.modules.holdout.enabled()),
        ("build_local", config.modules.build_local.enabled()),
        ("ops", config.modules.ops.enabled()),
    ] {
        if enabled {
            return Err(RenderPlanError(format!(
                "unsupported enabled module {name}"
            )));
        }
    }
    if let Some(release) = config.modules.release.as_ref() {
        release
            .validate(
                &config.profile,
                &config.languages,
                &config.effective_ruleset_settings().bypass_actors,
            )
            .map_err(|message| RenderPlanError(message.to_owned()))?;
    }
    let ci = &config.modules.ci;
    if ci.enabled() {
        match ci.management() {
            CiManagement::Generated => validate_generated_ci(config, preset)?,
            CiManagement::Existing => validate_existing_ci(config)?,
        }
    } else if ci.management() == CiManagement::Existing && config.modules.merge.enabled() {
        return Err(RenderPlanError(
            "existing CI with required-CI merge gate requires enabled CI".into(),
        ));
    } else if preset != Preset::RustCli
        && (config.modules.merge.enabled()
            || config.autonomy != "L3"
            || config.coordinator.automatic_dispatch
            || config.modules.review.enabled()
            || config
                .modules
                .merge
                .as_ref()
                .is_some_and(|merge| merge.auto_merge))
    {
        return Err(RenderPlanError(
            "library requires L3, disabled automatic dispatch and review, and human merge".into(),
        ));
    }
    let merge = &config.modules.merge;
    if merge.enabled()
        && ci.as_ref().is_none_or(|ci| {
            ci.required_checks().is_empty()
                || ci
                    .required_checks()
                    .iter()
                    .any(|check| check.trim().is_empty())
        })
    {
        return Err(RenderPlanError(
            "required-CI merge gate needs nonempty required check names".into(),
        ));
    }
    if merge.enabled() && merge.as_ref().is_some_and(|merge| merge.auto_merge) {
        return Err(RenderPlanError(
            "unsupported merge gate: require human merge, required CI and resolved threads; auto_merge must be false".into()
        ));
    }
    Ok(preset)
}

fn validate_generated_ci(config: &FactoryConfig, preset: Preset) -> Result<(), RenderPlanError> {
    let ci = config
        .modules
        .ci
        .active()
        .ok_or_else(|| RenderPlanError("enabled generated CI is required".into()))?;
    if ci.enabled() && preset == Preset::GleamLibrary && ci.implementation().is_none() {
        return Err(RenderPlanError(
            "Gleam generated CI is unsupported; configure existing CI".into(),
        ));
    }
    if ci.enabled() && preset == Preset::Mixed && ci.implementation().is_none() {
        return Err(RenderPlanError(
            "mixed-language generated CI requires an explicit modules.ci.implementation".into(),
        ));
    }
    if let Some(implementation) = ci.implementation() {
        match implementation {
            CiImplementation::Rust if !matches!(preset, Preset::RustCli | Preset::RustLibrary) => {
                return Err(RenderPlanError(
                    "Rust CI implementation requires a Rust preset".into(),
                ));
            }
            CiImplementation::Gleam | CiImplementation::TrellisWorkspace
                if !matches!(preset, Preset::GleamLibrary | Preset::Mixed) =>
            {
                return Err(RenderPlanError(
                    "Gleam CI implementation requires a Gleam or mixed Gleam/Rust preset".into(),
                ));
            }
            _ => {}
        }
    }
    if preset != Preset::RustCli && (!ci.enabled() || !has_strict_guardrails(config)) {
        return Err(RenderPlanError(
            "library requires L3, disabled automatic dispatch and review, enabled CI and human merge".into(),
        ));
    }
    if ci.enabled()
        && (ci.required_checks().len() != 1
            || ci.required_checks()[0].trim().is_empty()
            || ci.commands().is_empty()
            || ci.commands().len() != ci.step_names().len()
            || ci
                .commands()
                .iter()
                .chain(ci.step_names())
                .any(|value| value.trim().is_empty()))
    {
        return Err(RenderPlanError(
            "unsupported CI gate or inputs: use required-status-check, one required check, and one nonempty step name per command".into(),
        ));
    }
    if preset == Preset::RustLibrary
        && ci.effective_implementation() == CiImplementation::Rust
        && ci.commands().as_slice() != LIBRARY_COMMANDS
    {
        return Err(RenderPlanError(
            "generated library CI requires the four fixed library commands in order".into(),
        ));
    }
    Ok(())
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
    ci_management: CiManagement,
) -> Result<(), crate::render::SyncError> {
    preflight_mixed_with_settings(root, languages, ci_management, &BTreeMap::new())
}

pub fn preflight_mixed_with_settings(
    root: &Path,
    languages: &[String],
    ci_management: CiManagement,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "mixed")?;
    if ci_management == CiManagement::Existing {
        crate::render::read_regular(&root.join(".github/workflows/ci.yml"))?.ok_or_else(|| {
            crate::render::SyncError(
                "missing .github/workflows/ci.yml; prepare the authored file".into(),
            )
        })?;
    }
    let has_gleam = languages.iter().any(|language| language == "gleam");
    let has_rust = languages.iter().any(|language| language == "rust");
    if has_gleam {
        read_with_settings(&root, "gleam.toml", settings)?.ok_or_else(|| {
            crate::render::SyncError("missing gleam.toml; prepare the authored file".into())
        })?;
    } else if has_rust {
        read_with_settings(&root, "Cargo.toml", settings)?.ok_or_else(|| {
            crate::render::SyncError("missing Cargo.toml; prepare the authored file".into())
        })?;
    }
    Ok(())
}

#[allow(
    clippy::redundant_pub_crate,
    reason = "preflight is an internal contract"
)]
pub(crate) fn preflight_gleam_generated(
    root: &std::path::Path,
    implementation: CiImplementation,
) -> Result<(), crate::render::SyncError> {
    preflight_gleam_generated_with_settings(root, implementation, &BTreeMap::new())
}

pub fn preflight_gleam_generated_with_settings(
    root: &Path,
    implementation: CiImplementation,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "gleam")?;
    let bytes = read_with_settings(&root, "gleam.toml", settings)?.ok_or_else(|| {
        crate::render::SyncError("missing gleam.toml; prepare the authored file".into())
    })?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| crate::render::SyncError("gleam.toml must be valid UTF-8".into()))?;
    let doc: toml::Value = toml::from_str(text)
        .map_err(|_| crate::render::SyncError("gleam.toml must be valid TOML".into()))?;
    match implementation {
        CiImplementation::Gleam => {
            if doc
                .get("name")
                .and_then(toml::Value::as_str)
                .is_none_or(|name| name.trim().is_empty())
            {
                return Err(crate::render::SyncError(
                    "gleam.toml must declare a nonempty package name".into(),
                ));
            }
        }
        CiImplementation::TrellisWorkspace => {
            if !doc
                .get("tools")
                .and_then(toml::Value::as_table)
                .and_then(|tools| tools.get("trellis"))
                .is_some_and(toml::Value::is_table)
            {
                return Err(crate::render::SyncError(
                    "gleam.toml must contain a [tools.trellis] table for trellis_workspace CI"
                        .into(),
                ));
            }
            let mut mise_count = 0usize;
            for path in [".mise.toml", "mise.toml"] {
                if let Some(mise_bytes) = read_with_settings(&root, path, settings)? {
                    let mise_text = std::str::from_utf8(&mise_bytes).map_err(|_| {
                        crate::render::SyncError(format!("{path} must be valid UTF-8"))
                    })?;
                    let mise_doc: toml::Value = toml::from_str(mise_text).map_err(|_| {
                        crate::render::SyncError(format!("{path} must be valid TOML"))
                    })?;
                    if !mise_doc.get("tools").is_some_and(toml::Value::is_table) {
                        return Err(crate::render::SyncError(format!(
                            "{path} must contain a [tools] table"
                        )));
                    }
                    mise_count += 1;
                }
            }
            if mise_count != 1 {
                return Err(crate::render::SyncError(
                    "trellis_workspace CI requires exactly one root mise.toml or .mise.toml".into(),
                ));
            }
        }
        CiImplementation::Rust => {}
    }
    Ok(())
}

#[allow(
    clippy::redundant_pub_crate,
    reason = "preflight is an internal contract"
)]
pub(crate) fn preflight_gleam(root: &std::path::Path) -> Result<(), crate::render::SyncError> {
    preflight_gleam_with_settings(root, &BTreeMap::new())
}

pub fn preflight_gleam_with_settings(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), crate::render::SyncError> {
    let root = crate::render::checked_root(root, "library")?;
    for path in ["gleam.toml", ".github/workflows/ci.yml"] {
        read_with_settings(&root, path, settings)?.ok_or_else(|| {
            crate::render::SyncError(format!("missing {path}; prepare the authored file"))
        })?;
    }
    Ok(())
}

fn has_strict_guardrails(config: &FactoryConfig) -> bool {
    config.autonomy == "L3"
        && !config.coordinator.automatic_dispatch
        && config.modules.merge.enabled()
        && !config.modules.review.enabled()
}

fn validate_existing_ci(config: &FactoryConfig) -> Result<(), RenderPlanError> {
    let Some(ci) = config.modules.ci.active() else {
        if config.modules.merge.enabled() {
            return Err(RenderPlanError("existing CI requires enabled CI".into()));
        }
        return Ok(());
    };
    if !has_strict_guardrails(config) {
        return Err(RenderPlanError(
            "existing CI requires L3, disabled automatic dispatch and review, and human merge"
                .into(),
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    if ci.required_checks().is_empty()
        || ci.required_checks().iter().any(|name| {
            name.is_empty()
                || name.trim() != name.as_str()
                || name.chars().any(char::is_control)
                || !names.insert(name.as_str())
        })
        || !ci.commands().is_empty()
        || !ci.step_names().is_empty()
    {
        return Err(RenderPlanError("existing CI requires distinct literal required-check names and empty commands and step_names".into()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/support/presets.rs"]
mod tests;

#[cfg(test)]
mod candidate_tests {
    use super::*;

    #[test]
    fn library_uses_planned_channel_without_changing_checkout_preflight() {
        let root = Path::new("tests/fixtures/rust-library");
        let settings = BTreeMap::from([(
            String::from("rust-toolchain.toml"),
            b"[toolchain]\nchannel = '1.90'\ncomponents = ['rustfmt', 'clippy']".to_vec(),
        )]);
        let planned = preflight_library_with_settings(root, &settings).unwrap();
        assert_eq!(planned.channel, "1.90");
        assert_eq!(preflight_library(root).unwrap().channel, "1.89");
    }

    #[test]
    fn rust_preflights_reject_a_planned_workspace() {
        let root = Path::new("tests/fixtures/rust-library");
        let settings = BTreeMap::from([(
            String::from("Cargo.toml"),
            b"[package]\nname = 'example'\n[workspace]".to_vec(),
        )]);
        for error in [
            preflight_library_with_settings(root, &settings).unwrap_err(),
            preflight_existing_cli_with_settings(root, &settings).unwrap_err(),
        ] {
            assert!(error.to_string().contains("workspaces"), "{error}");
        }
    }

    #[test]
    fn trellis_checks_both_planned_tables() {
        let root = Path::new("tests/fixtures/rust-library");
        let mut settings = BTreeMap::from([
            (String::from("gleam.toml"), b"[tools.trellis]".to_vec()),
            (String::from(".mise.toml"), b"[tools]".to_vec()),
        ]);
        let check = |settings: &BTreeMap<String, Vec<u8>>| {
            preflight_gleam_generated_with_settings(
                root,
                CiImplementation::TrellisWorkspace,
                settings,
            )
        };
        check(&settings).unwrap();
        settings.insert(".mise.toml".into(), b"[other]".to_vec());
        assert!(
            check(&settings)
                .unwrap_err()
                .to_string()
                .contains("[tools]")
        );
    }
}
