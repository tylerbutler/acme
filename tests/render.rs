use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/compiled_fixture.rs"]
pub mod compiled_fixture;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const CI: &str = ".github/workflows/ci.yml";
const RULESET: &str = ".github/rulesets/main.json";
const GOLDENS: &[(&str, &[u8])] = &[
    (
        ".github/ISSUE_TEMPLATE/bug.yml",
        include_bytes!("../.github/ISSUE_TEMPLATE/bug.yml"),
    ),
    (
        ".github/ISSUE_TEMPLATE/config.yml",
        include_bytes!("../.github/ISSUE_TEMPLATE/config.yml"),
    ),
    (
        ".github/ISSUE_TEMPLATE/idea.yml",
        include_bytes!("../.github/ISSUE_TEMPLATE/idea.yml"),
    ),
    (
        ".github/ISSUE_TEMPLATE/spec-request.yml",
        include_bytes!("../.github/ISSUE_TEMPLATE/spec-request.yml"),
    ),
    (
        ".github/ISSUE_TEMPLATE/tracking.yml",
        include_bytes!("../.github/ISSUE_TEMPLATE/tracking.yml"),
    ),
    (
        ".github/actions/setup-rust/action.yml",
        include_bytes!("../.github/actions/setup-rust/action.yml"),
    ),
    (".github/labels.yml", include_bytes!("fixtures/labels.json")),
    (
        ".github/workflows/intake.md",
        include_bytes!("../.github/workflows/intake.md"),
    ),
    (
        ".github/workflows/intake.lock.yml",
        include_bytes!("../.github/workflows/intake.lock.yml"),
    ),
    (
        ".github/workflows/build-cloud.md",
        include_bytes!("../.github/workflows/build-cloud.md"),
    ),
    (
        ".github/workflows/build-cloud.lock.yml",
        include_bytes!("../.github/workflows/build-cloud.lock.yml"),
    ),
    (
        "scripts/check-build-approval.py",
        include_bytes!("../scripts/check-build-approval.py"),
    ),
    (RULESET, include_bytes!("../.github/rulesets/main.json")),
    (CI, include_bytes!("../modules/ci/assets/ci.yml")),
];

fn config() -> toml::Value {
    let mut config: toml::Value = toml::from_str(FACTORY).unwrap();
    config["acme"]["toolchain"]["acme"]["target_version"] = env!("CARGO_PKG_VERSION").into();
    config
}

