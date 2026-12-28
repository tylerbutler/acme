use super::{PendingRecord, RECORD, file_hash};
use crate::config::TrellisReleaseConfig;
use crate::release::trellis::{self as native, INPUTS, Inputs, error};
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

fn snapshot(inputs: &Inputs) -> Result<Record, SyncError> {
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
    Ok(Record {
        format_version: 2,
        tools: vec![ToolRecord {
            module: "github-release-execution".into(),
            tool: "trellis".into(),
            version: inputs.version.clone(),
            validation_kind: "acme-trellis-integration-v1".into(),
            inputs: hashes,
            outputs: BTreeMap::new(),
        }],
    })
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
        || tool.validation_kind != "acme-trellis-integration-v1"
        || semver::Version::parse(&tool.version).is_err()
        || !tool.outputs.is_empty()
        || !tool.inputs.keys().map(String::as_str).eq(INPUTS)
        || !tool.inputs.values().flatten().all(valid_hash)
        || tool.inputs["gleam.toml"].is_none()
        || (tool.inputs[".mise.toml"].is_some() == tool.inputs["mise.toml"].is_some())
    {
        return Err(error(format!(
            "{RECORD}: incompatible format-2 provider, input inventory or hash; do not overwrite or reinterpret another provider's baseline"
        )));
    }
    Ok(record)
}

fn record_from(
    config: &TrellisReleaseConfig,
    previous: Option<&[u8]>,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<Vec<u8>, SyncError> {
    if let Some(bytes) = previous {
        parse(bytes)?;
    }
    let captured = native::capture(config, &mut read)?;
    let record = snapshot(&captured)?;
    if captured != native::capture(config, read)? {
        return Err(error(
            "native inputs changed during validation; no snapshot accepted",
        ));
    }
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(error)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn verify_from(
    config: &TrellisReleaseConfig,
    bytes: &[u8],
    read: impl FnMut(&str) -> Result<Option<Vec<u8>>, SyncError>,
) -> Result<(), SyncError> {
    let record = parse(bytes)?;
    if record != snapshot(&native::capture(config, read)?)? {
        return Err(error(format!(
            "{RECORD}: native inputs or declared tool pin differ from the baseline; review the change before ordinary acme sync; verification never refreshes hashes"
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
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<PendingRecord>, SyncError> {
    if settings.keys().any(|path| INPUTS.contains(&path.as_str())) {
        return Err(error(
            "native Trellis inputs are project-owned; remove Acme-managed settings for these files",
        ));
    }
    if check {
        verify(config, root)?;
        return Ok(None);
    }
    let before = read_regular(&root.join(RECORD))?;
    let after = record_from(config, before.as_deref(), |path| {
        read_regular(&root.join(path))
    })?;
    Ok(Some(PendingRecord { before, after }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> TrellisReleaseConfig {
        toml::from_str("release_mode = \"git_only\"").unwrap()
    }

    fn files() -> BTreeMap<String, Option<Vec<u8>>> {
        BTreeMap::from([
            (".mise.toml".into(), None),
            ("gleam.toml".into(), Some(b"[tools.trellis]\n".to_vec())),
            ("manifest.toml".into(), None),
            (
                "mise.toml".into(),
                Some(b"[tools]\ntrellis = \"1.9.1\"\n".to_vec()),
            ),
        ])
    }

    #[test]
    fn input_only_record_is_deterministic_and_binds_optional_absence() {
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
            "acme-trellis-integration-v1"
        );
        assert_eq!(value["tools"][0]["version"], "1.9.1");
        assert_eq!(value["tools"][0]["outputs"], json!({}));
        assert_eq!(
            value["tools"][0]["inputs"][".mise.toml"],
            serde_json::Value::Null
        );
        assert_eq!(
            value["tools"][0]["inputs"]["manifest.toml"],
            serde_json::Value::Null
        );
        assert_eq!(
            value["tools"][0]["inputs"]["gleam.toml"],
            "7f8faddc25139099868b3d36d60f40af631db8bd6869bc6c1d54b2e95fc6b223"
        );
        assert_eq!(bytes.last(), Some(&b'\n'));
        verify_from(&config(), &bytes, |path| Ok(files[path].clone())).unwrap();
    }

    #[test]
    fn verification_detects_drift_without_refreshing() {
        let mut files = files();
        let bytes = record_from(&config(), None, |path| Ok(files[path].clone())).unwrap();
        files.insert(
            "gleam.toml".into(),
            Some(b"version = \"1.2.4\"\n[tools.trellis]\n".to_vec()),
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
                Ok(Some(b"version = \"changed\"\n[tools.trellis]\n".to_vec()))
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
        let pending = prepare(&config, &project.0, false, &BTreeMap::new())
            .unwrap()
            .unwrap();
        assert!(pending.before.is_none());
        assert!(!project.0.join(RECORD).exists());
        std::fs::create_dir(project.0.join("factory")).unwrap();
        std::fs::write(project.0.join(RECORD), &pending.after).unwrap();
        prepare(&config, &project.0, true, &BTreeMap::new()).unwrap();
        let native_before = std::fs::read(project.0.join("gleam.toml")).unwrap();
        let managed = BTreeMap::from([("gleam.toml".into(), b"changed".to_vec())]);
        assert!(prepare(&config, &project.0, false, &managed).is_err());
        assert_eq!(
            std::fs::read(project.0.join("gleam.toml")).unwrap(),
            native_before
        );
        std::fs::write(project.0.join("manifest.toml"), "packages = []\n").unwrap();
        assert!(prepare(&config, &project.0, true, &BTreeMap::new()).is_err());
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
        assert!(prepare(&config(), &project.0, false, &BTreeMap::new()).is_err());
        std::fs::remove_file(&gleam).unwrap();
        std::fs::rename(project.0.join("native.toml"), &gleam).unwrap();
        std::fs::create_dir(project.0.join("metadata")).unwrap();
        symlink("metadata", project.0.join("factory")).unwrap();
        assert!(prepare(&config(), &project.0, false, &BTreeMap::new()).is_err());
        std::fs::remove_file(project.0.join("factory")).unwrap();
        std::fs::create_dir(project.0.join("factory")).unwrap();
        symlink("../gleam.toml", project.0.join(RECORD)).unwrap();
        assert!(prepare(&config(), &project.0, false, &BTreeMap::new()).is_err());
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
