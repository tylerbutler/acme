//! Check and record the workflows that Trellis generates.
use crate::FactoryConfig;
use crate::config::{ReleaseImplementation, ReleaseIntentImplementation};
use crate::external::{
    ExternalToolRunner, PendingRecord, RECORD, Record, ToolDefinition, run_checks, snapshot_tools,
    sync_recovery,
};
use crate::render::{SyncError, read_regular};
use std::collections::BTreeSet;
use std::path::Path;

const INTENT: &str = "release_intent";
const RELEASE: &str = "github-release-execution";

/// Return true when Trellis supplies the files for an enabled module.
pub fn selected(config: &FactoryConfig, module: &str) -> bool {
    let modules = &config.modules;
    match module {
        INTENT => modules
            .release_intent
            .active()
            .is_some_and(|intent| intent.implementation() == ReleaseIntentImplementation::Trellis),
        RELEASE => {
            modules.release.enabled()
                && modules.release.implementation() == Some(ReleaseImplementation::Trellis)
        }
        _ => false,
    }
}

fn error(message: impl std::fmt::Display) -> SyncError {
    let tool = format!(
        "github:tylerbutler/trellis@{}",
        crate::manifest::builtin_version(INTENT, "trellis")
    );
    SyncError(format!(
        "{RECORD}: {message}; set [tools.trellis.ci] workflows in gleam.toml, run `mise exec {tool} -- trellis ci generate`, review the workflows, then {}",
        sync_recovery(&tool)
    ))
}

/// List the generated workflows for each enabled module.
///
/// Do not record `gleam.toml`. Its version changes in each release PR.
/// The generated PR workflow finds configuration drift.
pub fn definitions(config: &FactoryConfig) -> Vec<ToolDefinition> {
    [
        (
            INTENT,
            &[
                ".github/workflows/trellis-pr.yml",
                ".github/workflows/trellis-prepare.yml",
            ][..],
        ),
        (RELEASE, &[".github/workflows/trellis-publish.yml"][..]),
    ]
    .into_iter()
    .filter(|(module, _)| selected(config, module))
    .map(|(module, outputs)| ToolDefinition {
        module,
        tool: "trellis",
        executable: "trellis",
        version: crate::manifest::builtin_version(module, "trellis"),
        generation_options: vec!["ci".into(), "generate".into()],
        inputs: Vec::new(),
        outputs: outputs.iter().map(|path| (*path).to_owned()).collect(),
    })
    .collect()
}

fn snapshot(root: &Path, definitions: &[ToolDefinition]) -> Result<Record, SyncError> {
    snapshot_tools(definitions, |path| read_regular(&root.join(path)), error)
}

pub fn verify(root: &Path, definitions: &[ToolDefinition]) -> Result<(), SyncError> {
    let bytes = read_regular(&root.join(RECORD))?.ok_or_else(|| error("missing record"))?;
    let record: Record = serde_json::from_slice(&bytes)
        .map_err(|source| error(format!("invalid record: {source}")))?;
    if record != snapshot(root, definitions)? {
        return Err(error("the generated workflows differ from the record"));
    }
    Ok(())
}

pub fn prepare(
    root: &Path,
    definitions: &[ToolDefinition],
    tools: &impl ExternalToolRunner,
) -> Result<PendingRecord, SyncError> {
    // Trellis installs itself in the workflows when mise has no Trellis pin.
    // Acme can add that pin in this sync and make the workflows stale.
    if !crate::release_intent::pins_trellis(root).map_err(error)? {
        return Err(error(format!(
            "pin github:tylerbutler/trellis {} in mise.toml first",
            definitions[0].version
        )));
    }
    let before = read_regular(&root.join(RECORD))?;
    let captured = snapshot(root, definitions)?;
    run_checks(root, &definitions[0], tools).map_err(error)?;
    if captured != snapshot(root, definitions)? {
        return Err(error("the workflows changed during validation"));
    }
    let mut after = serde_json::to_vec_pretty(&captured).map_err(error)?;
    after.push(b'\n');
    Ok(PendingRecord { before, after })
}

/// Return the secret names that the generated workflows use.
pub fn secrets(root: &Path, definitions: &[ToolDefinition]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for path in definitions
        .iter()
        .flat_map(|definition| &definition.outputs)
    {
        let Ok(Some(bytes)) = read_regular(&root.join(path)) else {
            continue;
        };
        for reference in String::from_utf8_lossy(&bytes).split("secrets.").skip(1) {
            let name: String = reference
                .chars()
                .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
                .collect();
            if !name.is_empty() && name != "GITHUB_TOKEN" {
                names.insert(name);
            }
        }
    }
    names
}