struct Workspace(PathBuf, compiled_fixture::ReviewFixture);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-render-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("AGENTS.md"), "Human-owned instructions.\n").unwrap();
        fs::write(
            path.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        fs::create_dir(path.join("factory")).unwrap();
        fs::write(
            path.join("factory/factory.toml"),
            toml::to_string(&config()).unwrap(),
        )
        .unwrap();
        Self(path, compiled_fixture::ReviewFixture::new())
    }

    fn render(&self, destination: &Path) -> Output {
        let review = self.1.refresh(&self.0, Path::new("factory/factory.toml"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_acme"));
        command
            .current_dir(&self.0)
            .args(["render", "--output"])
            .arg(destination)
            .env("PATH", self.0.join("no-programs"));
        if let Some(review) = review {
            command.arg("--compiled-inputs").arg(review);
        }
        command.output().unwrap()
    }

    fn changed(&self, change: impl FnOnce(&mut toml::Value)) -> BTreeMap<String, Vec<u8>> {
        let mut config = config();
        change(&mut config["acme"]);
        fs::write(
            self.0.join("factory/factory.toml"),
            toml::to_string(&config).unwrap(),
        )
        .unwrap();
        let destination = self.0.join("changed");
        succeeds(&self.render(&destination));
        tree(&destination)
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

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn visit(root: &Path, directory: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .replace('\\', "/"),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

fn golden_tree() -> BTreeMap<String, Vec<u8>> {
    GOLDENS
        .iter()
        .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
        .collect()
}

fn assert_changed_only(actual: &BTreeMap<String, Vec<u8>>, changes: &[(&str, String)]) {
    let mut expected = golden_tree();
    for (path, contents) in changes {
        expected.insert((*path).to_owned(), contents.as_bytes().to_vec());
    }
    assert_eq!(*actual, expected);
}

fn golden(path: &str) -> String {
    String::from_utf8(golden_tree().remove(path).unwrap()).unwrap()
}

#[test]
fn unchanged_factory_matches_every_golden_byte_and_repeats_identically() {
    let workspace = Workspace::new();
    let first = workspace.0.join("first");
    let second = workspace.0.join("nested/second");
    fs::create_dir(&first).unwrap();
    succeeds(&workspace.render(&first));
    succeeds(&workspace.render(&second));
    assert_eq!(tree(&first), golden_tree());
    assert_eq!(tree(&first), tree(&second));
    assert!(tree(&first).values().all(|bytes| !bytes.contains(&b'\r')));
}

#[test]
fn matching_pin_and_bootstrap_bypass_render_the_golden_inventory() {
    for (bootstrap, pin) in [(false, env!("CARGO_PKG_VERSION")), (true, "HEAD")] {
        let workspace = Workspace::new();
        let actual = workspace.changed(|config| {
            config["toolchain"]["acme"]["bootstrap"] = bootstrap.into();
            config["toolchain"]["acme"]["target_version"] = pin.into();
        });
        assert_eq!(actual, golden_tree());
    }
}

#[test]
fn configured_ruleset_render_is_escaped_ordered_and_deterministic() {
    let workspace = Workspace::new();
    let actual = workspace.changed(|config| {
        config.as_table_mut().unwrap().insert(
            "github".into(),
            toml::Value::try_from(serde_json::json!({
                "ruleset": {
                    "name": "protected \"main\"",
                    "required_linear_history": true,
                    "required_review_thread_resolution": false,
                    "required_status_checks": [{"context": "CI"}],
                    "bypass_actors": [
                        {"actor_type": "Team", "actor_id": 1, "bypass_mode": "always"},
                        {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
                    ]
                }
            }))
            .unwrap(),
        );
    });

    assert_eq!(
        actual[RULESET],
        br#"{
  "name": "protected \"main\"",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [
    {"actor_type": "Team", "actor_id": 1, "bypass_mode": "always"},
    {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
  ],
  "conditions": {
    "ref_name": {
      "include": ["refs/heads/main"],
      "exclude": []
    }
  },
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "required_linear_history"},
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "require_extra_approval_for_unattributed_changes": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": false,
        "required_status_checks": [
          {"context": "CI"}
        ]
      }
    }
  ]
}
"#
    );
}

#[test]
fn configured_existing_ci_library_ruleset_matches_spec_example() {
    let workspace = library_workspace("existing");
    let mut document = library_config("existing");
    document["acme"]["modules"]["ci"]["required_checks"] = vec!["CI", "external/check"].into();
    document["acme"].as_table_mut().unwrap().insert(
        "github".into(),
        toml::Value::try_from(serde_json::json!({
            "repository": {
                "allow_auto_merge": true,
                "has_projects": false
            },
            "ruleset": {
                "name": "protected-main",
                "required_linear_history": true,
                "required_review_thread_resolution": false,
                "required_status_checks": [
                    {"context": "CI", "integration_id": 15368},
                    {"context": "external/check"}
                ],
                "bypass_actors": [
                    {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
                ]
            }
        }))
        .unwrap(),
    );
    fs::write(
        workspace.0.join("factory/factory.toml"),
        toml::to_string(&document).unwrap(),
    )
    .unwrap();

    let destination = workspace.0.join("rendered");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&destination)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&output);

    let files = tree(&destination);
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[RULESET],
        br#"{
  "name": "protected-main",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [
    {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
  ],
  "conditions": {
    "ref_name": {
      "include": ["refs/heads/main"],
      "exclude": []
    }
  },
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "required_linear_history"},
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "require_extra_approval_for_unattributed_changes": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": false,
        "required_status_checks": [
          {"context": "CI", "integration_id": 15368},
          {"context": "external/check"}
        ]
      }
    }
  ]
}
"#
    );
}

