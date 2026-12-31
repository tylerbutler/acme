use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/compiled_fixture.rs"]
pub mod compiled_fixture;

#[path = "support/shared_config.rs"]
pub mod shared_config;

#[path = "support/config_document.rs"]
mod config_document;
#[path = "support/native_project.rs"]
mod native_project;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const RECORD: &str = "factory/managed-files.json";
const CI: &str = ".github/workflows/ci.yml";
const LABELS: &str = ".github/labels.yml";
const TRACKING: &str = ".github/ISSUE_TEMPLATE/tracking.yml";

struct Workspace(PathBuf, compiled_fixture::ReviewFixture);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        native_project::rust_cli(&path);
        fs::write(path.join("AGENTS.md"), "Human-owned instructions.\n").unwrap();
        fs::write(
            path.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        fs::create_dir(path.join("factory")).unwrap();
        let mut config: toml::Value = toml::from_str(FACTORY).unwrap();
        config["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
        fs::write(
            path.join("factory/factory.toml"),
            toml::to_string(&config).unwrap(),
        )
        .unwrap();
        Self(path, compiled_fixture::ReviewFixture::new())
    }

    fn run(&self, args: &[&str]) -> Output {
        let config_path = args
            .windows(2)
            .find(|pair| pair[0] == "--config")
            .map_or_else(
                || Path::new("factory/factory.toml"),
                |pair| Path::new(pair[1]),
            );
        let review = self.1.refresh(&self.0, config_path);
        let mut command = Command::new(env!("CARGO_BIN_EXE_acme"));
        command
            .current_dir(&self.0)
            .args(args)
            .env("PATH", self.0.join("no-programs"));
        if let Some(review) = review {
            command.arg("--compiled-inputs").arg(review);
        }
        command.output().unwrap()
    }

    fn sync(&self) {
        succeeds(&self.run(&["sync"]));
    }

    fn change(&self, change: impl FnOnce(&mut toml::Value)) {
        let mut config: toml::Value =
            toml::from_str(&fs::read_to_string(self.0.join("factory/factory.toml")).unwrap())
                .unwrap();
        change(&mut config["acme"]);
        fs::write(
            self.0.join("factory/factory.toml"),
            toml::to_string(&config).unwrap(),
        )
        .unwrap();
    }

    fn record(&self) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(RECORD)).unwrap()).unwrap()
    }

    fn write_record(&self, record: &Value) {
        fs::write(self.0.join(RECORD), serde_json::to_vec(record).unwrap()).unwrap();
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn succeeds(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fails(output: &Output, message: &str) {
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Remove the notes for clean settings from the command output.
fn file_changes(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout)
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("current: "))
        .collect()
}

fn disable_intake(config: &mut toml::Value) {
    for module in ["intake", "build_cloud"] {
        config["modules"][module]["enabled"] = false.into();
    }
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if fs::symlink_metadata(&path).unwrap().is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

#[test]
fn factory_resources_upgrade_only_their_named_legacy_owners() {
    let workspace = Workspace::new();
    workspace.sync();
    let mut record = workspace.record();
    for (path, owner) in [
        (LABELS, "labels"),
        (".github/ISSUE_TEMPLATE/config.yml", "factory"),
    ] {
        record["entries"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["path"] == path)
            .unwrap()["module"] = owner.into();
    }
    workspace.write_record(&record);
    workspace
        .change(|config| config["modules"]["issue_forms"]["blank_issues_enabled"] = true.into());
    fs::write(workspace.0.join("unrelated"), "keep\n").unwrap();
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync", "--check"]), "drift");
    assert_eq!(tree(&workspace.0), before);
    workspace.sync();
    for path in [LABELS, ".github/ISSUE_TEMPLATE/config.yml"] {
        assert_eq!(
            workspace.record()["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["path"] == path)
                .unwrap()["module"],
            if path == LABELS {
                "factory"
            } else {
                "issue-forms"
            }
        );
    }
    assert_eq!(
        fs::read_to_string(workspace.0.join(".github/ISSUE_TEMPLATE/config.yml")).unwrap(),
        "blank_issues_enabled: true\n"
    );
    assert_eq!(
        fs::read_to_string(workspace.0.join("unrelated")).unwrap(),
        "keep\n"
    );
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn legacy_resource_ownership_never_bypasses_hash_or_owner_checks() {
    for (path, owner) in [
        (LABELS, "labels"),
        (".github/ISSUE_TEMPLATE/config.yml", "factory"),
    ] {
        for forged in [false, true] {
            let workspace = Workspace::new();
            workspace.sync();
            let mut record = workspace.record();
            record["entries"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|entry| entry["path"] == path)
                .unwrap()["module"] = if forged { "ci" } else { owner }.into();
            workspace.write_record(&record);
            if !forged {
                fs::write(workspace.0.join(path), "edited locally\n").unwrap();
            }
            let before = tree(&workspace.0);
            for args in [&["sync"][..], &["sync", "--check"][..]] {
                fails(
                    &workspace.run(args),
                    if forged {
                        "outside module"
                    } else {
                        "modified owned file"
                    },
                );
                assert_eq!(tree(&workspace.0), before);
            }
        }
    }
}

#[test]
fn removing_chooser_policy_preserves_forms_and_shared_labels() {
    let workspace = Workspace::new();
    workspace.sync();
    let form = fs::read(workspace.0.join(TRACKING)).unwrap();
    workspace.change(|config| {
        config["modules"]["issue_forms"]
            .as_table_mut()
            .unwrap()
            .remove("blank_issues_enabled");
    });
    workspace.sync();
    assert!(
        !workspace
            .0
            .join(".github/ISSUE_TEMPLATE/config.yml")
            .exists()
    );
    assert_eq!(fs::read(workspace.0.join(TRACKING)).unwrap(), form);
    let labels: Value =
        serde_json::from_slice(&fs::read(workspace.0.join(LABELS)).unwrap()).unwrap();
    assert!(
        labels
            .as_array()
            .unwrap()
            .iter()
            .any(|label| label["name"] == "tracking")
    );
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn check_lists_creates_without_creating_files_or_directories() {
    let workspace = Workspace::new();
    let before = tree(&workspace.0);
    let output = workspace.run(&["sync", "--check"]);
    fails(&output, "drift");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("create {CI}")));
    assert!(stdout.contains(RECORD));
    assert_eq!(tree(&workspace.0), before);
    assert!(!workspace.0.join(".github").exists());
}

#[test]
fn sync_creates_sorted_hashed_inventory_and_second_sync_is_a_noop() {
    let workspace = Workspace::new();
    workspace.sync();
    let record = workspace.record();
    assert_eq!(record["format_version"], 2);
    assert_eq!(record["acme_version"], env!("CARGO_PKG_VERSION"));
    let settings = record["settings"].as_array().unwrap();
    assert_eq!(settings.len(), 2);
    assert_eq!(settings[0]["owner"], "toolchain");
    assert_eq!(settings[0]["setting"], "actionlint");
    assert_eq!(settings[0]["key"], json!(["tools", "actionlint"]));
    assert_eq!(settings[0]["last_value"], "1.7.12");
    assert_eq!(settings[1]["setting"], "gh-aw");
    assert_eq!(settings[1]["key"], json!(["tools", "github:github/gh-aw"]));
    assert_eq!(settings[1]["last_value"], "1.4.8");
    let all_entries = record["entries"].as_array().unwrap();
    assert_eq!(all_entries.len(), 14);
    let entries: Vec<_> = all_entries
        .iter()
        .filter(|entry| !matches!(entry["module"].as_str(), Some("intake" | "build_cloud")))
        .collect();
    assert_eq!(entries.len(), 9);
    let paths: Vec<_> = entries
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    assert!(paths.windows(2).all(|pair| pair[0] < pair[1]));
    for entry in entries {
        let bytes = fs::read(workspace.0.join(entry["path"].as_str().unwrap())).unwrap();
        assert_eq!(entry["sha256"], hex::encode(Sha256::digest(bytes)));
    }
    let before = tree(&workspace.0);
    succeeds(&workspace.run(&["sync", "--check"]));
    workspace.sync();
    assert_eq!(tree(&workspace.0), before);
}

#[test]
fn configured_ruleset_is_owned_and_check_mode_reports_drift_without_writes() {
    let workspace = Workspace::new();
    workspace.sync();
    workspace.change(|config| {
        config.as_table_mut().unwrap().insert(
            "github".into(),
            toml::Value::try_from(serde_json::json!({
                "ruleset": {"name": "protected-main"}
            }))
            .unwrap(),
        );
    });
    let before = tree(&workspace.0);

    let check = workspace.run(&["sync", "--check"]);
    fails(&check, "drift");
    assert_eq!(tree(&workspace.0), before, "check mode must not write");

    succeeds(&workspace.run(&["sync"]));
    let ruleset: Value =
        serde_json::from_slice(&fs::read(workspace.0.join(".github/rulesets/main.json")).unwrap())
            .unwrap();
    assert_eq!(ruleset["name"], "protected-main");
    assert!(
        workspace.record()["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == ".github/rulesets/main.json")
    );
}

#[test]
fn rejected_version_pins_block_sync_and_check_without_writes() {
    for owned in [false, true] {
        let workspace = Workspace::new();
        if owned {
            workspace.sync();
        }
        for pin in [
            "0.0.1", "0.1.0", "HEAD", "latest", "^0.1.0", "v0.1.0", "0.1.0 ",
        ] {
            workspace.change(|config| {
                config["version"] = pin.into();
                config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into();
            });
            let before = tree(&workspace.0);
            for args in [&["sync"][..], &["sync", "--check"][..]] {
                fails(&workspace.run(args), "acme.version");
                assert_eq!(tree(&workspace.0), before);
                assert_eq!(workspace.0.join(".github").exists(), owned);
            }
        }
    }
}

#[test]
fn controlled_version_upgrade_syncs_then_repeats_without_changes() {
    for output_changed in [false, true] {
        let workspace = Workspace::new();
        workspace.sync();
        let mut old_bytes = fs::read_to_string(workspace.0.join(RECORD))
            .unwrap()
            .replace(
                &format!("\"acme_version\": \"{}\"", env!("CARGO_PKG_VERSION")),
                "\"acme_version\": \"0.0.1\"",
            );
        if output_changed {
            let old_ci = fs::read_to_string(workspace.0.join(CI))
                .unwrap()
                .replace("name: Check formatting", "name: Legacy formatting");
            fs::write(workspace.0.join(CI), &old_ci).unwrap();
            let old_record = workspace.record();
            let entry = old_record["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["path"] == CI)
                .unwrap();
            old_bytes = old_bytes.replace(
                entry["sha256"].as_str().unwrap(),
                &hex::encode(Sha256::digest(old_ci.as_bytes())),
            );
        }
        fs::write(workspace.0.join(RECORD), &old_bytes).unwrap();
        workspace.change(|config| {
            config["version"] = "0.0.1".into();
            if output_changed {
                config["modules"]["ci"]["steps"][0]["name"] = "Legacy formatting".into();
            }
        });
        let old_tree = tree(&workspace.0);
        fails(&workspace.run(&["sync"]), "acme.version");
        assert_eq!(tree(&workspace.0), old_tree);

        workspace.change(|config| {
            config["version"] = env!("CARGO_PKG_VERSION").into();
            config["modules"]["ci"]["steps"][0]["name"] = "Check formatting".into();
        });
        let before = tree(&workspace.0);
        let check = workspace.run(&["sync", "--check"]);
        fails(&check, "drift");
        let mut expected = String::new();
        if output_changed {
            writeln!(expected, "update {CI}").unwrap();
        }
        writeln!(expected, "update {RECORD}").unwrap();
        assert_eq!(file_changes(&check.stdout), expected);
        assert!(String::from_utf8_lossy(&check.stdout).contains("current: toolchain mise.toml:[\"tools\", \"actionlint\"] mode=managed recorded=\"1.7.12\" current=\"1.7.12\" configured=\"1.7.12\" marker_changed=false record_changed=false"));
        assert_eq!(tree(&workspace.0), before);

        workspace.sync();
        assert_eq!(
            workspace.record()["acme_version"],
            env!("CARGO_PKG_VERSION")
        );
        if !output_changed {
            let expected_record = old_bytes.replace(
                "\"acme_version\": \"0.0.1\"",
                &format!("\"acme_version\": \"{}\"", env!("CARGO_PKG_VERSION")),
            );
            let mut expected_tree = before;
            expected_tree.insert(RECORD.into(), expected_record.into_bytes());
            assert_eq!(tree(&workspace.0), expected_tree);
        }
        let upgraded = tree(&workspace.0);
        let second = workspace.run(&["sync"]);
        succeeds(&second);
        assert_eq!(second.stdout, b"Sync is clean.\n");
        succeeds(&workspace.run(&["sync", "--check"]));
        assert_eq!(tree(&workspace.0), upgraded);
    }
}

#[test]
fn tracking_adoption_requires_exact_bytes_before_any_writes() {
    let expected = include_bytes!("fixtures/source-v2/.github/ISSUE_TEMPLATE/tracking.yml");
    for matches in [true, false] {
        let workspace = Workspace::new();
        let path = workspace.0.join(TRACKING);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut bytes = expected.to_vec();
        if !matches {
            bytes.push(b'\n');
        }
        fs::write(&path, &bytes).unwrap();
        let before = tree(&workspace.0);
        let check = workspace.run(&["sync", "--check"]);
        fails(&check, if matches { "drift" } else { "unowned" });
        assert_eq!(tree(&workspace.0), before);
        if matches {
            workspace.sync();
            assert_eq!(fs::read(path).unwrap(), expected);
            assert!(
                workspace.record()["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| entry["path"] == TRACKING && entry["module"] == "issue-forms")
            );
            succeeds(&workspace.run(&["sync", "--check"]));
        } else {
            fails(&workspace.run(&["sync"]), "unowned");
            assert_eq!(tree(&workspace.0), before);
        }
    }
}

#[test]
fn previous_owned_forms_update_only_when_recorded_bytes_are_unchanged() {
    let forms = [
        (
            ".github/ISSUE_TEMPLATE/bug.yml",
            include_str!("fixtures/source-v2/.github/ISSUE_TEMPLATE/bug.yml"),
            "Report one bug with a reproducible case. Use Tracking issue to coordinate multiple tasks.",
            "Report incorrect behavior with a reproducible case.",
        ),
        (
            ".github/ISSUE_TEMPLATE/idea.yml",
            include_str!("fixtures/source-v2/.github/ISSUE_TEMPLATE/idea.yml"),
            "Propose one change before writing a spec. Use Tracking issue to coordinate multiple tasks.",
            "Propose a change before writing a spec.",
        ),
        (
            ".github/ISSUE_TEMPLATE/spec-request.yml",
            include_str!("fixtures/source-v2/.github/ISSUE_TEMPLATE/spec-request.yml"),
            "Define one task for a human-approved spec. Use Tracking issue to coordinate multiple tasks.",
            "Define a bounded task for a human-approved spec.",
        ),
    ];
    for modified in [false, true] {
        let workspace = Workspace::new();
        workspace.sync();
        let mut record = workspace.record();
        record["acme_version"] = "0.0.1".into();
        record["entries"]
            .as_array_mut()
            .unwrap()
            .retain(|entry| entry["path"] != TRACKING);
        for (path, current, new_description, old_description) in forms {
            let previous = current
                .replace(new_description, old_description)
                .replace(", task]", "]");
            assert_ne!(previous, current);
            fs::write(workspace.0.join(path), &previous).unwrap();
            let entry = record["entries"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|entry| entry["path"] == path)
                .unwrap();
            entry["sha256"] = hex::encode(Sha256::digest(previous.as_bytes())).into();
        }
        workspace.write_record(&record);
        if modified {
            fs::write(workspace.0.join(forms[2].0), "human edit").unwrap();
        }
        let before = tree(&workspace.0);
        let check = workspace.run(&["sync", "--check"]);
        fails(&check, if modified { "modified owned" } else { "drift" });
        assert_eq!(tree(&workspace.0), before);
        if modified {
            fails(&workspace.run(&["sync"]), "modified owned");
            assert_eq!(tree(&workspace.0), before);
        } else {
            let stdout = String::from_utf8_lossy(&check.stdout);
            for (path, _, _, _) in forms {
                assert!(stdout.contains(&format!("update {path}")), "{stdout}");
            }
            assert!(!stdout.contains(&format!("create {TRACKING}")));
            workspace.sync();
            for (path, current, _, _) in forms {
                assert_eq!(
                    fs::read(workspace.0.join(path)).unwrap(),
                    current.as_bytes()
                );
            }
            succeeds(&workspace.run(&["sync", "--check"]));
        }
    }
}

#[test]
fn tracking_removal_requires_ownership_and_unmodified_bytes() {
    for (owned, modified) in [(true, false), (true, true), (false, false)] {
        let workspace = Workspace::new();
        workspace.sync();
        let custom = workspace.0.join(".github/ISSUE_TEMPLATE/custom.yml");
        fs::write(&custom, "custom form").unwrap();
        if !owned {
            let mut record = workspace.record();
            record["entries"]
                .as_array_mut()
                .unwrap()
                .retain(|entry| entry["path"] != TRACKING);
            workspace.write_record(&record);
        }
        if modified {
            fs::write(workspace.0.join(TRACKING), "human edit").unwrap();
        }
        workspace.change(disable_intake);
        workspace.change(|config| config["modules"]["issue_forms"]["enabled"] = false.into());
        workspace.change(|config| {
            config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into();
        });
        let before = tree(&workspace.0);
        let check = workspace.run(&["sync", "--check"]);
        fails(&check, if modified { "modified owned" } else { "drift" });
        assert_eq!(tree(&workspace.0), before);
        if modified {
            fails(&workspace.run(&["sync"]), "modified owned");
            assert_eq!(tree(&workspace.0), before);
        } else {
            workspace.sync();
            assert_eq!(workspace.0.join(TRACKING).exists(), !owned);
            assert_eq!(fs::read_to_string(custom).unwrap(), "custom form");
            succeeds(&workspace.run(&["sync", "--check"]));
        }
    }
}

#[test]
fn matching_hand_built_files_are_adopted_but_check_does_not_adopt() {
    let workspace = Workspace::new();
    let config = acme::FactoryConfig::load(workspace.0.join("factory/factory.toml")).unwrap();
    let rendered = workspace.0.join("rendered");
    let review = workspace
        .1
        .refresh(&workspace.0, Path::new("factory/factory.toml"))
        .unwrap();
    acme::render::render_to_directory_with_compiled_inputs(
        &config,
        &workspace.0,
        &rendered,
        Some(&review),
    )
    .unwrap();
    fs::rename(rendered.join(".github"), workspace.0.join(".github")).unwrap();
    fs::rename(rendered.join("scripts"), workspace.0.join("scripts")).unwrap();
    fs::remove_dir(rendered).unwrap();
    let before = tree(&workspace.0);
    let output = workspace.run(&["sync", "--check"]);
    fails(&output, "drift");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("create .github"));
    assert_eq!(tree(&workspace.0), before);
    workspace.sync();
    assert!(workspace.0.join(RECORD).is_file());
    for (path, bytes) in before {
        assert_eq!(fs::read(workspace.0.join(path)).unwrap(), bytes);
    }
}

#[test]
fn owned_updates_and_missing_outputs_are_checked_then_applied() {
    let workspace = Workspace::new();
    workspace.sync();
    fs::remove_file(workspace.0.join(LABELS)).unwrap();
    workspace.change(|config| {
        config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into();
    });
    let before = tree(&workspace.0);
    let output = workspace.run(&["sync", "--check"]);
    fails(&output, "drift");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("create {LABELS}")));
    assert!(stdout.contains(&format!("update {CI}")));
    let changes: Vec<_> = stdout
        .lines()
        .filter(|line| !line.contains(RECORD))
        .collect();
    assert!(
        changes
            .windows(2)
            .all(|pair| pair[0].split_once(' ').unwrap().1 < pair[1].split_once(' ').unwrap().1)
    );
    assert_eq!(tree(&workspace.0), before);
    workspace.sync();
    assert!(
        fs::read_to_string(workspace.0.join(CI))
            .unwrap()
            .contains("Changed step")
    );
    assert!(workspace.0.join(LABELS).is_file());
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn disabling_intake_preserves_independent_forms_and_shared_labels() {
    let workspace = Workspace::new();
    workspace.sync();
    let unrelated = workspace.0.join(".github/ISSUE_TEMPLATE/custom.yml");
    fs::write(&unrelated, "keep").unwrap();
    // Keep an explicitly unowned source, as before agent workflow adoption.
    let mut record = workspace.record();
    record["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry["path"] != ".github/workflows/intake.md");
    workspace.write_record(&record);
    fs::write(workspace.0.join(".github/workflows/intake.md"), "keep").unwrap();
    workspace.change(disable_intake);
    let before = tree(&workspace.0);
    let output = workspace.run(&["sync", "--check"]);
    fails(&output, "drift");
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("remove .github/workflows/intake.lock.yml")
    );
    assert_eq!(tree(&workspace.0), before);
    workspace.sync();
    assert!(workspace.0.join(LABELS).is_file());
    assert!(workspace.0.join(".github/ISSUE_TEMPLATE/bug.yml").is_file());
    assert!(workspace.0.join(TRACKING).is_file());
    assert!(workspace.0.join(".github/ISSUE_TEMPLATE").is_dir());
    assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
    assert_eq!(
        fs::read_to_string(workspace.0.join(".github/workflows/intake.md")).unwrap(),
        "keep"
    );
    assert!(
        workspace.record()["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["module"] != "intake" && entry["module"] != "build-cloud")
    );
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn conflict_late_in_plan_leaves_earlier_outputs_unchanged() {
    let workspace = Workspace::new();
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), "hand edit").unwrap();
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync"]), "unowned");
    assert_eq!(tree(&workspace.0), before);
    assert!(!workspace.0.join(".github/ISSUE_TEMPLATE").exists());
}

#[test]
fn modified_owned_outputs_block_updates_and_removals_before_any_writes() {
    for disabled in [false, true] {
        let workspace = Workspace::new();
        workspace.sync();
        fs::write(workspace.0.join(LABELS), "human edit").unwrap();
        workspace.change(|config| {
            if disabled {
                disable_intake(config);
            }
            config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into();
        });
        let before = tree(&workspace.0);
        fails(&workspace.run(&["sync"]), "modified owned");
        assert_eq!(tree(&workspace.0), before);
    }
}

#[test]
fn record_only_drift_including_generator_version_requires_sync() {
    let workspace = Workspace::new();
    workspace.sync();
    let canonical = fs::read(workspace.0.join(RECORD)).unwrap();
    for modified in [
        String::from_utf8(canonical.clone()).unwrap().replace(
            &format!("\"acme_version\": \"{}\"", env!("CARGO_PKG_VERSION")),
            "\"acme_version\": \"0.0.1\"",
        ),
        serde_json::to_string(&workspace.record()).unwrap(),
    ] {
        fs::write(workspace.0.join(RECORD), modified).unwrap();
        let before = tree(&workspace.0);
        let output = workspace.run(&["sync", "--check"]);
        fails(&output, "drift");
        assert_eq!(file_changes(&output.stdout), format!("update {RECORD}\n"));
        assert!(String::from_utf8_lossy(&output.stdout).contains("current: toolchain mise.toml:[\"tools\", \"actionlint\"] mode=managed recorded=\"1.7.12\" current=\"1.7.12\" configured=\"1.7.12\" marker_changed=false record_changed=false"));
        assert_eq!(tree(&workspace.0), before);
        workspace.sync();
        assert_eq!(fs::read(workspace.0.join(RECORD)).unwrap(), canonical);
    }
}

#[test]
fn malformed_forged_and_unsupported_records_are_rejected_without_writes() {
    let workspace = Workspace::new();
    workspace.sync();
    let original = workspace.record();
    let mut records = vec![
        json!({}),
        json!({"format_version": 2, "acme_version": "0.1.0", "entries": []}),
        json!({"format_version": 1, "acme_version": "", "entries": []}),
        json!({"format_version": 1, "acme_version": null, "entries": []}),
    ];
    for (field, value) in [
        ("module", json!("unknown")),
        ("module", json!("ci")),
        ("path", json!("AGENTS.md")),
        ("path", json!("../outside")),
        ("path", json!("/tmp/outside")),
        ("path", json!(".github/../outside")),
        ("path", json!(".github\\labels.yml")),
        ("path", json!(".github/workflows/intake.md")),
        ("sha256", json!("bad")),
        ("sha256", json!("A".repeat(64))),
        ("sha256", json!("0".repeat(64))),
        ("extra", json!(true)),
    ] {
        let mut record = original.clone();
        record["entries"][0][field] = value;
        records.push(record);
    }
    let mut duplicate = original.clone();
    duplicate["entries"]
        .as_array_mut()
        .unwrap()
        .push(original["entries"][0].clone());
    records.push(duplicate);
    let mut unknown_field = original;
    unknown_field["extra"] = true.into();
    records.push(unknown_field);
    for record in records {
        workspace.write_record(&record);
        let before = tree(&workspace.0);
        assert!(!workspace.run(&["sync"]).status.success(), "{record}");
        assert_eq!(tree(&workspace.0), before);
    }
    for malformed in [
        "{",
        r#"{"format_version":1,"format_version":1,"acme_version":"0.1.0","entries":[]}"#,
    ] {
        fs::write(workspace.0.join(RECORD), malformed).unwrap();
        let before = tree(&workspace.0);
        assert!(!workspace.run(&["sync"]).status.success());
        assert_eq!(tree(&workspace.0), before);
    }
}

#[test]
fn forged_disabled_owner_cannot_delete_arbitrary_files() {
    let workspace = Workspace::new();
    workspace.sync();
    fs::write(workspace.0.join("AGENTS.md"), "keep").unwrap();
    workspace.change(disable_intake);
    let mut record = workspace.record();
    record["entries"][0] = json!({
        "module": "issue-forms", "path": "AGENTS.md",
        "sha256": hex::encode(Sha256::digest(b"keep"))
    });
    workspace.write_record(&record);
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync"]), "inventory");
    assert_eq!(tree(&workspace.0), before);
}

#[test]
fn explicit_config_is_used_and_invalid_arguments_do_not_write() {
    let workspace = Workspace::new();
    fs::rename(
        workspace.0.join("factory/factory.toml"),
        workspace.0.join("approved.toml"),
    )
    .unwrap();
    for args in [
        vec!["sync", "--config"],
        vec!["sync", "--config", "--check"],
        vec!["sync", "--config", ""],
        vec!["sync", "--fix"],
        vec!["sync", "--check", "--check"],
        vec![
            "sync",
            "--config",
            "approved.toml",
            "--config",
            "approved.toml",
        ],
    ] {
        let before = tree(&workspace.0);
        assert!(!workspace.run(&args).status.success());
        assert_eq!(tree(&workspace.0), before);
    }
    let output = workspace.run(&["sync", "--check", "--config", "approved.toml"]);
    fails(&output, "drift");
    succeeds(&workspace.run(&["sync", "--config", "approved.toml"]));
    succeeds(&workspace.run(&["sync", "--config", "approved.toml", "--check"]));
}

#[test]
fn directories_at_output_or_record_paths_block_all_changes() {
    for path in [CI, RECORD] {
        let workspace = Workspace::new();
        fs::create_dir_all(workspace.0.join(path)).unwrap();
        assert!(!workspace.run(&["sync"]).status.success());
        assert!(!workspace.0.join(".github/ISSUE_TEMPLATE").exists());
        assert!(workspace.0.join(path).is_dir());
    }
}

#[cfg(unix)]
#[test]
fn all_symlink_leaves_and_ancestors_including_dangling_links_are_rejected() {
    use std::os::unix::fs::symlink;
    for relative in [RECORD, CI, ".github", ".github/actions", "factory"] {
        for dangling in [false, true] {
            let workspace = Workspace::new();
            let outside = Workspace::new();
            let target = if dangling {
                outside.0.join("absent")
            } else {
                outside.0.join("target")
            };
            if !dangling {
                if matches!(relative, RECORD | CI) {
                    fs::write(&target, "keep").unwrap();
                } else {
                    fs::create_dir(&target).unwrap();
                }
            }
            let path = workspace.0.join(relative);
            if relative == "factory" {
                fs::rename(&path, workspace.0.join("config-source")).unwrap();
            }
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            symlink(&target, &path).unwrap();
            let before = tree(&outside.0);
            let args = if relative == "factory" {
                vec!["sync", "--config", "config-source/factory.toml"]
            } else {
                vec!["sync"]
            };
            fails(&workspace.run(&args), "symlink");
            assert_eq!(tree(&outside.0), before);
            assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
            assert!(!workspace.0.join(".github/ISSUE_TEMPLATE").exists());
        }
    }
}

#[cfg(unix)]
#[test]
fn special_files_are_rejected_without_opening_them() {
    use std::os::unix::net::UnixListener;
    for relative in [CI, RECORD] {
        let workspace = Workspace::new();
        let path = workspace.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let _listener = UnixListener::bind(&path).unwrap();
        fails(&workspace.run(&["sync"]), "regular file");
        assert!(!workspace.0.join(".github/ISSUE_TEMPLATE").exists());
    }
}

#[test]
fn staged_update_does_not_change_other_hard_links() {
    let workspace = Workspace::new();
    workspace.sync();
    let other = workspace.0.join("other");
    fs::hard_link(workspace.0.join(CI), &other).unwrap();
    let original = fs::read(&other).unwrap();
    workspace.change(|config| config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into());
    workspace.sync();
    assert_eq!(fs::read(other).unwrap(), original);
    assert_ne!(fs::read(workspace.0.join(CI)).unwrap(), original);
}

#[test]
fn missing_obsolete_outputs_are_forgotten_without_deleting_unowned_files() {
    let workspace = Workspace::new();
    workspace.sync();
    fs::remove_file(workspace.0.join(TRACKING)).unwrap();
    let mut record = workspace.record();
    record["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry["path"] != ".github/ISSUE_TEMPLATE/bug.yml");
    workspace.write_record(&record);
    workspace.change(disable_intake);
    workspace.change(|config| config["modules"]["issue_forms"]["enabled"] = false.into());
    workspace.sync();
    assert!(workspace.0.join(".github/ISSUE_TEMPLATE/bug.yml").is_file());
    assert!(!workspace.0.join(TRACKING).exists());
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[cfg(unix)]
#[test]
fn read_only_output_directory_reports_partial_application_and_keeps_record() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new();
    workspace.sync();
    let record = fs::read(workspace.0.join(RECORD)).unwrap();
    let ci = fs::read(workspace.0.join(CI)).unwrap();
    fs::remove_file(workspace.0.join(LABELS)).unwrap();
    workspace.change(|config| config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into());
    let directory = workspace.0.join(".github/workflows");
    let permissions = fs::metadata(&directory).unwrap().permissions();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();
    let output = workspace.run(&["sync"]);
    fs::set_permissions(directory, permissions).unwrap();
    fails(&output, "sync I/O failure");
    fails(&output, "after 1 output changes");
    fails(&output, "ownership record was not advanced");
    assert!(workspace.0.join(LABELS).is_file());
    assert_eq!(fs::read(workspace.0.join(CI)).unwrap(), ci);
    assert_eq!(fs::read(workspace.0.join(RECORD)).unwrap(), record);
    assert!(
        !tree(&workspace.0)
            .keys()
            .any(|path| path.to_string_lossy().contains(".acme-sync-"))
    );
}

#[cfg(unix)]
#[test]
fn record_write_failure_leaves_old_bookkeeping_after_successful_outputs() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new();
    workspace.sync();
    let record = fs::read(workspace.0.join(RECORD)).unwrap();
    workspace.change(|config| config["modules"]["ci"]["steps"][0]["name"] = "Changed step".into());
    let directory = workspace.0.join("factory");
    let permissions = fs::metadata(&directory).unwrap().permissions();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();
    let output = workspace.run(&["sync"]);
    fs::set_permissions(directory, permissions).unwrap();
    fails(&output, "after 1 output changes");
    fails(&output, "ownership record was not advanced");
    assert!(
        fs::read_to_string(workspace.0.join(CI))
            .unwrap()
            .contains("Changed step")
    );
    assert_eq!(fs::read(workspace.0.join(RECORD)).unwrap(), record);
}

#[cfg(unix)]
#[test]
fn staged_write_failure_cleans_temporary_file_without_replacing_output() {
    let workspace = Workspace::new();
    workspace.sync();
    let before = tree(&workspace.0);
    workspace.change(|config| {
        config["modules"]["ci"]["steps"][0]["command"] = "x".repeat(8192).into();
    });
    let review = workspace
        .1
        .refresh(&workspace.0, Path::new("factory/factory.toml"))
        .unwrap();
    let output = Command::new("/bin/sh")
        .current_dir(&workspace.0)
        .args([
            "-c",
            "ulimit -f 2; trap '' XFSZ; exec \"$1\" sync --compiled-inputs \"$2\"",
            "sh",
        ])
        .arg(env!("CARGO_BIN_EXE_acme"))
        .arg(review)
        .output()
        .unwrap();
    fails(&output, "sync I/O failure");
    fails(&output, "after 0 output changes");
    assert_eq!(
        fs::read(workspace.0.join(CI)).unwrap(),
        before[&PathBuf::from(CI)]
    );
    assert_eq!(
        fs::read(workspace.0.join(RECORD)).unwrap(),
        before[&PathBuf::from(RECORD)]
    );
    assert!(
        !tree(&workspace.0)
            .keys()
            .any(|path| path.to_string_lossy().contains(".acme-sync-"))
    );
}

#[test]
fn staged_filename_collisions_never_replace_existing_files() {
    let workspace = Workspace::new();
    let parent = workspace.0.join(".github/ISSUE_TEMPLATE");
    fs::create_dir_all(&parent).unwrap();
    let collisions: Vec<_> = (0..128)
        .map(|number| parent.join(format!(".acme-sync-{}-{number}.tmp", std::process::id())))
        .collect();
    for path in &collisions {
        fs::write(path, "keep").unwrap();
    }
    let config = acme::FactoryConfig::load(workspace.0.join("factory/factory.toml")).unwrap();
    let review = workspace
        .1
        .refresh(&workspace.0, Path::new("factory/factory.toml"))
        .unwrap();
    let error = acme::render::sync_repository_with_compiled_inputs(
        &config,
        &workspace.0,
        false,
        Some(&review),
    )
    .unwrap_err();
    assert!(error.to_string().contains("cannot reserve a staged file"));
    assert!(!workspace.0.join(RECORD).exists());
    acme::render::sync_repository_with_compiled_inputs(&config, &workspace.0, false, Some(&review))
        .unwrap();
    for path in collisions {
        assert_eq!(fs::read_to_string(path).unwrap(), "keep");
    }
}

fn copy_dir(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn configure_library(config: &mut toml::Value, management: &str) {
    disable_intake(config);
    config["modules"]["build_cloud"]["enabled"] = false.into();
    let ci = config["modules"]["ci"].as_table_mut().unwrap();
    ci.insert("management".into(), management.into());
    if management == "existing" {
        ci.remove("implementation");
    }
    if management == "generated" {
        ci.remove("checks");
        ci.insert("implementation".into(), "rust".into());
        ci.insert(
            "steps".into(),
            vec![
                config_document::step("Formatting", "cargo fmt --all -- --check"),
                config_document::step(
                    "Clippy",
                    "cargo clippy --locked --all-targets --all-features -- -D warnings",
                ),
                config_document::step("Tests", "cargo test --locked --all-features"),
                config_document::step("Docs", "cargo doc --locked --no-deps --all-features"),
            ]
            .into(),
        );
    } else {
        ci.retain(|key, _| ["enabled", "management"].contains(&key));
        ci.insert(
            "checks".into(),
            toml::Value::Array(["CI / test", "CI / msrv"].map(Into::into).into()),
        );
    }
}

fn library_workspace(management: &str) -> Workspace {
    let workspace = Workspace::new();
    fs::remove_file(workspace.0.join("src/main.rs")).unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-library"),
        &workspace.0,
    );
    workspace.change(|config| configure_library(config, management));
    workspace
}

#[test]
fn shared_documents_preserve_complete_bytes_and_output_for_default_and_explicit_paths() {
    for preset in ["cli", "library-generated", "library-existing"] {
        for explicit in [false, true] {
            let workspace = match preset {
                "cli" => Workspace::new(),
                "library-generated" => library_workspace("generated"),
                "library-existing" => library_workspace("existing"),
                _ => unreachable!(),
            };
            let canonical = workspace.0.join("factory/factory.toml");
            let original = fs::read_to_string(&canonical).unwrap();
            succeeds(&workspace.run(&["render", "--output", "baseline"]));
            let baseline = tree(&workspace.0.join("baseline"));
            let approved = shared_config::with_foreign(&original);
            let config_path = if explicit {
                fs::remove_file(&canonical).unwrap();
                "approved.toml"
            } else {
                "factory/factory.toml"
            };
            fs::write(workspace.0.join(config_path), &approved).unwrap();
            let config = acme::FactoryConfig::from_toml(&approved).unwrap();
            assert_eq!(config, acme::FactoryConfig::from_toml(&original).unwrap());
            let options = if explicit {
                vec!["--config", config_path]
            } else {
                Vec::new()
            };
            let render_args = [&["render", "--output", "rendered"][..], &options].concat();
            succeeds(&workspace.run(&render_args));
            assert_eq!(
                fs::read(workspace.0.join(config_path)).unwrap(),
                approved.as_bytes()
            );
            let rendered = tree(&workspace.0.join("rendered"));
            assert_eq!(rendered, baseline);
            let sync_args = [&["sync"][..], &options].concat();
            succeeds(&workspace.run(&sync_args));
            for (path, bytes) in &rendered {
                assert_eq!(fs::read(workspace.0.join(path)).unwrap(), *bytes);
                assert!(
                    !String::from_utf8_lossy(bytes).contains("foreign-only-marker"),
                    "foreign content leaked into {path:?}"
                );
            }
            assert_eq!(
                fs::read(workspace.0.join(config_path)).unwrap(),
                approved.as_bytes()
            );
            let before = tree(&workspace.0);
            succeeds(&workspace.run(&sync_args));
            assert_eq!(tree(&workspace.0), before);
            succeeds(&workspace.run(&[sync_args.as_slice(), &["--check"]].concat()));
            assert_eq!(tree(&workspace.0), before);
            assert!(
                workspace.record()["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|entry| entry["path"] != config_path)
            );
        }
    }
}

#[test]
fn library_generated_sync_and_check_round_trip_and_respect_preflight() {
    let workspace = library_workspace("generated");
    fails(&workspace.run(&["sync", "--check"]), "drift");
    workspace.sync();
    succeeds(&workspace.run(&["sync", "--check"]));
    let ci = fs::read_to_string(workspace.0.join(CI)).unwrap();
    assert!(ci.contains("toolchain: \"1.89\""));
    assert!(ci.contains("components: rustfmt,clippy,llvm-tools-preview"));
    assert!(
        workspace
            .0
            .join(".github/actions/setup-rust/action.yml")
            .is_file()
    );
    assert!(workspace.0.join(".github/rulesets/main.json").is_file());

    fs::remove_file(workspace.0.join("rust-toolchain.toml")).unwrap();
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync", "--check"]), "rust-toolchain.toml");
    fails(&workspace.run(&["sync"]), "rust-toolchain.toml");
    assert_eq!(tree(&workspace.0), before);
}

#[test]
fn library_existing_sync_and_check_never_touch_authored_ci() {
    let workspace = library_workspace("existing");
    let authored = "# Authored library CI\nname: Custom\n";
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), authored).unwrap();
    let check = workspace.run(&["sync", "--check"]);
    fails(&check, "drift");
    assert!(
        !String::from_utf8_lossy(&check.stdout).contains(CI),
        "existing mode must not report CI drift: {}",
        String::from_utf8_lossy(&check.stdout)
    );
    workspace.sync();
    assert_eq!(fs::read_to_string(workspace.0.join(CI)).unwrap(), authored);
    assert!(
        !workspace
            .0
            .join(".github/actions/setup-rust/action.yml")
            .exists()
    );
    succeeds(&workspace.run(&["sync", "--check"]));

    fs::write(workspace.0.join(CI), "# Updated authored CI\n").unwrap();
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn gleam_existing_sync_requires_root_inputs_and_preserves_authored_ci() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        configure_library(config, "existing");
    });
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "src/main.rs",
        "rust-toolchain.toml",
    ] {
        fs::remove_file(workspace.0.join(path)).unwrap();
    }
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), "# authored\n").unwrap();
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync"]), "Cargo.toml or gleam.toml");
    assert_eq!(tree(&workspace.0), before);
    fs::write(workspace.0.join("gleam.toml"), "").unwrap();
    workspace.sync();
    let record = workspace.record();
    assert!(record["entries"].as_array().unwrap().iter().all(|entry| {
        entry["path"] != CI && entry["path"] != ".github/actions/setup-rust/action.yml"
    }));
    assert_eq!(fs::read(workspace.0.join(CI)).unwrap(), b"# authored\n");
    let before = tree(&workspace.0);
    succeeds(&workspace.run(&["sync", "--check"]));
    workspace.sync();
    assert_eq!(tree(&workspace.0), before);
}

