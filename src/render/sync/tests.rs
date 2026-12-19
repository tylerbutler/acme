use super::*;
use crate::{BuiltinModule, ModuleAsset};

const OLD: &str = "outputs/fileA";
const NEW: &str = "outputs/fileB";
const OWNER: &str = "labels";
const BYTES: &[u8] = b"managed output\n";

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-retired-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("unrelated"), b"keep\n").unwrap();
        Self(root)
    }

    fn sync(
        &self,
        path: &'static str,
        version: &'static str,
        retired: &'static [&'static str],
        check: bool,
    ) -> Result<SyncReport, SyncError> {
        let module = BuiltinModule {
            assets: match path {
                OLD => &[ModuleAsset {
                    output_path: OLD,
                    contents: BYTES,
                }],
                NEW => &[ModuleAsset {
                    output_path: NEW,
                    contents: BYTES,
                }],
                _ => unreachable!(),
            },
            retired_paths: retired,
            ..*builtin_modules()
                .iter()
                .find(|module| module.manifest().unwrap().name == OWNER)
                .unwrap()
        };
        let inventory = OwnershipInventory::from_modules(&[module], &[])?;
        synchronize_with_inventory(
            &self.0,
            check,
            BTreeMap::new(),
            BytePlan {
                acme_version: version,
                outputs: vec![super::super::ByteOutput {
                    module: OWNER.to_owned(),
                    path,
                    contents: BYTES.to_vec(),
                }],
            },
            &inventory,
            None,
        )
    }

    fn upgrade(&self, check: bool) -> Result<SyncReport, SyncError> {
        self.sync(NEW, "N+1", &[OLD], check)
    }

    fn seed(&self) {
        self.sync(OLD, "N", &[], false).unwrap();
    }

    fn record(&self) -> OwnershipRecord {
        serde_json::from_slice(&fs::read(self.0.join(RECORD)).unwrap()).unwrap()
    }

    fn write_record(&self, record: &OwnershipRecord) {
        fs::write(self.0.join(RECORD), serde_json::to_vec(record).unwrap()).unwrap();
    }

    fn tree(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, files);
                } else {
                    files.insert(path.clone(), fs::read(path).unwrap());
                }
            }
        }
        let mut files = BTreeMap::new();
        visit(&self.0, &mut files);
        files
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn retired_upgrade_previews_without_writes_then_cleans_up_idempotently() {
    let workspace = Workspace::new();
    workspace.seed();
    let before = workspace.tree();
    let preview = workspace.upgrade(true).unwrap();
    assert!(!preview.is_clean());
    assert_eq!(preview.removals, [OLD]);
    assert_eq!(preview.creates, [NEW]);
    assert!(preview.metadata_changed);
    assert_eq!(
        preview.to_string(),
        format!("remove {OLD}\ncreate {NEW}\nupdate {RECORD}\n")
    );
    assert_eq!(workspace.tree(), before);

    workspace.upgrade(false).unwrap();
    assert!(!workspace.0.join(OLD).exists());
    assert_eq!(fs::read(workspace.0.join(NEW)).unwrap(), BYTES);
    assert_eq!(fs::read(workspace.0.join("unrelated")).unwrap(), b"keep\n");
    let record = workspace.record();
    assert_eq!(record.format_version, 1);
    assert_eq!(record.acme_version, "N+1");
    assert_eq!(record.entries.len(), 1);
    assert_eq!(record.entries[0].module, OWNER);
    assert_eq!(record.entries[0].path, NEW);
    assert_eq!(record.entries[0].sha256, hash(BYTES));
    let after = workspace.tree();
    assert!(workspace.upgrade(true).unwrap().is_clean());
    assert!(workspace.upgrade(false).unwrap().is_clean());
    assert_eq!(workspace.tree(), after);
}

#[test]
fn missing_retired_output_is_forgotten_and_never_recreated() {
    let workspace = Workspace::new();
    workspace.seed();
    fs::remove_file(workspace.0.join(OLD)).unwrap();
    let before = workspace.tree();
    let preview = workspace.upgrade(true).unwrap();
    assert!(preview.removals.is_empty());
    assert_eq!(preview.creates, [NEW]);
    assert!(preview.metadata_changed);
    assert_eq!(workspace.tree(), before);
    workspace.upgrade(false).unwrap();
    assert!(!workspace.0.join(OLD).exists());
    assert_eq!(workspace.record().entries[0].path, NEW);
    assert!(workspace.upgrade(true).unwrap().is_clean());
}