#[test]
fn rejected_version_pins_leave_missing_and_empty_destinations_untouched() {
    for pin in [
        "0.0.1", "0.1.0", "HEAD", "latest", "^0.1.0", "v0.1.0", "0.1.0 ",
    ] {
        for exists in [false, true] {
            let workspace = Workspace::new();
            let mut config: toml::Value = toml::from_str(FACTORY).unwrap();
            config["acme"]["toolchain"]["acme"]["bootstrap"] = false.into();
            config["acme"]["toolchain"]["acme"]["target_version"] = pin.into();
            fs::write(
                workspace.0.join("factory/factory.toml"),
                toml::to_string(&config).unwrap(),
            )
            .unwrap();
            let destination = workspace.0.join("output");
            if exists {
                fs::create_dir(&destination).unwrap();
            }
            let before = tree(&workspace.0);
            let output = workspace.render(&destination);
            assert!(!output.status.success(), "accepted {pin:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("acme.toolchain.acme.target_version")
            );
            assert_eq!(tree(&workspace.0), before);
            assert_eq!(destination.exists(), exists);
        }
    }
}

#[test]
fn an_added_command_adds_exactly_one_step_and_does_not_execute_it() {
    let workspace = Workspace::new();
    let actual = workspace.changed(|config| {
        config["modules"]["ci"]["commands"]
            .as_array_mut()
            .unwrap()
            .push("echo executed > renderer-must-not-execute".into());
        config["modules"]["ci"]["step_names"]
            .as_array_mut()
            .unwrap()
            .push("Extra check".into());
    });
    assert_changed_only(
        &actual,
        &[(
            CI,
            format!(
                "{}      - name: Extra check\n        run: echo executed > renderer-must-not-execute\n",
                golden(CI)
            ),
        )],
    );
    assert!(!workspace.0.join("renderer-must-not-execute").exists());
}

#[test]
fn command_and_step_name_changes_affect_only_their_own_scalar() {
    for (field, value, before, after) in [
        (
            "commands",
            "cargo fmt --all",
            "run: cargo fmt --all -- --check",
            "run: cargo fmt --all",
        ),
        (
            "step_names",
            "Formatting",
            "name: Check formatting",
            "name: Formatting",
        ),
    ] {
        let workspace = Workspace::new();
        let actual = workspace.changed(|config| {
            config["modules"]["ci"][field][0] = value.into();
        });
        assert_changed_only(&actual, &[(CI, golden(CI).replace(before, after))]);
    }
}

#[test]
fn required_check_changes_only_the_job_name_and_ruleset_context() {
    let workspace = Workspace::new();
    let actual = workspace.changed(|config| {
        config["modules"]["ci"]["required_checks"][0] = "Quality".into();
    });
    assert_changed_only(
        &actual,
        &[
            (CI, golden(CI).replace("    name: CI", "    name: Quality")),
            (
                RULESET,
                golden(RULESET).replace("\"context\": \"CI\"", "\"context\": \"Quality\""),
            ),
        ],
    );
}

#[test]
fn approval_settings_change_only_their_ruleset_values() {
    for (field, value, before, after) in [
        (
            "required_approvals",
            toml::Value::Integer(2),
            "\"required_approving_review_count\": 0",
            "\"required_approving_review_count\": 2",
        ),
        (
            "require_extra_approval_for_unattributed_changes",
            toml::Value::Boolean(true),
            "\"require_extra_approval_for_unattributed_changes\": false",
            "\"require_extra_approval_for_unattributed_changes\": true",
        ),
    ] {
        let workspace = Workspace::new();
        let actual = workspace.changed(|config| config["modules"]["merge"][field] = value);
        assert_changed_only(
            &actual,
            &[(RULESET, golden(RULESET).replace(before, after))],
        );
    }
}