#[test]
fn gleam_handoff_preserves_authored_ci_across_preset_transitions() {
    let workspace = library_workspace("generated");
    workspace.sync();
    workspace.change(|config| {
        configure_library(config, "existing");
    });
    fs::write(workspace.0.join("gleam.toml"), "").unwrap();
    let before = tree(&workspace.0);
    for args in [&["sync"][..], &["sync", "--check"][..]] {
        fails(&workspace.run(args), "manually");
        assert_eq!(tree(&workspace.0), before);
    }

    let workspace = library_workspace("existing");
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), "# authored\n").unwrap();
    workspace.sync();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "src/lib.rs",
        "rust-toolchain.toml",
    ] {
        fs::remove_file(workspace.0.join(path)).unwrap();
    }
    fs::write(workspace.0.join("gleam.toml"), "").unwrap();
    workspace.sync();
    succeeds(&workspace.run(&["sync", "--check"]));
    assert_eq!(fs::read(workspace.0.join(CI)).unwrap(), b"# authored\n");
    assert!(
        workspace.record()["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["path"] != CI)
    );
}

#[test]
fn gleam_sync_rejects_conflicts_and_unsafe_records_without_touching_ci() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        configure_library(config, "existing");
    });
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), "# authored\n").unwrap();
    fs::write(workspace.0.join("gleam.toml"), "").unwrap();
    fs::create_dir_all(workspace.0.join(".github/rulesets")).unwrap();
    fs::write(workspace.0.join(".github/rulesets/main.json"), "conflict").unwrap();
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync"]), "conflicting unowned");
    assert_eq!(tree(&workspace.0), before);
    fs::remove_file(workspace.0.join(".github/rulesets/main.json")).unwrap();
    workspace.sync();
    let mut record = workspace.record();
    record["entries"][0]["path"] = "../escape".into();
    workspace.write_record(&record);
    let before = tree(&workspace.0);
    assert!(!workspace.run(&["sync"]).status.success());
    assert_eq!(tree(&workspace.0), before);
}