#[test]
fn unowned_retired_output_is_not_adopted_even_with_exact_old_bytes() {
    let workspace = Workspace::new();
    workspace.seed();
    fs::remove_file(workspace.0.join(RECORD)).unwrap();
    workspace.upgrade(false).unwrap();
    assert_eq!(fs::read(workspace.0.join(OLD)).unwrap(), BYTES);
    assert_eq!(workspace.record().entries.len(), 1);
    assert_eq!(workspace.record().entries[0].path, NEW);
    assert!(workspace.upgrade(true).unwrap().is_clean());
}

#[test]
fn retired_upgrade_conflicts_fail_before_any_writes() {
    for edited_old in [false, true] {
        let workspace = Workspace::new();
        workspace.seed();
        let (path, message) = if edited_old {
            (OLD, "modified owned file")
        } else {
            (NEW, "conflicting unowned file")
        };
        fs::write(workspace.0.join(path), b"local edits\n").unwrap();
        let before = workspace.tree();
        for check in [true, false] {
            assert!(workspace.upgrade(check).unwrap_err().0.contains(message));
            assert_eq!(workspace.tree(), before);
        }
    }
}

#[test]
fn retired_upgrade_allows_exact_byte_adoption_of_new_output() {
    let workspace = Workspace::new();
    workspace.seed();
    fs::write(workspace.0.join(NEW), BYTES).unwrap();
    workspace.upgrade(false).unwrap();
    assert!(!workspace.0.join(OLD).exists());
    assert_eq!(fs::read(workspace.0.join(NEW)).unwrap(), BYTES);
    assert!(workspace.upgrade(true).unwrap().is_clean());
}

#[test]
fn upgrade_without_a_retirement_declaration_still_rejects_the_old_record() {
    let workspace = Workspace::new();
    workspace.seed();
    let before = workspace.tree();
    for check in [true, false] {
        let error = workspace.sync(NEW, "N+1", &[], check).unwrap_err();
        assert!(error.0.contains("built-in inventory"));
        assert_eq!(workspace.tree(), before);
    }
}

#[test]
fn agent_retirement_declaration_requires_its_exact_former_owner() {
    let module = crate::agent_catalog::AgentModuleDefinition {
        retired_paths: &[OLD],
        ..agent_modules()[0]
    };
    let owner = module.module.name();
    let inventory = OwnershipInventory::from_modules(&[], &[module]).unwrap();
    let mut record = OwnershipRecord {
        format_version: 1,
        acme_version: "N".to_owned(),
        entries: vec![OwnedFile {
            module: owner.to_owned(),
            path: OLD.to_owned(),
            sha256: hash(BYTES),
        }],
        settings: None,
    };
    assert!(
        inventory
            .read_record(Some(&serde_json::to_vec(&record).unwrap()))
            .is_ok()
    );
    record.entries[0].module = OWNER.to_owned();
    assert!(
        inventory
            .read_record(Some(&serde_json::to_vec(&record).unwrap()))
            .is_err()
    );
}

#[test]
fn unknown_wrong_owner_duplicate_and_unsafe_records_still_fail_without_writes() {
    for (owner, path) in [
        ("other", OLD),
        (OWNER, "outputs/unknown"),
        (OWNER, "../fileA"),
        (OWNER, "/fileA"),
        (OWNER, "outputs/../fileA"),
        (OWNER, "outputs\\fileA"),
        (OWNER, "outputs/.git/config"),
        (OWNER, "outputs/FILEA"),
        (OWNER, OLD),
    ] {
        let workspace = Workspace::new();
        workspace.seed();
        let mut record = workspace.record();
        record.entries[0].module = owner.to_owned();
        record.entries[0].path = path.to_owned();
        if owner == OWNER && path == OLD {
            record.entries.push(OwnedFile {
                module: owner.to_owned(),
                path: path.to_owned(),
                sha256: hash(BYTES),
            });
        }
        workspace.write_record(&record);
        let before = workspace.tree();
        for check in [true, false] {
            assert!(workspace.upgrade(check).is_err());
            assert_eq!(workspace.tree(), before);
        }
    }
}