#[test]
fn disabled_modules_remove_only_their_inventory() {
    for (disabled, removed) in [
        ("ci", vec![CI, ".github/actions/setup-rust/action.yml"]),
        ("merge", vec![RULESET]),
        (
            "intake",
            vec![
                ".github/workflows/intake.md",
                ".github/workflows/intake.lock.yml",
                ".github/workflows/build-cloud.md",
                ".github/workflows/build-cloud.lock.yml",
                "scripts/check-build-approval.py",
            ],
        ),
    ] {
        let workspace = Workspace::new();
        let actual = workspace.changed(|config| {
            config["modules"][disabled]["enabled"] = false.into();
            if disabled == "ci" {
                config["modules"]["spec"]["provides"]
                    .as_array_mut()
                    .unwrap()
                    .push("ci".into());
            } else if disabled == "intake" {
                config["modules"]["spec"]["enabled"] = false.into();
                config["modules"]["build_cloud"]["enabled"] = false.into();
            }
        });
        let mut expected = golden_tree();
        for path in removed {
            expected.remove(path);
        }
        if disabled == "merge" {
            let mut labels: Vec<serde_json::Value> =
                serde_json::from_slice(&expected[".github/labels.yml"]).unwrap();
            labels.retain(|label| label["name"] != "needs-human-review");
            let mut bytes = serde_json::to_vec_pretty(&labels).unwrap();
            bytes.push(b'\n');
            expected.insert(".github/labels.yml".into(), bytes);
        } else if disabled == "intake" {
            let mut labels: Vec<serde_json::Value> =
                serde_json::from_slice(&expected[".github/labels.yml"]).unwrap();
            labels.retain(|label| {
                !matches!(
                    label["name"].as_str(),
                    Some("ready-for-agent" | "in-progress" | "blocked")
                )
            });
            let mut bytes = serde_json::to_vec_pretty(&labels).unwrap();
            bytes.push(b'\n');
            expected.insert(".github/labels.yml".into(), bytes);
        }
        assert_eq!(actual, expected);
    }
}

#[test]
fn external_ci_supports_multiple_json_escaped_required_checks() {
    let workspace = Workspace::new();
    let checks = ["Check \"one\"", "Check\\two\nthree"];
    let actual = workspace.changed(|config| {
        config["modules"]["ci"]["enabled"] = false.into();
        config["modules"]["spec"]["provides"]
            .as_array_mut()
            .unwrap()
            .push("ci".into());
        config["modules"]["ci"]["required_checks"] =
            toml::Value::Array(checks.iter().map(|value| (*value).into()).collect());
    });
    let ruleset: serde_json::Value = serde_json::from_slice(&actual[RULESET]).unwrap();
    assert_eq!(
        ruleset["rules"][3]["parameters"]["required_status_checks"],
        serde_json::json!([
            {"context": checks[0], "integration_id": 15368},
            {"context": checks[1], "integration_id": 15368},
        ])
    );
}

#[test]
fn scalar_escaping_cannot_inject_yaml_or_trigger_recursive_substitution() {
    for value in [
        "Check: value # comment",
        "false",
        "*alias",
        "line one\r\n      - run: injected",
        "quote \" and slash \\",
        "@@ACME_CI_STEPS@@ ${{ github.ref }}",
        "line\u{85}next\u{2028}next\u{2029}end",
    ] {
        let workspace = Workspace::new();
        let actual = workspace.changed(|config| {
            config["modules"]["ci"]["step_names"][0] = value.into();
            config["modules"]["ci"]["commands"][0] = value.into();
            config["modules"]["ci"]["required_checks"][0] = value.into();
        });
        let workflow = std::str::from_utf8(&actual[CI]).unwrap();
        for prefix in ["    name: ", "      - name: ", "        run: "] {
            let scalar = workflow
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .unwrap();
            assert_eq!(serde_json::from_str::<String>(scalar).unwrap(), value);
        }
        assert_eq!(workflow.matches("      - name: ").count(), 6);
        assert!(!workflow.contains('\r'));
        let ruleset: serde_json::Value = serde_json::from_slice(&actual[RULESET]).unwrap();
        assert_eq!(
            ruleset["rules"][3]["parameters"]["required_status_checks"][0]["context"],
            value
        );
    }
}

#[test]
fn yaml_forbidden_unicode_is_escaped_without_changing_the_scalar_value() {
    for (character, escaped) in [
        ('\u{7f}', "\\u007f"),
        ('\u{84}', "\\u0084"),
        ('\u{86}', "\\u0086"),
        ('\u{9f}', "\\u009f"),
        ('\u{fffe}', "\\ufffe"),
        ('\u{ffff}', "\\uffff"),
    ] {
        let workspace = Workspace::new();
        let value = format!("Check {character} end");
        let actual = workspace.changed(|config| {
            config["modules"]["ci"]["step_names"][0] = value.clone().into();
        });
        let workflow = std::str::from_utf8(&actual[CI]).unwrap();
        let scalar = workflow
            .lines()
            .find_map(|line| line.strip_prefix("      - name: "))
            .unwrap();
        assert_eq!(scalar, format!("\"Check {escaped} end\""));
        assert_eq!(serde_json::from_str::<String>(scalar).unwrap(), value);
        assert!(!workflow.contains(character));
    }
}