#[test]
fn switching_from_generated_to_existing_ci_is_rejected_without_deleting_owned_ci() {
    // 1. Library generated -> library existing (both files present).
    let workspace = library_workspace("generated");
    workspace.sync();
    workspace.change(|config| configure_library(config, "existing"));
    let before = tree(&workspace.0);
    for args in [&["sync", "--check"][..], &["sync"][..]] {
        fails(&workspace.run(args), "manually");
        assert_eq!(tree(&workspace.0), before);
    }

    // 2. Even if one owned CI file is missing on disk or only one CI path is recorded, still reject.
    fs::remove_file(workspace.0.join(CI)).unwrap();
    let mut record = workspace.record();
    record["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry["path"] != CI);
    workspace.write_record(&record);
    let before_partial = tree(&workspace.0);
    for args in [&["sync", "--check"][..], &["sync"][..]] {
        fails(&workspace.run(args), "manually");
        assert_eq!(tree(&workspace.0), before_partial);
    }

    // 3. CLI generated -> library existing transition is also rejected.
    let cli_to_lib = Workspace::new();
    cli_to_lib.change(|config| {
        disable_intake(config);
        config["modules"]["build_cloud"]["enabled"] = false.into();
    });
    cli_to_lib.sync();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-library"),
        &cli_to_lib.0,
    );
    cli_to_lib.change(|config| configure_library(config, "existing"));
    let before_cli = tree(&cli_to_lib.0);
    for args in [&["sync", "--check"][..], &["sync"][..]] {
        fails(&cli_to_lib.run(args), "manually");
        assert_eq!(tree(&cli_to_lib.0), before_cli);
    }
}