#[test]
fn retired_declarations_reject_unsafe_and_conflicting_claims() {
    for path in [
        "",
        "../old",
        "/old",
        "a\\b",
        ".git/config",
        "a//b",
        "a/./b",
        "a:b",
        "a\nb",
        RECORD,
        "factory",
        NEW,
        "outputs/FILEB",
        "outputs",
        "outputs/fileB/child",
    ] {
        assert!(
            OwnershipInventory::new(
                vec![(NEW.to_owned(), OWNER.to_owned())],
                vec![(path.to_owned(), OWNER.to_owned())],
            )
            .is_err(),
            "{path:?}"
        );
    }
    for owner in [OWNER, "other"] {
        assert!(
            OwnershipInventory::new(
                vec![],
                vec![
                    (OLD.to_owned(), OWNER.to_owned()),
                    (OLD.to_owned(), owner.to_owned()),
                ],
            )
            .is_err()
        );
    }
}

#[test]
fn retired_path_cannot_be_used_as_a_planned_output() {
    let workspace = Workspace::new();
    let inventory =
        OwnershipInventory::new(vec![], vec![(OLD.to_owned(), OWNER.to_owned())]).unwrap();
    for check in [true, false] {
        let result = synchronize_with_inventory(
            &workspace.0,
            check,
            BTreeMap::new(),
            BytePlan {
                acme_version: "N+1",
                outputs: vec![super::super::ByteOutput {
                    module: OWNER.to_owned(),
                    path: OLD,
                    contents: BYTES.to_vec(),
                }],
            },
            &inventory,
            None,
        );
        assert!(result.unwrap_err().0.contains("current inventory"));
        assert!(!workspace.0.join(OLD).exists());
        assert!(!workspace.0.join(RECORD).exists());
    }
}

#[test]
fn retired_ci_and_dist_records_still_require_manual_handoff_even_when_missing() {
    let mut config = FactoryConfig::from_toml(include_str!(
        "../../../tests/fixtures/factory-no-release.toml"
    ))
    .unwrap();
    config.modules.ci.management = CiManagement::Existing;
    config.modules.release.enabled = true;
    config.modules.release.dist_config = Some(crate::config::ReleaseDistConfig::Existing);
    for (owner, path) in [
        ("ci", OLD),
        ("github-release-execution", "dist-workspace.toml"),
    ] {
        for missing in [false, true] {
            let workspace = Workspace::new();
            workspace.seed();
            let mut record = workspace.record();
            record.entries[0].module = owner.to_owned();
            record.entries[0].path = path.to_owned();
            workspace.write_record(&record);
            fs::remove_file(workspace.0.join(OLD)).unwrap();
            if !missing {
                fs::write(workspace.0.join(path), BYTES).unwrap();
            }
            let inventory =
                OwnershipInventory::new(vec![], vec![(path.to_owned(), owner.to_owned())]).unwrap();
            let before = workspace.tree();
            let result = if owner == "ci" {
                reject_existing_ci_handoff(&config, &workspace.0, &inventory)
            } else {
                reject_existing_release_dist_handoff(&config, &workspace.0, &inventory)
            };
            assert!(result.unwrap_err().0.contains("manually"));
            assert_eq!(workspace.tree(), before);
        }
    }
}

#[test]
fn retirement_declarations_do_not_enter_render_plans() {
    let mut config = FactoryConfig::from_toml(include_str!(
        "../../../tests/fixtures/factory-no-release.toml"
    ))
    .unwrap();
    config.toolchain.acme.target_version = env!("CARGO_PKG_VERSION").to_owned();
    let original = build_render_plan(&config).unwrap();
    let mut catalog = builtin_modules().to_vec();
    catalog[0].retired_paths = &[OLD];
    assert_eq!(
        super::super::build_render_plan_with_catalog(&config, &catalog).unwrap(),
        original
    );
}