#[test]
fn nonempty_destinations_and_files_are_rejected_without_changes() {
    let workspace = Workspace::new();
    let destination = workspace.0.join("output");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join(".keep"), b"keep me").unwrap();
    let before = tree(&destination);
    let output = workspace.render(&destination);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nonempty"));
    assert_eq!(tree(&destination), before);
    let file = workspace.0.join("file");
    fs::write(&file, b"keep me").unwrap();
    assert!(!workspace.render(&file).status.success());
    assert_eq!(fs::read(file).unwrap(), b"keep me");
}

#[test]
fn parent_components_cannot_bypass_destination_preflight() {
    let workspace = Workspace::new();
    let existing = workspace.0.join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("keep"), b"keep me").unwrap();
    let before = tree(&existing);
    let output = workspace.render(&existing.join("missing/.."));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(".."));
    assert_eq!(tree(&existing), before);
    assert!(!existing.join("missing").exists());
}

#[cfg(unix)]
#[test]
fn symlink_destinations_and_ancestors_are_rejected_before_writes() {
    use std::os::unix::fs::symlink;
    let workspace = Workspace::new();
    let outside = workspace.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let link = workspace.0.join("link");
    symlink(&outside, &link).unwrap();
    for destination in [&link, &link.join("nested/output")] {
        assert!(!workspace.render(destination).status.success());
        assert!(tree(&outside).is_empty());
    }
    fs::remove_file(&link).unwrap();
    symlink(workspace.0.join("missing"), &link).unwrap();
    assert!(!workspace.render(&link).status.success());
    assert!(!workspace.0.join("missing").exists());
}

#[test]
fn invalid_config_or_plan_fails_before_creating_the_destination() {
    let workspace = Workspace::new();
    let fixture = fs::read_to_string(workspace.0.join("factory/factory.toml")).unwrap();
    for config in [
        "schema_version = [".to_owned(),
        fixture.replace("profile = \"cli\"", "profile = \"web\""),
        fixture.replace(
            "needs = [\"approved-spec\", \"ci\"]",
            "needs = [\"missing\"]",
        ),
    ] {
        fs::write(workspace.0.join("factory/factory.toml"), config).unwrap();
        let destination = workspace.0.join("not-created/output");
        assert!(!workspace.render(&destination).status.success());
        assert!(!workspace.0.join("not-created").exists());
    }
}

#[test]
fn render_requires_output_and_rejects_unknown_or_missing_arguments() {
    let workspace = Workspace::new();
    for args in [
        vec!["render"],
        vec!["render", "--output"],
        vec!["render", "--config"],
        vec!["render", "--fix"],
        vec!["render", "--output", "out", "--unknown"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&workspace.0)
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!workspace.0.join("out").exists());
    }
}

#[test]
fn copied_binary_renders_with_explicit_config_without_checkout_or_tools() {
    let workspace = Workspace::new();
    let binary = workspace
        .0
        .join(format!("installed-acme{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_acme"), &binary).unwrap();
    fs::rename(
        workspace.0.join("factory/factory.toml"),
        workspace.0.join("approved.toml"),
    )
    .unwrap();
    fs::remove_dir(workspace.0.join("factory")).unwrap();
    let review = workspace
        .1
        .refresh(&workspace.0, Path::new("approved.toml"))
        .unwrap();
    let output = Command::new(binary)
        .current_dir(&workspace.0)
        .args(["render", "--config", "approved.toml", "--output", "output"])
        .arg("--compiled-inputs")
        .arg(review)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&output);
    assert_eq!(tree(&workspace.0.join("output")), golden_tree());
}

