use crate::FactoryConfig;
use crate::config::CiImplementation;
use crate::render::RenderPlanError;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

mod existing_cli;
mod library;
pub use existing_cli::{preflight_existing_cli, preflight_existing_cli_with_settings};
pub use library::directory_entries;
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
    let package = crate::render::validate_native_package(&manifest)?;
    // Cargo checks package compatibility. Acme checks the native primary toolchain.
    let primary = library::validate_toolchain(&root, (0, 0), settings)?;
    let has_library = manifest.get("lib").is_some()
        || package.get("autolib").and_then(toml::Value::as_bool) != Some(false)
            && crate::render::read_regular(&root.join("src/lib.rs"))?.is_some();
    if !has_library {
        crate::render::validate_native_manifest(&root, settings)?;
    }
    let binaries = existing_cli::binary_target_paths(&root, &manifest, package)?;
    let inputs = if !has_library {
        primary
    } else if has_library
        && binaries.is_empty()
        && let Ok(inputs) = preflight_library_with_settings(&root, settings)
    {
        inputs
    } else if has_library
        && !binaries.is_empty()
        && preflight_existing_cli_with_settings(&root, settings).is_ok()
    {
        primary
    } else {
        crate::render::validate_native_manifest(&root, settings)?;
        primary
    };
    validate_cargo_config_with_settings(&root, settings)?;
    Ok((has_library, binaries, inputs))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset {
    RustCli,
    RustLibrary,
    GleamLibrary,
    Mixed,
}

pub fn select(config: &FactoryConfig) -> Result<Preset, RenderPlanError> {
    config
        .validate_local()
        .map_err(|error| RenderPlanError(error.to_string()))?;
    let ci = &config.modules.ci;
    if config.modules.merge.enabled() && !ci.enabled() {
        return Err(RenderPlanError(
            "required-CI merge gate requires enabled CI with declared checks".into(),
        ));
    }
    Ok(
        match ci
            .active()
            .and_then(crate::config::CiModuleConfig::implementation)
        {
            Some(CiImplementation::Gleam) => Preset::GleamLibrary,
            Some(CiImplementation::TrellisWorkspace) => Preset::Mixed,
            Some(CiImplementation::Rust) | None => Preset::RustCli,
        },
    )
}

pub fn preflight_ci_with_settings(
    config: &FactoryConfig,
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(Preset, Option<LibraryInputs>), crate::render::SyncError> {
    let Some(ci) = config.modules.ci.active() else {
        return Ok((Preset::RustCli, None));
    };
    if let Some(implementation) = ci.implementation() {
        return match implementation {
            CiImplementation::Rust => {
                let inputs = crate::project_inputs::preflight_rust_ci(root, settings)?;
                if ci.steps().iter().any(|step| {
                    step.command
                        .split_ascii_whitespace()
                        .any(|word| word == "--locked")
                }) {
                    library::validate_lockfile(&library::read_toml(root, "Cargo.lock", settings)?)?;
                }
                let kind = if inputs.has_library && inputs.binary_targets.is_empty() {
                    Preset::RustLibrary
                } else {
                    Preset::RustCli
                };
                Ok((kind, Some(inputs.toolchain)))
            }
            CiImplementation::Gleam | CiImplementation::TrellisWorkspace => {
                crate::project_inputs::preflight_gleam_ci(root, implementation, settings)?;
                if implementation == CiImplementation::TrellisWorkspace
                    && read_with_settings(root, "Cargo.toml", settings)?.is_some()
                {
                    crate::project_inputs::read_rust_project_inputs(root, settings)?;
                }
                Ok((
                    if implementation == CiImplementation::TrellisWorkspace {
                        Preset::Mixed
                    } else {
                        Preset::GleamLibrary
                    },
                    None,
                ))
            }
        };
    }
    let root = crate::render::checked_root(root, "existing CI")?;
    let cargo = read_with_settings(&root, "Cargo.toml", settings)?;
    let gleam = read_with_settings(&root, "gleam.toml", settings)?.is_some();
    let mut inputs = None;
    let kind = if cargo.is_some() {
        let manifest = library::read_toml(&root, "Cargo.toml", settings)?;
        let package = manifest
            .get("package")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| library::error("Cargo.toml requires a root package"))?;
        let binaries = existing_cli::binary_target_paths(&root, &manifest, package)?;
        if binaries.is_empty() {
            inputs = Some(preflight_library_with_settings(&root, settings)?);
            Preset::RustLibrary
        } else {
            preflight_existing_cli_with_settings(&root, settings)?;
            Preset::RustCli
        }
    } else if gleam {
        Preset::GleamLibrary
    } else {
        return Err(library::error(
            "existing CI requires a supported native Cargo.toml or gleam.toml project",
        ));
    };
    if gleam {
        preflight_gleam_with_settings(&root, settings)?;
    }
    Ok((
        if gleam && cargo.is_some() {
            Preset::Mixed
        } else {
            kind
        },
        inputs,
    ))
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