#[test]
fn switching_from_existing_to_generated_ci_refuses_to_overwrite_authored_ci() {
    let workspace = library_workspace("existing");
    let authored = "# Authored library CI\n";
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), authored).unwrap();
    workspace.sync();
    workspace.change(|config| configure_library(config, "generated"));
    let before = tree(&workspace.0);
    fails(&workspace.run(&["sync"]), "conflicting unowned");
    assert_eq!(tree(&workspace.0), before);
    assert_eq!(fs::read_to_string(workspace.0.join(CI)).unwrap(), authored);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_sync_accepts_tmp_alias_and_rejects_user_symlinks_under_tmp() {
    use std::os::unix::fs::symlink;
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TmpGuard(PathBuf);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let base = PathBuf::from(format!(
        "/tmp/acme-macos-sync-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let repo = base.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let _guard = TmpGuard(base.clone());

    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-library"),
        &repo,
    );
    let mut document: toml::Value = toml::from_str(FACTORY).unwrap();
    document["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    configure_library(&mut document["acme"], "existing");
    fs::create_dir(repo.join("factory")).unwrap();
    fs::write(
        repo.join("factory/factory.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();
    let config = acme::FactoryConfig::from_toml(&toml::to_string(&document).unwrap()).unwrap();

    // Run sync in a CLI subprocess to isolate in-process staging counters.
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&repo)
        .args(["sync"])
        .env("PATH", base.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&output);
    assert!(repo.join(".github/rulesets/main.json").is_file());
    assert!(repo.join(RECORD).is_file());

    // Check mode exercises literal /tmp/... root validation without writing staged files.
    acme::render::sync_repository(&config, &repo, true).unwrap();

    let user_link = base.join("repo-link");
    symlink(&repo, &user_link).unwrap();
    let err = acme::render::sync_repository(&config, &user_link, true).unwrap_err();
    assert!(err.to_string().contains("symlink"), "{err}");
}

#[test]
fn agent_modules_share_one_managed_compiler_pin() {
    let workspace = Workspace::new();
    let native = workspace.0.join("mise.toml");
    let marker = "# Managed by Acme. The agent modules require this gh-aw version.";
    let lint_pin = "# Managed by Acme. The enabled agent modules require this version.\nactionlint = \"1.7.12\"";
    let claims = || {
        workspace.record()["settings"]
            .as_array()
            .map_or(0, |settings| {
                settings
                    .iter()
                    .filter(|claim| claim["setting"] == "gh-aw")
                    .count()
            })
    };
    workspace.sync();
    assert_eq!(
        fs::read_to_string(&native).unwrap(),
        format!(
            "[tools]\n{marker}\n\"github:github/gh-aw\" = {{ version = \"1.4.8\", bin = \"gh-aw\" }}\n{lint_pin}"
        )
    );
    assert_eq!(claims(), 1);
    succeeds(&workspace.run(&["sync", "--check"]));

    for (authored, expected) in [
        (
            "\"github:github/gh-aw\" = \"1.4.8\" # keep\n",
            "\"github:github/gh-aw\" = { version = \"1.4.8\", bin = \"gh-aw\" } # keep\n",
        ),
        (
            "\"github:github/gh-aw\" = { version = \"1.4.8\", extra = true } # keep\n",
            "\"github:github/gh-aw\" = { version = \"1.4.8\", bin = \"gh-aw\", extra = true } # keep\n",
        ),
        (
            "\"github:github/gh-aw\" = { version = \"1.4.8\", bin = \"other\" }\n",
            "\"github:github/gh-aw\" = { version = \"1.4.8\", bin = \"other\" }\n",
        ),
    ] {
        fs::write(
            &native,
            format!("[tools]\n# Authored\n{authored}{lint_pin}\n"),
        )
        .unwrap();
        workspace.sync();
        assert_eq!(
            fs::read_to_string(&native).unwrap(),
            format!("[tools]\n# Authored\n{marker}\n{expected}{lint_pin}\n")
        );
        succeeds(&workspace.run(&["sync", "--check"]));
    }

    fs::write(
        &native,
        format!(
            "[tools]\n{lint_pin}\n[tools.\"github:github/gh-aw\"]\nversion = \"1.4.8\" # keep\n"
        ),
    )
    .unwrap();
    workspace.sync();
    let expected = format!(
        "[tools]\n{lint_pin}\n[tools.\"github:github/gh-aw\"]\nbin = \"gh-aw\"\n{marker}\nversion = \"1.4.8\" # keep\n"
    );
    assert_eq!(fs::read_to_string(&native).unwrap(), expected);
    let without_bin = expected.replace("bin = \"gh-aw\"\n", "");
    fs::write(&native, &without_bin).unwrap();
    let output = workspace.run(&["sync", "--check"]);
    fails(&output, "drift");
    assert!(String::from_utf8_lossy(&output.stdout).contains("local drift: toolchain"));
    assert_eq!(fs::read_to_string(&native).unwrap(), without_bin);
    workspace.sync();
    assert_eq!(fs::read_to_string(&native).unwrap(), expected);

    workspace.change(|config| config["modules"]["intake"]["enabled"] = false.into());
    workspace.sync();
    assert_eq!(claims(), 1);
    workspace.change(|config| config["modules"]["build_cloud"]["enabled"] = false.into());
    workspace.sync();
    assert_eq!(claims(), 0);
    assert_eq!(
        fs::read_to_string(&native).unwrap(),
        expected.replace(&format!("{marker}\n"), "").replace(
            "# Managed by Acme. The enabled agent modules require this version.\n",
            ""
        )
    );
}

#[test]
fn sync_keeps_a_newer_or_qualified_actionlint_pin() {
    let marker = "# Managed by Acme. The enabled agent modules require this version.";
    for (authored, expected) in [
        ("actionlint = \"1.7.13\"", "actionlint = \"1.7.13\""),
        (
            "actionlint = { version = \"1.8.0\", os = [\"linux\"] }",
            "actionlint = { version = \"1.8.0\", os = [\"linux\"] }",
        ),
        (
            "\"aqua:rhysd/actionlint\" = \"1.7.12\"",
            "\"aqua:rhysd/actionlint\" = \"1.7.12\"",
        ),
        (
            "\"aqua:rhysd/actionlint\" = \"1.7.13\"",
            "\"aqua:rhysd/actionlint\" = \"1.7.13\"",
        ),
        ("actionlint = \"1.7.11\"", "actionlint = \"1.7.12\""),
        ("actionlint = \"1.8.0-rc.1\"", "actionlint = \"1.7.12\""),
        ("actionlint = \"latest\"", "actionlint = \"1.7.12\""),
    ] {
        let workspace = Workspace::new();
        let native = workspace.0.join("mise.toml");
        fs::write(&native, format!("[tools]\n{authored}\n")).unwrap();
        workspace.sync();
        let synced = fs::read_to_string(&native).unwrap();
        assert!(
            synced.contains(&format!("{marker}\n{expected}\n")),
            "{authored}: {synced}"
        );
        assert_eq!(synced.matches("actionlint").count(), 1, "{synced}");
        succeeds(&workspace.run(&["sync", "--check"]));
    }

    let workspace = Workspace::new();
    let native = workspace.0.join("mise.toml");
    workspace.sync();
    let raised = fs::read_to_string(&native)
        .unwrap()
        .replace("actionlint = \"1.7.12\"", "actionlint = \"1.7.13\"");
    fs::write(&native, &raised).unwrap();
    fails(&workspace.run(&["sync", "--check"]), "drift");
    workspace.sync();
    assert_eq!(fs::read_to_string(&native).unwrap(), raised);
    succeeds(&workspace.run(&["sync", "--check"]));

    let both = "[tools]\nactionlint = \"1.7.12\"\n\"aqua:rhysd/actionlint\" = \"1.7.12\"\n";
    fs::write(&native, both).unwrap();
    fails(
        &workspace.run(&["sync"]),
        "must not define both actionlint tool identifiers",
    );
    assert_eq!(fs::read_to_string(&native).unwrap(), both);
}

#[test]
fn disabled_toolchain_neither_writes_nor_requires_the_compiler_pin() {
    let workspace = Workspace::new();
    let disable =
        |config: &mut toml::Value| config["modules"]["toolchain"]["enabled"] = false.into();
    workspace.sync();
    let path = workspace.0.join("mise.toml");
    let managed = format!(
        "# Authored tools\n{}\n# Keep this version\njust = \"1.0.0\" # keep\n",
        fs::read_to_string(&path).unwrap()
    );
    fs::write(&path, &managed).unwrap();
    workspace.sync();
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    workspace.change(disable);
    let check = workspace.run(&["sync", "--check"]);
    fails(&check, "drift");
    assert!(String::from_utf8_lossy(&check.stdout).contains("relinquishment: toolchain mise.toml"));
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    workspace.sync();
    let expected: String = managed
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("# Managed by Acme."))
        .collect();
    assert_ne!(expected, managed);
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    succeeds(&workspace.run(&["sync", "--check"]));
    assert!(
        workspace.record()["settings"]
            .as_array()
            .is_none_or(|settings| settings.iter().all(|claim| claim["setting"] != "gh-aw"))
    );
    fs::remove_file(workspace.0.join("mise.toml")).unwrap();
    workspace.sync();
    succeeds(&workspace.run(&["sync", "--check"]));
    assert!(!workspace.0.join("mise.toml").exists());
}