fn copy_dir_all(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn library_config(mode: &str) -> toml::Value {
    let mut document = config();
    let config = &mut document["acme"];
    config["profile"] = "library".into();
    config["toolchain"]["acme"]["bootstrap"] = false.into();
    config["modules"]["intake"]["enabled"] = false.into();
    config["modules"]["issue_forms"]["enabled"] = false.into();
    config.as_table_mut().unwrap().remove("github");
    config["modules"]["spec"]["enabled"] = false.into();
    config["modules"]["build_cloud"]["enabled"] = false.into();
    config["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .insert("management".to_owned(), mode.into());
    if mode == "existing" {
        config["modules"]["ci"]["required_checks"] = vec!["CI", "MSRV"].into();
        config["modules"]["ci"]["commands"] = Vec::<String>::new().into();
        config["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
    } else {
        config["modules"]["ci"]["required_checks"] = vec!["CI"].into();
        config["modules"]["ci"]["commands"] = vec![
            "cargo fmt --all -- --check",
            "cargo clippy --locked --all-targets --all-features -- -D warnings",
            "cargo test --locked --all-features",
            "cargo doc --locked --no-deps --all-features",
        ]
        .into();
        config["modules"]["ci"]["step_names"] =
            vec!["Check formatting", "Run clippy", "Run tests", "Build docs"].into();
    }
    document
}

fn library_workspace(mode: &str) -> Workspace {
    let workspace = Workspace::new();
    copy_dir_all(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-library"),
        &workspace.0,
    );
    fs::write(
        workspace.0.join("factory/factory.toml"),
        toml::to_string(&library_config(mode)).unwrap(),
    )
    .unwrap();
    workspace
}

#[test]
fn library_generated_render_uses_authored_toolchain_and_preserves_component_order() {
    let workspace = library_workspace("generated");
    fs::write(
        workspace.0.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.89\"\ncomponents = [\"clippy\", \"rustfmt\", \"llvm-tools-preview\"]\nprofile = \"minimal\"\n",
    )
    .unwrap();
    let destination = workspace.0.join("rendered");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&destination)
        .output()
        .unwrap();
    succeeds(&output);
    let actual = tree(&destination);
    assert_eq!(
        actual.keys().cloned().collect::<Vec<_>>(),
        vec![
            ".github/actions/setup-rust/action.yml",
            ".github/labels.yml",
            RULESET,
            CI,
        ]
    );
    assert_eq!(
        actual[".github/actions/setup-rust/action.yml"],
        include_bytes!("../.github/actions/setup-rust/action.yml")
    );
    let workflow = std::str::from_utf8(&actual[CI]).unwrap();
    assert!(
        workflow.contains("          toolchain: \"1.89\"\n"),
        "{workflow}"
    );
    assert!(
        workflow.contains("          components: clippy,rustfmt,llvm-tools-preview\n"),
        "{workflow}"
    );
    for command in [
        "cargo fmt --all -- --check",
        "cargo clippy --locked --all-targets --all-features -- -D warnings",
        "cargo test --locked --all-features",
        "cargo doc --locked --no-deps --all-features",
    ] {
        assert!(workflow.contains(command), "missing {command}\n{workflow}");
    }
}

#[test]
fn library_existing_render_emits_only_selected_assets_with_multiple_ruleset_contexts() {
    let workspace = library_workspace("existing");
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::create_dir_all(workspace.0.join(".github/actions/setup-rust")).unwrap();
    fs::write(workspace.0.join(CI), "name: Authored CI\n").unwrap();
    fs::write(
        workspace.0.join(".github/actions/setup-rust/action.yml"),
        "name: Authored setup\n",
    )
    .unwrap();
    let destination = workspace.0.join("rendered");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&destination)
        .output()
        .unwrap();
    succeeds(&output);
    let actual = tree(&destination);
    assert_eq!(
        actual.keys().cloned().collect::<Vec<_>>(),
        vec![".github/labels.yml", RULESET]
    );
    let ruleset: serde_json::Value = serde_json::from_slice(&actual[RULESET]).unwrap();
    assert_eq!(
        ruleset["rules"][3]["parameters"]["required_status_checks"],
        serde_json::json!([
            {"context": "CI", "integration_id": 15368},
            {"context": "MSRV", "integration_id": 15368},
        ])
    );
    assert_eq!(
        fs::read_to_string(workspace.0.join(CI)).unwrap(),
        "name: Authored CI\n"
    );
    assert_eq!(
        fs::read_to_string(workspace.0.join(".github/actions/setup-rust/action.yml")).unwrap(),
        "name: Authored setup\n"
    );
}

#[test]
fn gleam_render_uses_checkout_root_not_alternate_config_or_output() {
    let workspace = Workspace::new();
    let mut config = library_config("existing");
    config["acme"]["languages"] = vec!["gleam"].into();
    fs::create_dir_all(workspace.0.join("alternate")).unwrap();
    fs::write(
        workspace.0.join("alternate/config.toml"),
        toml::to_string(&config).unwrap(),
    )
    .unwrap();
    fs::write(workspace.0.join("alternate/gleam.toml"), "").unwrap();
    fs::create_dir_all(workspace.0.join(".github/workflows")).unwrap();
    fs::write(workspace.0.join(CI), "# authored\n").unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&workspace.0)
            .args([
                "render",
                "--config",
                "alternate/config.toml",
                "--output",
                "alternate/output",
            ])
            .output()
            .unwrap()
    };
    let blocked = run();
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("gleam.toml"));
    assert!(!workspace.0.join("alternate/output").exists());
    fs::write(workspace.0.join("gleam.toml"), "").unwrap();
    succeeds(&run());
    assert!(!workspace.0.join("alternate/output").join(CI).exists());

    let parsed = acme::FactoryConfig::from_toml(&toml::to_string(&config).unwrap()).unwrap();
    let api_destination = workspace.0.join("api-output");
    let no_root = acme::render::render_to_directory(&parsed, &api_destination).unwrap_err();
    assert!(
        no_root
            .to_string()
            .contains("render_to_directory_with_compiled_inputs")
    );
    assert!(!api_destination.exists());
    let unsafe_root = acme::render::render_to_directory_with_compiled_inputs(
        &parsed,
        &workspace.0.join("alternate/.."),
        &api_destination,
        None,
    )
    .unwrap_err();
    assert!(unsafe_root.to_string().contains("parent (..)"));
    assert!(!api_destination.exists());
}

