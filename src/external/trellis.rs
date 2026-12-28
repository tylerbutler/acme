use super::{ExternalToolRunner, PendingRecord, RECORD, file_hash};
use crate::config::{TrellisReleaseConfig, validate_local_reusable_workflow};
use crate::release::trellis::{self as native, INPUTS, Inputs, WORKFLOWS, error};
use crate::render::{SyncError, read_regular};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format_version: u32,
    tools: Vec<ToolRecord>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolRecord {
    module: String,
    tool: String,
    version: String,
    validation_kind: String,
    inputs: BTreeMap<String, Option<String>>,
    outputs: BTreeMap<String, String>,
}

fn snapshot(
    inputs: &Inputs,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Record, SyncError> {
    let hashes = inputs
        .files
        .iter()
        .map(|(path, bytes)| {
            Ok((
                path.clone(),
                bytes
                    .as_ref()
                    .map(|bytes| file_hash(path, bytes))
                    .transpose()?,
            ))
        })
        .collect::<Result<_, SyncError>>()?;
    let outputs = inputs
        .workflow_paths
        .iter()
        .map(|path| {
            let bytes = read(path)?
                .filter(|bytes| !bytes.is_empty())
                .ok_or_else(|| {
                    error(format!("missing or empty native generated output: {path}"))
                })?;
            let document: serde_yaml_ng::Value =
                serde_yaml_ng::from_str(native::text(path, &bytes)?)
                    .map_err(|source| error(format!("{path}: invalid YAML: {source}")))?;
            if document
                .get("env")
                .and_then(|env| env.get("TRELLIS_VERSION"))
                .is_some_and(|version| version.as_str() != Some(inputs.version.as_str()))
            {
                return Err(error(format!(
                    "{path}: TRELLIS_VERSION must match the exact native mise pin"
                )));
            }
            validate_references(&document, inputs)?;
            Ok((path.clone(), file_hash(path, &bytes)?))
        })
        .collect::<Result<_, SyncError>>()?;
    Ok(Record {
        format_version: 2,
        tools: vec![ToolRecord {
            module: "github-release-execution".into(),
            tool: "trellis".into(),
            version: inputs.version.clone(),
            validation_kind: "trellis-ci-generate-v1".into(),
            inputs: hashes,
            outputs,
        }],
    })
}

fn validate_references(value: &serde_yaml_ng::Value, inputs: &Inputs) -> Result<(), SyncError> {
    match value {
        serde_yaml_ng::Value::Mapping(mapping) => {
            if let Some(reference) = mapping.get("uses") {
                let reference = reference
                    .as_str()
                    .ok_or_else(|| error("native workflow uses must be a literal string"))?;
                let valid = reference.strip_prefix("./").map_or_else(
                    || {
                        reference.rsplit_once('@').is_some_and(|(source, sha)| {
                            source.contains('/')
                                && source.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric() || b"/._-".contains(&byte)
                                })
                                && sha.len() == 40
                                && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
                    },
                    |path| {
                        validate_local_reusable_workflow(reference).is_ok()
                            && inputs.files.contains_key(path)
                    },
                );
                if !valid {
                    return Err(error(format!(
                        "native workflow reference {reference:?} requires a full SHA or a captured local extension workflow"
                    )));
                }
            }
            mapping
                .values()
                .try_for_each(|value| validate_references(value, inputs))
        }
        serde_yaml_ng::Value::Sequence(values) => values
            .iter()
            .try_for_each(|value| validate_references(value, inputs)),
        _ => Ok(()),
    }
}

fn parse(bytes: &[u8]) -> Result<Record, SyncError> {
    let record: Record = serde_json::from_slice(bytes)
        .map_err(|source| error(format!("{RECORD}: invalid format-2 record: {source}")))?;
    let [tool] = record.tools.as_slice() else {
        return Err(error("format 2 requires exactly one Trellis tool entry"));
    };
    let valid_hash = |hash: &String| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    if record.format_version != 2
        || tool.module != "github-release-execution"
        || tool.tool != "trellis"
        || tool.validation_kind != "trellis-ci-generate-v1"
        || semver::Version::parse(&tool.version).is_err()
        || !INPUTS.iter().all(|path| tool.inputs.contains_key(*path))
        || !tool.inputs.iter().all(|(path, hash)| {
            INPUTS.contains(&path.as_str())
                || (hash.is_some()
                    && !WORKFLOWS.contains(&path.as_str())
                    && validate_local_reusable_workflow(&format!("./{path}")).is_ok())
        })
        || !tool.outputs.contains_key(WORKFLOWS[1])
        || !tool
            .outputs
            .keys()
            .all(|path| WORKFLOWS.contains(&path.as_str()))
        || !tool.outputs.values().all(valid_hash)
        || !tool.inputs.values().flatten().all(valid_hash)
        || tool.inputs["gleam.toml"].is_none()
        || tool.inputs["trellis.toml"].is_some()
        || tool.inputs[".tool-versions"].is_some()
        || (tool.inputs[".mise.toml"].is_some() == tool.inputs["mise.toml"].is_some())
    {
        return Err(error(format!(
            "{RECORD}: incompatible format-2 provider, input/output inventory or hash; the old input-only acme-trellis-integration-v1 baseline requires an explicit migration to checked native generated outputs; do not overwrite or reinterpret an incompatible baseline"
        )));
    }
    Ok(record)
}

fn record_from(
    config: &TrellisReleaseConfig,
    previous: Option<&[u8]>,
    validate: impl FnOnce(&Inputs) -> Result<(), SyncError>,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Vec<u8>, SyncError> {
    if let Some(bytes) = previous {
        parse(bytes)?;
    }
    let captured = native::capture(config, &mut read)?;
    let record = snapshot(&captured, &mut read)?;
    validate(&captured)?;
    let after = native::capture(config, &mut read)?;
    if captured != after || record != snapshot(&after, read)? {
        return Err(error(
            "native inputs or outputs changed during validation; no snapshot accepted",
        ));
    }
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(error)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn verify_from(
    config: &TrellisReleaseConfig,
    bytes: &[u8],
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<(), SyncError> {
    let record = parse(bytes)?;
    let captured = native::capture(config, &mut read)?;
    if record != snapshot(&captured, read)? {
        return Err(error(format!(
            "{RECORD}: native inputs, generated outputs or declared tool pin differ from the baseline; review the change before ordinary acme sync; verification never refreshes hashes"
        )));
    }
    Ok(())
}

pub(super) fn verify(config: &TrellisReleaseConfig, root: &Path) -> Result<(), SyncError> {
    let bytes = read_regular(&root.join(RECORD))?
        .ok_or_else(|| error(format!("{RECORD}: missing external baseline")))?;
    verify_from(config, &bytes, |path| read_regular(&root.join(path)))
}

pub(super) fn prepare(
    config: &TrellisReleaseConfig,
    root: &Path,
    check: bool,
    tools: &impl ExternalToolRunner,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<PendingRecord>, SyncError> {
    let check_ownership = |captured: &Inputs| {
        if settings
            .keys()
            .any(|path| captured.files.contains_key(path) || captured.workflow_paths.contains(path))
        {
            return Err(error(
                "native Trellis inputs and generated outputs are externally owned; remove Acme-managed settings for these files",
            ));
        }
        Ok(())
    };
    if check {
        check_ownership(&native::capture(config, |path| {
            read_regular(&root.join(path))
        })?)?;
        verify(config, root)?;
        return Ok(None);
    }
    let before = read_regular(&root.join(RECORD))?;
    let after = record_from(
        config,
        before.as_deref(),
        |captured| {
            check_ownership(captured)?;
            let version = tools.run(root, "trellis", &["--version"]).map_err(error)?;
            let version = std::str::from_utf8(&version).map_err(error)?.trim();
            let expected = format!("trellis {}", captured.version);
            let matches = version.strip_prefix(&expected).is_some_and(|suffix| {
                suffix.is_empty()
                    || suffix
                        .strip_prefix(" (")
                        .and_then(|description| description.strip_suffix(')'))
                        .is_some_and(|description| {
                            !description.is_empty()
                                && description.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric() || b"-._".contains(&byte)
                                })
                        })
            });
            if !matches {
                return Err(error(format!(
                    "requires installed trellis {}",
                    captured.version
                )));
            }
            tools
                .run(root, "trellis", &["ci", "generate", "--check"])
                .map_err(error)?;
            Ok(())
        },
        |path| read_regular(&root.join(path)),
    )?;
    Ok(Some(PendingRecord { before, after }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WORKFLOW: &[u8] = b"name: Trellis\nenv:\n  TRELLIS_VERSION: \"1.9.1\"\njobs:\n  check:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n";

    fn config() -> TrellisReleaseConfig {
        toml::from_str("").unwrap()
    }

    fn record_from(
        config: &TrellisReleaseConfig,
        previous: Option<&[u8]>,
        read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
    ) -> Result<Vec<u8>, SyncError> {
        super::record_from(config, previous, |_| Ok(()), read)
    }

    struct Tools;

    impl ExternalToolRunner for Tools {
        fn run(&self, _: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
            assert_eq!(executable, "trellis");
            match arguments {
                ["--version"] => Ok(b"trellis 1.9.1\n".to_vec()),
                ["ci", "generate", "--check"] => Ok(Vec::new()),
                _ => panic!("unexpected native command: {arguments:?}"),
            }
        }
    }

    fn files() -> BTreeMap<String, Option<Vec<u8>>> {
        BTreeMap::from([
            (".mise.toml".into(), None),
            (".tool-versions".into(), None),
            (
                "gleam.toml".into(),
                Some(b"[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n".to_vec()),
            ),
            ("manifest.toml".into(), None),
            (
                "mise.toml".into(),
                Some(b"[tools]\ntrellis = \"1.9.1\"\n".to_vec()),
            ),
            ("trellis.toml".into(), None),
            (
                ".github/workflows/trellis-pr.yml".into(),
                Some(WORKFLOW.to_vec()),
            ),
            (
                ".github/workflows/trellis-release.yml".into(),
                Some(WORKFLOW.to_vec()),
            ),
        ])
    }

    #[test]
    fn generated_output_record_is_deterministic_and_binds_optional_absence() {
        let files = files();
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        assert_eq!(
            bytes,
            record_from(&config(), Some(&bytes), |path| Ok(files[path].clone())).unwrap()
        );
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["format_version"], 2);
        assert_eq!(
            value["tools"][0]["validation_kind"],
            "trellis-ci-generate-v1"
        );
        assert_eq!(value["tools"][0]["version"], "1.9.1");
        assert_eq!(value["tools"][0]["outputs"].as_object().unwrap().len(), 2);
        assert_eq!(
            value["tools"][0]["inputs"][".mise.toml"],
            serde_json::Value::Null
        );
        assert_eq!(
            value["tools"][0]["inputs"]["manifest.toml"],
            serde_json::Value::Null
        );
        assert_eq!(
            value["tools"][0]["inputs"]["trellis.toml"],
            serde_json::Value::Null
        );
        assert_eq!(bytes.last(), Some(&b'\n'));
        verify_from(&config(), &bytes, |path| Ok(files[path].clone())).unwrap();
    }

    #[test]
    fn generated_workflow_drift_cannot_pass_verification() {
        let mut files = files();
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        files.insert(
            ".github/workflows/trellis-pr.yml".into(),
            Some([WORKFLOW, b"# changed\n"].concat()),
        );
        assert!(verify_from(&config(), &bytes, |path| Ok(files[path].clone())).is_err());
    }

    #[test]
    fn generator_success_does_not_allow_mismatched_workflow_pin() {
        for replacement in [
            "TRELLIS_VERSION: \"1.8.0\"",
            "TRELLIS_VERSION: \"${{ inputs.version }}\"",
        ] {
            let mut files = files();
            let workflow = String::from_utf8(WORKFLOW.to_vec())
                .unwrap()
                .replace("TRELLIS_VERSION: \"1.9.1\"", replacement);
            files.insert(
                ".github/workflows/trellis-release.yml".into(),
                Some(workflow.into_bytes()),
            );
            assert!(
                record_from(&config(), None, |path| Ok(files[path].clone())).is_err(),
                "{replacement}"
            );
        }
    }

    #[test]
    fn mise_owned_trellis_pin_needs_no_duplicate_workflow_version() {
        let mut files = files();
        let workflow = String::from_utf8(WORKFLOW.to_vec())
            .unwrap()
            .replace("env:\n  TRELLIS_VERSION: \"1.9.1\"\n", "");
        files.insert(
            ".github/workflows/trellis-release.yml".into(),
            Some(workflow.into_bytes()),
        );
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        verify_from(&config(), &bytes, |path| Ok(files[path].clone())).unwrap();
    }

    #[test]
    fn native_workflow_outputs_must_be_present_valid_and_sha_pinned() {
        for output in [
            None,
            Some(Vec::new()),
            Some(vec![255]),
            Some(b"env: [\n".to_vec()),
            Some(
                WORKFLOW
                    .iter()
                    .flat_map(|byte| {
                        if *byte == b'\n' {
                            vec![b'\r', b'\n']
                        } else {
                            vec![*byte]
                        }
                    })
                    .collect(),
            ),
            Some(
                String::from_utf8(WORKFLOW.to_vec())
                    .unwrap()
                    .replace("1111111111111111111111111111111111111111", "v5")
                    .into_bytes(),
            ),
            Some(
                String::from_utf8(WORKFLOW.to_vec())
                    .unwrap()
                    .replace(
                        "actions/checkout@1111111111111111111111111111111111111111",
                        "./mise.toml",
                    )
                    .into_bytes(),
            ),
        ] {
            let mut files = files();
            files.insert(".github/workflows/trellis-release.yml".into(), output);
            assert!(record_from(&config(), None, |path| Ok(files[path].clone())).is_err());
        }
    }

    #[test]
    fn external_outputs_never_become_managed_in_record_or_check_mode() {
        let project = Project::new();
        let pending = prepare(&config(), &project.0, false, &Tools, &BTreeMap::new())
            .unwrap()
            .unwrap();
        std::fs::create_dir(project.0.join("factory")).unwrap();
        std::fs::write(project.0.join(RECORD), &pending.after).unwrap();
        let path = ".github/workflows/trellis-release.yml";
        let settings = BTreeMap::from([(path.to_owned(), b"rewritten".to_vec())]);
        for check in [false, true] {
            assert!(prepare(&config(), &project.0, check, &Tools, &settings).is_err());
            assert_eq!(std::fs::read(project.0.join(path)).unwrap(), WORKFLOW);
            assert_eq!(
                std::fs::read(project.0.join(RECORD)).unwrap(),
                pending.after
            );
            assert!(!project.0.join("factory/managed-files.json").exists());
        }
    }

    #[test]
    fn failed_checker_does_not_record() {
        struct FailedCheck;
        impl ExternalToolRunner for FailedCheck {
            fn run(
                &self,
                _: &Path,
                executable: &str,
                arguments: &[&str],
            ) -> Result<Vec<u8>, String> {
                assert_eq!(executable, "trellis");
                match arguments {
                    ["--version"] => Ok(b"trellis 1.9.1\n".to_vec()),
                    ["ci", "generate", "--check"] => Err("native generation drift".into()),
                    _ => panic!("unexpected native command: {arguments:?}"),
                }
            }
        }
        let project = Project::new();
        let pending = prepare(&config(), &project.0, false, &Tools, &BTreeMap::new())
            .unwrap()
            .unwrap();
        std::fs::create_dir(project.0.join("factory")).unwrap();
        std::fs::write(project.0.join(RECORD), &pending.after).unwrap();
        let error = prepare(&config(), &project.0, false, &FailedCheck, &BTreeMap::new())
            .err()
            .unwrap();
        assert!(
            error.to_string().contains("native generation drift"),
            "{error}"
        );
        assert_eq!(
            std::fs::read(project.0.join(RECORD)).unwrap(),
            pending.after
        );
    }

    #[test]
    fn installed_version_accepts_native_git_description_without_weakening_the_pin() {
        struct VersionedTools(&'static str);
        impl ExternalToolRunner for VersionedTools {
            fn run(
                &self,
                root: &Path,
                executable: &str,
                arguments: &[&str],
            ) -> Result<Vec<u8>, String> {
                if arguments == ["--version"] {
                    return Ok(self.0.as_bytes().to_vec());
                }
                Tools.run(root, executable, arguments)
            }
        }
        for (version, accepted) in [
            ("trellis 1.9.1\n", true),
            ("trellis 1.9.1 (v1.9.1)\n", true),
            ("trellis 1.9.1 (v1.9.1-4-g757ab40)\n", true),
            ("trellis 1.9.11\n", false),
            ("trellis 1.9.0 (v1.9.1)\n", false),
            ("trellis 1.9.1 arbitrary suffix\n", false),
            ("other 1.9.1\n", false),
        ] {
            let project = Project::new();
            let result = prepare(
                &config(),
                &project.0,
                false,
                &VersionedTools(version),
                &BTreeMap::new(),
            );
            assert_eq!(
                result.is_ok(),
                accepted,
                "{version}: {}",
                result
                    .err()
                    .map_or_else(String::new, |error| error.to_string())
            );
        }
    }

    #[test]
    fn verification_never_runs_tools_or_refreshes() {
        struct NoTools;
        impl ExternalToolRunner for NoTools {
            fn run(&self, _: &Path, _: &str, _: &[&str]) -> Result<Vec<u8>, String> {
                panic!("verification must not run tools");
            }
        }
        let project = Project::new();
        let pending = prepare(&config(), &project.0, false, &Tools, &BTreeMap::new())
            .unwrap()
            .unwrap();
        std::fs::create_dir(project.0.join("factory")).unwrap();
        std::fs::write(project.0.join(RECORD), &pending.after).unwrap();
        assert!(
            prepare(&config(), &project.0, true, &NoTools, &BTreeMap::new())
                .unwrap()
                .is_none()
        );
        std::fs::write(
            project.0.join(".github/workflows/trellis-pr.yml"),
            [WORKFLOW, b"# changed\n"].concat(),
        )
        .unwrap();
        assert!(prepare(&config(), &project.0, true, &NoTools, &BTreeMap::new()).is_err());
        assert_eq!(
            std::fs::read(project.0.join(RECORD)).unwrap(),
            pending.after
        );
    }

    #[test]
    #[ignore = "requires ACME_TRELLIS_BINARY pointing to the reviewed native source build"]
    fn real_native_generated_workflows_pass_the_external_provider() {
        struct NativeTools(String);
        impl ExternalToolRunner for NativeTools {
            fn run(
                &self,
                root: &Path,
                executable: &str,
                arguments: &[&str],
            ) -> Result<Vec<u8>, String> {
                assert_eq!(executable, "trellis");
                crate::external::SystemTools.run(root, &self.0, arguments)
            }
        }
        let tools = NativeTools(std::env::var("ACME_TRELLIS_BINARY").unwrap());
        let project = Project::new();
        for path in WORKFLOWS {
            std::fs::remove_file(project.0.join(path)).unwrap();
        }
        std::fs::write(project.0.join("gleam.toml"), "[tools.trellis]\nmembers = [\"packages/*\"]\n[tools.trellis.publish.lifecycle]\ndefault = \"git_only\"\n[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n").unwrap();
        std::fs::create_dir_all(project.0.join("packages/demo")).unwrap();
        std::fs::write(
            project.0.join("packages/demo/gleam.toml"),
            "name = \"demo\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        assert!(
            std::process::Command::new("git")
                .current_dir(&project.0)
                .args(["init", "--quiet", "--template=", "--initial-branch=main"])
                .status()
                .unwrap()
                .success()
        );
        tools
            .run(&project.0, "trellis", &["ci", "generate"])
            .unwrap();
        let pending = prepare(&config(), &project.0, false, &tools, &BTreeMap::new())
            .unwrap()
            .unwrap();
        verify_from(&config(), &pending.after, |path| {
            read_regular(&project.0.join(path))
        })
        .unwrap();
        let metadata: serde_json::Value = serde_json::from_slice(&pending.after).unwrap();
        assert_eq!(
            metadata["tools"][0]["outputs"].as_object().unwrap().len(),
            2
        );
        assert!(!project.0.join(RECORD).exists());
        assert!(!project.0.join("factory/managed-files.json").exists());
    }

    #[test]
    fn changed_generated_outputs_during_validation_do_not_record() {
        let files = files();
        let mut reads = 0;
        let result = record_from(&config(), None, |path| {
            if path == ".github/workflows/trellis-release.yml" {
                reads += 1;
                if reads > 1 {
                    return Ok(Some([WORKFLOW, b"# changed\n"].concat()));
                }
            }
            Ok(files[path].clone())
        });
        assert!(result.is_err());
    }

    #[test]
    fn verification_detects_drift_without_refreshing() {
        let mut files = files();
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        files.insert(
            "gleam.toml".into(),
            Some(
                b"version = \"1.2.4\"\n[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n"
                    .to_vec(),
            ),
        );
        assert!(verify_from(&config(), &bytes, |path| Ok(files[path].clone())).is_err());
        let refreshed =
            record_from(&config(), Some(&bytes), |path| Ok(files[path].clone())).unwrap();
        assert_ne!(bytes, refreshed);
        verify_from(&config(), &refreshed, |path| Ok(files[path].clone())).unwrap();
        files.insert(".mise.toml".into(), files["mise.toml"].clone());
        assert!(verify_from(&config(), &refreshed, |path| Ok(files[path].clone())).is_err());
    }

    #[test]
    fn malformed_incompatible_or_record_derived_inventories_are_rejected() {
        let files = files();
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        let valid: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for (pointer, value) in [
            ("/format_version", json!(1)),
            ("/unexpected", json!(true)),
            ("/tools/0/tool", json!("cargo-dist")),
            ("/tools/0/module", json!("other")),
            ("/tools/0/version", json!("latest")),
            ("/tools/0/validation_kind", json!("untrusted")),
            (
                "/tools/0/validation_kind",
                json!("acme-trellis-integration-v1"),
            ),
            ("/tools/0/generation_options", json!(["arbitrary"])),
            ("/tools/0/inputs/gleam.toml", json!("A".repeat(64))),
            ("/tools/0/inputs/manifest.toml", json!("a")),
            ("/tools/0/inputs/gleam.toml", serde_json::Value::Null),
            ("/tools/0/inputs/extra", json!("a".repeat(64))),
            ("/tools/0/outputs", json!({"../outside": "a".repeat(64)})),
        ] {
            let mut invalid = valid.clone();
            if let Some(target) = invalid.pointer_mut(pointer) {
                *target = value;
            } else {
                let (parent, key) = pointer.rsplit_once('/').unwrap();
                invalid.pointer_mut(parent).unwrap()[key] = value;
            }
            let invalid = serde_json::to_vec(&invalid).unwrap();
            assert!(
                record_from(&config(), Some(&invalid), |path| Ok(files[path].clone())).is_err(),
                "{pointer}"
            );
            assert!(
                verify_from(&config(), &invalid, |path| Ok(files[path].clone())).is_err(),
                "{pointer}"
            );
        }
        assert!(record_from(&config(), Some(b"not JSON"), |path| Ok(files[path].clone())).is_err());
    }

    #[test]
    fn changed_inputs_are_rejected_before_a_record_is_accepted() {
        let files = files();
        let mut reads = 0;
        let error = record_from(&config(), None, |path| {
            reads += 1;
            if reads > 4 && path == "gleam.toml" {
                Ok(Some(b"version = \"changed\"\n[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n".to_vec()))
            } else {
                Ok(files[path].clone())
            }
        })
        .unwrap_err();
        assert!(error.to_string().contains("changed"), "{error}");
    }

    #[test]
    fn provider_prepares_only_metadata_and_verification_is_read_only() {
        let project = Project::new();
        let config = config();
        assert!(verify(&config, &project.0).is_err());
        assert!(!project.0.join(RECORD).exists());
        let pending = prepare(&config, &project.0, false, &Tools, &BTreeMap::new())
            .unwrap()
            .unwrap();
        assert!(pending.before.is_none());
        assert!(!project.0.join(RECORD).exists());
        std::fs::create_dir(project.0.join("factory")).unwrap();
        std::fs::write(project.0.join(RECORD), &pending.after).unwrap();
        prepare(&config, &project.0, true, &Tools, &BTreeMap::new()).unwrap();
        let native_before = std::fs::read(project.0.join("gleam.toml")).unwrap();
        let managed = BTreeMap::from([("gleam.toml".into(), b"changed".to_vec())]);
        assert!(prepare(&config, &project.0, false, &Tools, &managed).is_err());
        assert_eq!(
            std::fs::read(project.0.join("gleam.toml")).unwrap(),
            native_before
        );
        std::fs::write(project.0.join("manifest.toml"), "packages = []\n").unwrap();
        assert!(prepare(&config, &project.0, true, &Tools, &BTreeMap::new()).is_err());
        assert_eq!(
            std::fs::read(project.0.join(RECORD)).unwrap(),
            pending.after
        );
    }

    #[cfg(unix)]
    #[test]
    fn provider_rejects_symlink_inputs_records_and_unsafe_ancestors() {
        use std::os::unix::fs::symlink;
        let project = Project::new();
        let gleam = project.0.join("gleam.toml");
        std::fs::rename(&gleam, project.0.join("native.toml")).unwrap();
        symlink("native.toml", &gleam).unwrap();
        assert!(prepare(&config(), &project.0, false, &Tools, &BTreeMap::new()).is_err());
        std::fs::remove_file(&gleam).unwrap();
        std::fs::rename(project.0.join("native.toml"), &gleam).unwrap();
        std::fs::create_dir(project.0.join("metadata")).unwrap();
        symlink("metadata", project.0.join("factory")).unwrap();
        assert!(prepare(&config(), &project.0, false, &Tools, &BTreeMap::new()).is_err());
        std::fs::remove_file(project.0.join("factory")).unwrap();
        std::fs::create_dir(project.0.join("factory")).unwrap();
        symlink("../gleam.toml", project.0.join(RECORD)).unwrap();
        assert!(prepare(&config(), &project.0, false, &Tools, &BTreeMap::new()).is_err());
        assert!(verify(&config(), &project.0).is_err());
    }

    struct Project(std::path::PathBuf);

    impl Project {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "acme-trellis-snapshot-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&root).unwrap();
            for (path, bytes) in files() {
                if let Some(bytes) = bytes {
                    std::fs::create_dir_all(root.join(&path).parent().unwrap()).unwrap();
                    std::fs::write(root.join(path), bytes).unwrap();
                }
            }
            Self(root)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
}