#[cfg(unix)]
#[test]
fn retired_symlink_and_non_regular_targets_fail_without_writes() {
    for target in ["file", "ancestor", "directory"] {
        let workspace = Workspace::new();
        workspace.seed();
        let record = fs::read(workspace.0.join(RECORD)).unwrap();
        let before = fs::read(workspace.0.join(OLD)).unwrap();
        if target == "ancestor" {
            fs::rename(workspace.0.join("outputs"), workspace.0.join("original")).unwrap();
            std::os::unix::fs::symlink("original", workspace.0.join("outputs")).unwrap();
        } else {
            fs::remove_file(workspace.0.join(OLD)).unwrap();
            if target == "file" {
                std::os::unix::fs::symlink("../unrelated", workspace.0.join(OLD)).unwrap();
            } else {
                fs::create_dir(workspace.0.join(OLD)).unwrap();
            }
        }
        for check in [true, false] {
            let error = workspace.upgrade(check).unwrap_err().0;
            assert!(error.contains("symlink") || error.contains("not a regular file"));
            assert_eq!(fs::read(workspace.0.join(RECORD)).unwrap(), record);
            assert!(!workspace.0.join(NEW).exists());
            assert_eq!(fs::read(workspace.0.join("unrelated")).unwrap(), b"keep\n");
            if target == "ancestor" {
                assert_eq!(
                    fs::read(workspace.0.join("original/fileA")).unwrap(),
                    before
                );
            }
        }
    }
}

#[test]
fn builtin_catalog_claims_are_valid() {
    let inventory = OwnershipInventory::builtin().unwrap();
    assert!(!inventory.current.is_empty());
}

#[test]
#[allow(clippy::too_many_lines)]
fn ownership_records_read_format_one_and_validate_format_two_setting_claims() {
    let inventory = OwnershipInventory::builtin().unwrap();
    let legacy = serde_json::json!({
        "format_version": 1,
        "acme_version": "N",
        "entries": []
    });
    let old = inventory
        .read_record(Some(&serde_json::to_vec(&legacy).unwrap()))
        .unwrap();
    assert!(old.entries.is_empty());
    assert!(old.settings.is_empty());

    let setting = serde_json::json!({
        "module": "release_intent",
        "path": "mise.toml",
        "key": ["tools", "changie"],
        "form": "string",
        "last_value": "1.27.0"
    });
    let format_two = serde_json::json!({
        "format_version": 2,
        "acme_version": "N",
        "entries": [],
        "settings": [setting]
    });
    let current = inventory
        .read_record(Some(&serde_json::to_vec(&format_two).unwrap()))
        .unwrap();
    assert_eq!(current.settings.len(), 1);
    assert_eq!(current.settings[0].path, "mise.toml");

    for (record, message) in [
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": []
            }),
            "requires setting claims",
        ),
        (
            serde_json::json!({
                "format_version": 1,
                "acme_version": "N",
                "entries": [],
                "settings": [setting]
            }),
            "must not contain setting claims",
        ),
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": [],
                "settings": [{
                    "module": "other",
                    "path": "mise.toml",
                    "key": ["tools", "changie"],
                    "form": "string",
                    "last_value": "1.27.0"
                }]
            }),
            "unsupported setting ownership claim",
        ),
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": [],
                "settings": [{
                    "module": "release_intent",
                    "path": ".mise.toml",
                    "key": ["tools", "changie", "version"],
                    "form": "table",
                    "last_value": "1.27.0"
                }]
            }),
            "unsupported setting ownership claim",
        ),
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": [],
                "settings": [{
                    "module": "release_intent",
                    "path": "mise.toml",
                    "key": ["tools", "changie"],
                    "form": "future",
                    "last_value": "1.27.0"
                }]
            }),
            "malformed ownership record",
        ),
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": [],
                "settings": [{
                    "module": "release_intent",
                    "path": "mise.toml",
                    "key": ["tools", "changie"],
                    "form": "string",
                    "last_value": "latest"
                }]
            }),
            "unsupported setting ownership claim",
        ),
        (
            serde_json::json!({
                "format_version": 2,
                "acme_version": "N",
                "entries": [],
                "settings": [setting, setting]
            }),
            "duplicate or overlapping setting ownership claims",
        ),
    ] {
        let error = inventory
            .read_record(Some(&serde_json::to_vec(&record).unwrap()))
            .unwrap_err()
            .0;
        assert!(error.contains(message), "{error}");
    }

    let whole_file_inventory = OwnershipInventory::new(
        vec![("mise.toml".to_owned(), "release_intent".to_owned())],
        vec![],
    )
    .unwrap();
    let overlapping = serde_json::json!({
        "format_version": 2,
        "acme_version": "N",
        "entries": [{
            "module": "release_intent",
            "path": "mise.toml",
            "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
        }],
        "settings": [setting]
    });
    assert!(
        whole_file_inventory
            .read_record(Some(&serde_json::to_vec(&overlapping).unwrap()))
            .unwrap_err()
            .0
            .contains("overlap")
    );
}