#[test]
fn library_render_validates_prerequisites_from_checkout_root_before_creating_destination() {
    let workspace = library_workspace("generated");
    let external = Workspace::new();
    let alternate = external.0.join("approved.toml");
    fs::write(
        &alternate,
        toml::to_string(&library_config("generated")).unwrap(),
    )
    .unwrap();
    fs::remove_file(workspace.0.join("rust-toolchain.toml")).unwrap();
    let destination = workspace.0.join("not-created/output");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--config"])
        .arg(&alternate)
        .args(["--output"])
        .arg(&destination)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("rust-toolchain.toml"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!workspace.0.join("not-created").exists());

    // Passing a valid library root while config lives outside still reads the checkout root.
    let valid = library_workspace("generated");
    let valid_dest = valid.0.join("rendered");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&valid.0)
        .args(["render", "--config"])
        .arg(&alternate)
        .args(["--output"])
        .arg(&valid_dest)
        .output()
        .unwrap();
    succeeds(&output);
    assert!(valid_dest.join(CI).is_file());

    // Parent traversal in repository root is rejected before creating destination.
    let parsed =
        acme::FactoryConfig::from_toml(&toml::to_string(&library_config("generated")).unwrap())
            .unwrap();
    let escape_dest = valid.0.join("escape-dest");
    let err = acme::render::render_to_directory_with_compiled_inputs(
        &parsed,
        &valid.0.join("src/.."),
        &escape_dest,
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains(".."), "{err}");
    assert!(!escape_dest.exists());
}

#[test]
fn non_root_aware_render_to_directory_rejects_library_without_creating_destination() {
    let workspace = library_workspace("generated");
    let parsed =
        acme::FactoryConfig::from_toml(&toml::to_string(&library_config("generated")).unwrap())
            .unwrap();
    let destination = workspace.0.join("should-not-exist");
    let err = acme::render::render_to_directory(&parsed, &destination).unwrap_err();
    assert!(
        err.to_string().contains("repository root"),
        "unexpected error: {err}"
    );
    assert!(!destination.exists());
}

#[cfg(unix)]
#[test]
fn library_render_rejects_symlinked_repository_root_before_creating_destination() {
    use std::os::unix::fs::symlink;
    let workspace = library_workspace("generated");
    let link_holder = Workspace::new();
    let root_link = link_holder.0.join("repo-link");
    symlink(&workspace.0, &root_link).unwrap();
    let parsed =
        acme::FactoryConfig::from_toml(&toml::to_string(&library_config("generated")).unwrap())
            .unwrap();
    let destination = link_holder.0.join("never-created");
    let err = acme::render::render_to_directory_with_compiled_inputs(
        &parsed,
        &root_link,
        &destination,
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("symlink"), "{err}");
    assert!(!destination.exists());
}

#[test]
fn configured_ruleset_target_ref_and_dismiss_stale_reviews_render_deterministically() {
    let workspace = library_workspace("existing");
    let baseline_dest = workspace.0.join("baseline");
    let baseline_output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&baseline_dest)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&baseline_output);
    let baseline_ruleset = tree(&baseline_dest)[RULESET].clone();

    // Explicit defaults produce identical output to omitting both fields.
    let mut explicit_defaults = library_config("existing");
    explicit_defaults["acme"].as_table_mut().unwrap().insert(
        "github".into(),
        toml::Value::try_from(serde_json::json!({
            "ruleset": {
                "target_ref": "refs/heads/main",
                "dismiss_stale_reviews_on_push": true
            }
        }))
        .unwrap(),
    );
    fs::write(
        workspace.0.join("factory/factory.toml"),
        toml::to_string(&explicit_defaults).unwrap(),
    )
    .unwrap();
    let defaults_dest = workspace.0.join("defaults");
    let defaults_output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&defaults_dest)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&defaults_output);
    assert_eq!(tree(&defaults_dest)[RULESET], baseline_ruleset);

    // Non-default values render ~DEFAULT_BRANCH and dismiss_stale_reviews_on_push = false.
    let mut custom = library_config("existing");
    custom["acme"].as_table_mut().unwrap().insert(
        "github".into(),
        toml::Value::try_from(serde_json::json!({
            "ruleset": {
                "target_ref": "~DEFAULT_BRANCH",
                "dismiss_stale_reviews_on_push": false
            }
        }))
        .unwrap(),
    );
    fs::write(
        workspace.0.join("factory/factory.toml"),
        toml::to_string(&custom).unwrap(),
    )
    .unwrap();
    let custom_dest = workspace.0.join("custom");
    let custom_output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&custom_dest)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&custom_output);
    let custom_text = String::from_utf8(tree(&custom_dest)[RULESET].clone()).unwrap();
    assert!(custom_text.contains("\"include\": [\"~DEFAULT_BRANCH\"],"));
    assert!(custom_text.contains("\"dismiss_stale_reviews_on_push\": false,"));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_render_accepts_tmp_alias_and_rejects_user_symlinks_under_tmp() {
    use std::os::unix::fs::symlink;
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TmpGuard(PathBuf);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let workspace = library_workspace("existing");
    let base = PathBuf::from(format!(
        "/tmp/acme-macos-render-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&base).unwrap();
    let _guard = TmpGuard(base.clone());

    let destination = base.join("preview");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&workspace.0)
        .args(["render", "--output"])
        .arg(&destination)
        .env("PATH", workspace.0.join("no-programs"))
        .output()
        .unwrap();
    succeeds(&output);
    assert!(destination.join(RULESET).is_file());

    // Reject user symlinks inside /tmp as ancestor or destination paths.
    let real_dir = base.join("real");
    fs::create_dir(&real_dir).unwrap();
    let user_link = base.join("user-link");
    symlink(&real_dir, &user_link).unwrap();

    for rejected in [user_link.join("nested"), user_link] {
        let failed = Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&workspace.0)
            .args(["render", "--output"])
            .arg(&rejected)
            .env("PATH", workspace.0.join("no-programs"))
            .output()
            .unwrap();
        assert!(!failed.status.success(), "accepted {rejected:?}");
        assert!(
            String::from_utf8_lossy(&failed.stderr).contains("not a real directory")
                || String::from_utf8_lossy(&failed.stderr).contains("symlink"),
            "{}",
            String::from_utf8_lossy(&failed.stderr)
        );
    }
    assert!(!real_dir.join("nested").exists());
}
