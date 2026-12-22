use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/shared_config.rs"]
pub mod shared_config;

const CONFIG: &str = "factory/factory.toml";
const RECORD: &str = "factory/managed-files.json";
const CI: &str = ".github/workflows/ci.yml";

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

fn library_workspace(management: &str) -> Workspace {
    let workspace = Workspace::new();
    for path in ["Cargo.toml", "Cargo.lock", "src/main.rs"] {
        fs::remove_file(workspace.0.join(path)).unwrap();
    }
    copy_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/rust-library")
            .as_path(),
        &workspace.0,
    );
    workspace.change(|config| {
        config["profile"] = "library".into();
        let ci = config["modules"]["ci"].as_table_mut().unwrap();
        ci.insert("management".into(), management.into());
        if management == "generated" {
            ci.insert(
                "commands".into(),
                toml::Value::Array(
                    [
                        "cargo fmt --all -- --check",
                        "cargo clippy --locked --all-targets --all-features -- -D warnings",
                        "cargo test --locked --all-features",
                        "cargo doc --locked --no-deps --all-features",
                    ]
                    .map(Into::into)
                    .into(),
                ),
            );
            ci.insert(
                "step_names".into(),
                toml::Value::Array(
                    ["Formatting", "Clippy", "Tests", "Docs"]
                        .map(Into::into)
                        .into(),
                ),
            );
        } else {
            ci.insert(
                "required_checks".into(),
                toml::Value::Array(["CI / test", "CI / msrv"].map(Into::into).into()),
            );
            ci.insert("commands".into(), toml::Value::Array(Vec::new()));
            ci.insert("step_names".into(), toml::Value::Array(Vec::new()));
        }
    });
    workspace
}

#[test]
fn library_generated_init_prepares_change_set_and_passes_sync_check() {
    let workspace = library_workspace("generated");
    let before = tree(&workspace.0);
    succeeds(&workspace.run(&["init"]));
    for (path, bytes) in before {
        assert_eq!(tree(&workspace.0)[&path], bytes);
    }
    let ci = fs::read_to_string(workspace.0.join(CI)).unwrap();
    assert!(ci.contains("toolchain: \"1.89\""));
    assert!(ci.contains("components: rustfmt,clippy,llvm-tools-preview"));
    assert!(ci.contains("cargo doc --locked --no-deps --all-features"));
    assert!(
        workspace
            .0
            .join(".github/actions/setup-rust/action.yml")
            .is_file()
    );
    assert!(workspace.0.join(".github/rulesets/main.json").is_file());
    let labels: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(".github/labels.yml")).unwrap()).unwrap();
    assert_eq!(labels.as_array().unwrap().len(), 1);
    assert_eq!(labels[0]["name"], "needs-human-review");
    succeeds(&workspace.run(&["sync", "--check"]));

    // Configured library projects direct to acme sync even if prerequisites later drift.
    workspace.write("src/main.rs", "fn main() {}\n");
    workspace.rejects(&["init"], "acme sync");
}

#[test]
fn library_existing_init_leaves_authored_ci_untouched_and_passes_sync_check() {
    let workspace = library_workspace("existing");
    let authored_ci = "# Authored library CI workflow\nname: Existing CI\n";
    workspace.write(CI, authored_ci);
    succeeds(&workspace.run(&["init"]));
    assert_eq!(
        fs::read_to_string(workspace.0.join(CI)).unwrap(),
        authored_ci
    );
    assert!(
        !workspace
            .0
            .join(".github/actions/setup-rust/action.yml")
            .exists()
    );
    let ruleset: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(".github/rulesets/main.json")).unwrap())
            .unwrap();
    let checks: Vec<_> = ruleset["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["type"] == "required_status_checks")
        .unwrap()["parameters"]["required_status_checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["context"].as_str().unwrap())
        .collect();
    assert_eq!(checks, vec!["CI / test", "CI / msrv"]);
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(RECORD)).unwrap()).unwrap();
    let paths: Vec<_> = record["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        vec![".github/labels.yml", ".github/rulesets/main.json"]
    );
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn library_init_rejects_failed_prerequisites_without_writing_outputs() {
    for management in ["generated", "existing"] {
        let workspace = library_workspace(management);
        workspace.write("src/main.rs", "fn main() {}\n");
        workspace.rejects(&["init"], "binary");
    }
}

#[test]
fn gleam_init_uses_checkout_root_with_alternate_config_and_no_rust_inputs() {
    let workspace = library_workspace("existing");
    for path in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
        fs::remove_file(workspace.0.join(path)).unwrap();
    }
    fs::remove_dir_all(workspace.0.join("src")).unwrap();
    workspace.change(|config| config["languages"] = vec!["gleam"].into());
    workspace.write("gleam.toml", "");
    workspace.write(CI, "# authored\n");
    let approved = fs::read(workspace.0.join(CONFIG)).unwrap();
    workspace.write(
        "alternate/approved.toml",
        std::str::from_utf8(&approved).unwrap(),
    );
    fs::remove_file(workspace.0.join(CONFIG)).unwrap();
    succeeds(&workspace.run(&["init", "--config", "alternate/approved.toml"]));
    assert_eq!(fs::read(workspace.0.join(CONFIG)).unwrap(), approved);
    assert_eq!(fs::read(workspace.0.join(CI)).unwrap(), b"# authored\n");
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[cfg(unix)]
#[test]
fn gleam_unsafe_inputs_are_rejected_before_any_command_writes() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    for kind in [
        "missing-manifest",
        "missing-workflow",
        "manifest-link",
        "workflow-link",
        "manifest-dir",
        "workflow-dir",
        "ancestor-link",
        "ancestor-file",
        "unreadable-manifest",
        "unreadable-workflow",
    ] {
        let workspace = library_workspace("existing");
        workspace.change(|config| config["languages"] = vec!["gleam"].into());
        workspace.write("gleam.toml", "");
        workspace.write(CI, "");
        match kind {
            "missing-manifest" => fs::remove_file(workspace.0.join("gleam.toml")).unwrap(),
            "missing-workflow" => fs::remove_file(workspace.0.join(CI)).unwrap(),
            "manifest-link" => {
                fs::remove_file(workspace.0.join("gleam.toml")).unwrap();
                symlink("Cargo.toml", workspace.0.join("gleam.toml")).unwrap();
            }
            "workflow-link" => {
                fs::remove_file(workspace.0.join(CI)).unwrap();
                symlink("../../Cargo.toml", workspace.0.join(CI)).unwrap();
            }
            "manifest-dir" => {
                fs::remove_file(workspace.0.join("gleam.toml")).unwrap();
                fs::create_dir(workspace.0.join("gleam.toml")).unwrap();
            }
            "workflow-dir" => {
                fs::remove_file(workspace.0.join(CI)).unwrap();
                fs::create_dir(workspace.0.join(CI)).unwrap();
            }
            "unreadable-manifest" | "unreadable-workflow" => {
                let path = workspace.0.join(if kind == "unreadable-manifest" {
                    "gleam.toml"
                } else {
                    CI
                });
                fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
                if fs::read(&path).is_ok() {
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
                    continue;
                }
            }
            "ancestor-link" | "ancestor-file" => {
                fs::remove_dir_all(workspace.0.join(".github/workflows")).unwrap();
                if kind == "ancestor-link" {
                    symlink("../src", workspace.0.join(".github/workflows")).unwrap();
                } else {
                    fs::write(workspace.0.join(".github/workflows"), "").unwrap();
                }
            }
            _ => unreachable!(),
        }
        let expected_error = match kind {
            "missing-manifest" => "missing gleam.toml",
            "missing-workflow" => "missing .github/workflows/ci.yml",
            "manifest-link" | "workflow-link" => "symlink file:",
            "manifest-dir" | "workflow-dir" => "not a regular file:",
            "ancestor-link" => "symlink directory component:",
            "ancestor-file" => "not a real directory:",
            "unreadable-manifest" => "gleam.toml",
            "unreadable-workflow" => CI,
            _ => unreachable!(),
        };
        let unreadable = kind.starts_with("unreadable-");
        let before = (!unreadable).then(|| tree(&workspace.0));
        for args in [
            &["init"][..],
            &["render", "--output", "rendered"][..],
            &["sync"][..],
            &["sync", "--check"][..],
            &["compile", "--output", "compiled"][..],
        ] {
            let result = workspace.run(args);
            assert!(!result.status.success(), "{kind} {args:?}");
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(
                stderr.contains(expected_error),
                "{kind} {args:?}: expected `{expected_error}` in `{stderr}`"
            );
            if let Some(before) = &before {
                assert_eq!(tree(&workspace.0), *before, "{kind} {args:?}");
            }
        }
        if unreadable {
            assert!(!workspace.0.join(RECORD).exists());
            assert!(!workspace.0.join("rendered").exists());
            assert!(!workspace.0.join("compiled").exists());
        }
    }
}

#[test]
fn gleam_doctor_fix_cli_rejects_without_git_or_gh_and_without_inputs() {
    for (profile, language, management) in [
        ("library", "gleam", "existing"),
        ("library", "rust", "existing"),
        ("cli", "gleam", "generated"),
    ] {
        let workspace = library_workspace(management);
        workspace.change(|config| {
            config["profile"] = profile.into();
            config["languages"] = vec![language].into();
        });
        let output = Command::new(env!("CARGO_BIN_EXE_acme"))
            .args(["doctor", "--fix"])
            .current_dir(&workspace.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "{profile}/{language}/{management}"
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("read-only acme doctor"),
            "{profile}/{language}/{management}"
        );
    }
}

#[test]
fn gleam_doctor_cli_uses_checkout_root_with_alternate_config() {
    let workspace = library_workspace("existing");
    workspace.change(|config| config["languages"] = vec!["gleam"].into());
    let config = fs::read_to_string(workspace.0.join("factory/factory.toml")).unwrap();
    workspace.write("alternate/config.toml", &config);
    workspace.write("alternate/gleam.toml", "");
    workspace.write("alternate/.github/workflows/ci.yml", "");
    let missing = workspace.run(&["doctor", "--config", "alternate/config.toml"]);
    assert!(
        String::from_utf8_lossy(&missing.stdout).contains("FAIL local.library.prerequisites |")
    );
    workspace.write("gleam.toml", "");
    workspace.write(CI, "");
    let present = workspace.run(&["doctor", "--config", "alternate/config.toml"]);
    assert!(
        String::from_utf8_lossy(&present.stdout).contains("PASS local.library.prerequisites |")
    );
}

#[test]
fn existing_cli_init_rejects_unsupported_prerequisites_before_writes() {
    let workspace = existing_cli_workspace();
    workspace.write(
        "Cargo.toml",
        &fs::read_to_string(workspace.0.join("Cargo.toml"))
            .unwrap()
            .replace("edition = \"2024\"", "edition = \"2021\""),
    );
    for args in [&["init"][..], &["sync", "--check"][..], &["sync"][..]] {
        workspace.rejects(args, "edition = \"2024\"");
    }
}

#[test]
fn existing_cli_render_rejects_unsupported_prerequisites_before_destination_creation() {
    let workspace = existing_cli_workspace();
    workspace.write("Cargo.toml", "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\nrust-version = \"1.88\"\n");
    workspace.rejects(&["render", "--output", "rendered"], "edition = \"2024\"");
    assert!(!workspace.0.join("rendered").exists());
}

#[test]
fn existing_cli_init_preserves_authored_ci_and_adopts_only_selected_assets() {
    let workspace = existing_cli_workspace();
    let config_before = fs::read(workspace.0.join(CONFIG)).unwrap();
    let ci_before = fs::read(workspace.0.join(CI)).unwrap();
    let release_before = fs::read(workspace.0.join(".github/workflows/release-plz.yml")).unwrap();
    succeeds(&workspace.run(&["render", "--output", "rendered"]));
    assert!(
        workspace
            .0
            .join("rendered/.github/rulesets/main.json")
            .is_file()
    );
    assert!(
        !workspace
            .0
            .join("rendered/.github/workflows/ci.yml")
            .exists()
    );
    assert!(
        !workspace
            .0
            .join("rendered/.github/actions/setup-rust/action.yml")
            .exists()
    );
    succeeds(&workspace.run(&["init"]));
    assert_eq!(fs::read(workspace.0.join(CONFIG)).unwrap(), config_before);
    assert_eq!(fs::read(workspace.0.join(CI)).unwrap(), ci_before);
    assert_eq!(
        fs::read(workspace.0.join(".github/workflows/release-plz.yml")).unwrap(),
        release_before
    );
    assert!(
        !workspace
            .0
            .join(".github/actions/setup-rust/action.yml")
            .exists()
    );
    let ruleset: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(".github/rulesets/main.json")).unwrap())
            .unwrap();
    let checks: Vec<_> = ruleset["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["type"] == "required_status_checks")
        .unwrap()["parameters"]["required_status_checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["context"].as_str().unwrap())
        .collect();
    assert_eq!(checks, vec!["Authored CI / test", "Authored CI / msrv"]);
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(RECORD)).unwrap()).unwrap();
    assert_eq!(
        record["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![".github/labels.yml", ".github/rulesets/main.json"]
    );
    succeeds(&workspace.run(&["sync", "--check"]));
    succeeds(&workspace.run(&["sync"]));
    assert!(String::from_utf8_lossy(&workspace.run(&["sync"]).stdout).contains("Sync is clean."));
}

#[test]
fn generated_to_existing_cli_rejects_recorded_ci_ownership_before_writes() {
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        &fs::read_to_string(workspace.0.join("Cargo.toml"))
            .unwrap()
            .replace(
                "edition = \"2024\"",
                "edition = \"2024\"\nrust-version = \"1.88\"",
            ),
    );
    succeeds(&workspace.run(&["init"]));
    workspace.change(|config| {
        let ci = config["modules"]["ci"].as_table_mut().unwrap();
        ci.insert("management".into(), "existing".into());
        ci.insert(
            "required_checks".into(),
            toml::Value::Array(
                ["Authored CI / test", "Authored CI / msrv"]
                    .map(Into::into)
                    .into(),
            ),
        );
        ci.insert("commands".into(), toml::Value::Array(Vec::new()));
        ci.insert("step_names".into(), toml::Value::Array(Vec::new()));
    });
    workspace.rejects(&["sync", "--check"], "manual");

    let library = library_workspace("generated");
    succeeds(&library.run(&["sync"]));
    library.change(|config| {
        config["profile"] = "cli".into();
        let ci = config["modules"]["ci"].as_table_mut().unwrap();
        ci.insert("management".into(), "existing".into());
        ci.insert(
            "required_checks".into(),
            toml::Value::Array(["Authored CI / test"].map(Into::into).into()),
        );
        ci.insert("commands".into(), toml::Value::Array(Vec::new()));
        ci.insert("step_names".into(), toml::Value::Array(Vec::new()));
    });
    library.rejects(&["sync", "--check"], "manual");
}

#[test]
fn existing_to_generated_cli_adopts_only_exact_rendered_ci_bytes() {
    let existing = existing_cli_workspace();
    succeeds(&existing.run(&["init"]));

    let generated = Workspace::new();
    generated.change(|config| {
        config["modules"]["ci"]["required_checks"] =
            toml::Value::Array(["Authored CI / test"].map(Into::into).into());
    });
    let generated_config = acme::FactoryConfig::load(generated.0.join(CONFIG)).unwrap();
    succeeds(&generated.run(&["render", "--output", "rendered"]));
    let workflow = fs::read(generated.0.join("rendered").join(CI)).unwrap();
    let setup = fs::read(
        generated
            .0
            .join("rendered/.github/actions/setup-rust/action.yml"),
    )
    .unwrap();
    existing.write(CI, std::str::from_utf8(&workflow).unwrap());
    existing.write(
        ".github/actions/setup-rust/action.yml",
        std::str::from_utf8(&setup).unwrap(),
    );
    existing.change(|config| {
        let ci = config["modules"]["ci"].as_table_mut().unwrap();
        ci.insert("management".into(), "generated".into());
        ci.insert(
            "required_checks".into(),
            toml::Value::Array(["Authored CI / test"].map(Into::into).into()),
        );
        ci.insert(
            "commands".into(),
            toml::Value::Array(
                generated_config
                    .modules
                    .ci
                    .commands
                    .iter()
                    .cloned()
                    .map(Into::into)
                    .collect(),
            ),
        );
        ci.insert(
            "step_names".into(),
            toml::Value::Array(
                generated_config
                    .modules
                    .ci
                    .step_names
                    .iter()
                    .cloned()
                    .map(Into::into)
                    .collect(),
            ),
        );
    });

    succeeds(&existing.run(&["sync"]));
    assert_eq!(fs::read(existing.0.join(CI)).unwrap(), workflow);
    assert_eq!(
        fs::read(existing.0.join(".github/actions/setup-rust/action.yml")).unwrap(),
        setup
    );
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(existing.0.join(RECORD)).unwrap()).unwrap();
    let paths: Vec<String> = record["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap().to_owned())
        .collect();
    assert!(paths.contains(&CI.to_owned()));
    assert!(paths.contains(&".github/actions/setup-rust/action.yml".to_owned()));
    succeeds(&existing.run(&["sync", "--check"]));
}

#[test]
fn existing_library_and_cli_transitions_preserve_authored_ci_and_owned_assets() {
    let workspace = library_workspace("existing");
    let authored_ci = "# Authored workflow bytes\n";
    workspace.write(CI, authored_ci);
    succeeds(&workspace.run(&["init"]));

    workspace.write("src/main.rs", "fn main() {}\n");
    workspace.change(|config| config["profile"] = "cli".into());
    let before_cli_check = tree(&workspace.0);
    succeeds(&workspace.run(&["sync", "--check"]));
    assert_eq!(tree(&workspace.0), before_cli_check);
    assert_eq!(
        fs::read_to_string(workspace.0.join(CI)).unwrap(),
        authored_ci
    );

    fs::remove_file(workspace.0.join("src/main.rs")).unwrap();
    workspace.change(|config| config["profile"] = "library".into());
    let before_library_check = tree(&workspace.0);
    succeeds(&workspace.run(&["sync", "--check"]));
    assert_eq!(tree(&workspace.0), before_library_check);
    assert_eq!(
        fs::read_to_string(workspace.0.join(CI)).unwrap(),
        authored_ci
    );
}

fn existing_cli_workspace() -> Workspace {
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    );
    workspace.change(|config| {
        config["profile"] = "cli".into();
        let ci = config["modules"]["ci"].as_table_mut().unwrap();
        ci.insert("management".into(), "existing".into());
        ci.insert(
            "required_checks".into(),
            toml::Value::Array(
                ["Authored CI / test", "Authored CI / msrv"]
                    .map(Into::into)
                    .into(),
            ),
        );
        ci.insert("commands".into(), toml::Value::Array(Vec::new()));
        ci.insert("step_names".into(), toml::Value::Array(Vec::new()));
    });
    workspace.write(CI, "authored CI bytes\n");
    workspace.write(
        ".github/workflows/release-plz.yml",
        "authored release bytes\n",
    );
    workspace
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-init-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let workspace = Self(root);
        workspace.write(
            "Cargo.toml",
            "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        workspace.write(
            "Cargo.lock",
            "version = 4\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n",
        );
        workspace.write("src/main.rs", "fn main() {}\n");
        workspace.write("factory/brief.md", "# Human brief\n");
        workspace.write("AGENTS.md", "# Authored instructions\n");
        workspace.write("docs/specs/example.md", "# Authored spec\n");
        let mut config: toml::Value =
            toml::from_str(include_str!("fixtures/factory-no-release.toml")).unwrap();
        let document = &mut config;
        let config = &mut document["acme"];
        config["toolchain"]["acme"]["target_version"] = env!("CARGO_PKG_VERSION").into();
        for module in ["intake", "spec", "build_cloud"] {
            config["modules"][module]["enabled"] = false.into();
        }
        config["modules"]["issue_forms"]["enabled"] = false.into();
        config.as_table_mut().unwrap().remove("github");
        config["modules"]["intake"]["workflow_enabled"] = false.into();
        config["modules"]["build_cloud"]["workflow_enabled"] = false.into();
        config["modules"]["build_cloud"]["assignment_enabled"] = false.into();
        config["modules"]["ci"]["commands"] = toml::Value::Array(
            [
                "cargo fmt --all -- --check",
                "cargo clippy --locked --all-targets --all-features -- -D warnings",
                "cargo test --locked --all-features",
            ]
            .map(Into::into)
            .into(),
        );
        config["modules"]["ci"]["step_names"] =
            toml::Value::Array(["Formatting", "Clippy", "Tests"].map(Into::into).into());
        workspace.write(CONFIG, &toml::to_string(document).unwrap());
        workspace
    }

    fn write(&self, path: &str, bytes: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn change(&self, change: impl FnOnce(&mut toml::Value)) {
        let mut config: toml::Value =
            toml::from_str(&fs::read_to_string(self.0.join(CONFIG)).unwrap()).unwrap();
        change(&mut config["acme"]);
        self.write(CONFIG, &toml::to_string(&config).unwrap());
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&self.0)
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap()
    }

    fn rejects(&self, args: &[&str], message: &str) {
        let before = tree(&self.0);
        let output = self.run(args);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "expected {message:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(tree(&self.0), before);
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let bytes = if metadata.is_symlink() {
                format!("symlink:{}", fs::read_link(&path).unwrap().display()).into_bytes()
            } else if metadata.is_dir() {
                visit(root, &path, result);
                b"directory".to_vec()
            } else if metadata.is_file() {
                fs::read(&path).unwrap()
            } else {
                b"special".to_vec()
            };
            result.insert(path.strip_prefix(root).unwrap().to_owned(), bytes);
        }
    }
    let mut result = BTreeMap::new();
    visit(root, root, &mut result);
    result
}

fn succeeds(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn bootstrap_metadata_omission_is_preserved_and_does_not_change_managed_assets() {
    for make_workspace in [Workspace::new, existing_cli_workspace] {
        let with_metadata = make_workspace();
        let without_metadata = make_workspace();
        without_metadata.change(|config| {
            config.as_table_mut().unwrap().remove("bootstrap");
        });
        for workspace in [&with_metadata, &without_metadata] {
            let original = fs::read(workspace.0.join(CONFIG)).unwrap();
            succeeds(&workspace.run(&["init"]));
            assert_eq!(fs::read(workspace.0.join(CONFIG)).unwrap(), original);
            succeeds(&workspace.run(&["sync", "--check"]));
            succeeds(&workspace.run(&["render", "--output", "rendered"]));
        }
        assert_eq!(
            tree(&with_metadata.0.join("rendered")),
            tree(&without_metadata.0.join("rendered"))
        );
        assert_eq!(
            fs::read(with_metadata.0.join(RECORD)).unwrap(),
            fs::read(without_metadata.0.join(RECORD)).unwrap()
        );
        with_metadata.change(|config| {
            config.as_table_mut().unwrap().remove("bootstrap");
        });
        let before = tree(&with_metadata.0);
        succeeds(&with_metadata.run(&["sync", "--check"]));
        assert_eq!(tree(&with_metadata.0), before);
    }
}

#[test]
fn init_matches_render_and_sync_and_preserves_authored_inputs_without_programs() {
    let workspace = Workspace::new();
    let before = tree(&workspace.0);
    let output = workspace.run(&["init"]);
    succeeds(&output);
    for (path, bytes) in before {
        assert_eq!(tree(&workspace.0)[&path], bytes);
    }
    for step in [
        "git diff",
        "git switch -c ",
        "git add",
        "git commit",
        "gh pr create --draft",
    ] {
        assert!(String::from_utf8_lossy(&output.stdout).contains(step));
    }
    let other = Workspace::new();
    succeeds(&other.run(&["sync"]));
    assert_eq!(tree(&workspace.0), tree(&other.0));
    succeeds(&workspace.run(&["sync", "--check"]));
    succeeds(&other.run(&["render", "--output", "rendered"]));
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(RECORD)).unwrap()).unwrap();
    assert_eq!(record["entries"].as_array().unwrap().len(), 4);
    for entry in record["entries"].as_array().unwrap() {
        let path = entry["path"].as_str().unwrap();
        assert_eq!(
            fs::read(workspace.0.join(path)).unwrap(),
            fs::read(other.0.join("rendered").join(path)).unwrap()
        );
    }
    assert!(!workspace.0.join(".github/workflows/intake.md").exists());
    assert!(!workspace.0.join("scripts").exists());
}

#[test]
fn alternate_config_is_copied_exactly_and_is_deterministic() {
    let source = Workspace::new();
    let approved = shared_config::with_foreign(&fs::read_to_string(source.0.join(CONFIG)).unwrap());
    source.write("approved.toml", &approved);
    let first = Workspace::new();
    let second = Workspace::new();
    for target in [&first, &second] {
        fs::remove_file(target.0.join(CONFIG)).unwrap();
        succeeds(&target.run(&[
            "init",
            "--config",
            source.0.join("approved.toml").to_str().unwrap(),
        ]));
        assert_eq!(
            fs::read(target.0.join(CONFIG)).unwrap(),
            approved.as_bytes()
        );
    }
    assert_eq!(tree(&first.0), tree(&second.0));
}

#[test]
fn library_init_copies_complete_shared_source_bytes_in_both_ci_modes() {
    for mode in ["generated", "existing"] {
        let workspace = library_workspace(mode);
        let approved =
            shared_config::with_foreign(&fs::read_to_string(workspace.0.join(CONFIG)).unwrap());
        workspace.write("approved.toml", &approved);
        fs::remove_file(workspace.0.join(CONFIG)).unwrap();
        succeeds(&workspace.run(&["init", "--config", "approved.toml"]));
        for path in [CONFIG, "approved.toml"] {
            assert_eq!(
                fs::read(workspace.0.join(path)).unwrap(),
                approved.as_bytes()
            );
        }
        succeeds(&workspace.run(&["sync", "--check"]));
    }
}

#[test]
fn matching_config_and_exact_outputs_can_be_adopted() {
    let workspace = Workspace::new();
    succeeds(&workspace.run(&["render", "--output", "rendered"]));
    workspace.write(
        CI,
        &fs::read_to_string(workspace.0.join("rendered").join(CI)).unwrap(),
    );
    let config = fs::read_to_string(workspace.0.join(CONFIG)).unwrap();
    workspace.write("approved.toml", &config);
    let output = workspace.run(&["init", "--config", "approved.toml"]);
    succeeds(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let staging = stdout
        .lines()
        .find(|line| line.starts_with("git add "))
        .unwrap();
    assert!(
        staging.split_whitespace().any(|path| path == CI),
        "{staging}"
    );
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn next_steps_stage_exact_paths_not_unrelated_authored_files() {
    let workspace = Workspace::new();
    workspace.write(".github/workflows/human.yml", "# Authored workflow\n");
    let output = workspace.run(&["init"]);
    succeeds(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let staging = stdout
        .lines()
        .find(|line| line.starts_with("git add "))
        .unwrap();
    assert_eq!(
        staging,
        "git add -- .github/actions/setup-rust/action.yml .github/labels.yml .github/rulesets/main.json .github/workflows/ci.yml factory/factory.toml factory/managed-files.json"
    );
    assert_eq!(
        fs::read_to_string(workspace.0.join(".github/workflows/human.yml")).unwrap(),
        "# Authored workflow\n"
    );
}

#[test]
fn library_init_resolves_relative_config_against_the_supplied_root() {
    let workspace = Workspace::new();
    acme::render::init_repository(&workspace.0, Path::new(CONFIG)).unwrap();
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn configured_engines_and_budget_are_preserved_with_a_supported_human_spec_stage() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        config["modules"]["spec"]["enabled"] = true.into();
        config["modules"]["spec"]["needs"] = Vec::<String>::new().into();
    });
    let approved = fs::read(workspace.0.join(CONFIG)).unwrap();
    let config = acme::FactoryConfig::from_toml(std::str::from_utf8(&approved).unwrap()).unwrap();
    assert_eq!(config.modules.spec.implementation, "human");
    for engine in [
        &config.engines.intake.engine,
        &config.engines.build_cloud.engine,
        &config.engines.review.engine,
    ] {
        assert_eq!(engine, "copilot");
    }
    succeeds(&workspace.run(&["init"]));
    assert_eq!(fs::read(workspace.0.join(CONFIG)).unwrap(), approved);
    succeeds(&workspace.run(&["sync", "--check"]));
}

#[test]
fn enabled_spec_requires_a_human_implementation_before_writes() {
    for implementation in ["copilot", "other"] {
        let workspace = Workspace::new();
        workspace.change(|config| {
            config["modules"]["spec"]["enabled"] = true.into();
            config["modules"]["spec"]["implementation"] = implementation.into();
            config["modules"]["spec"]["needs"] = Vec::<String>::new().into();
        });
        workspace.rejects(&["init"], "human");
    }
}

#[test]
fn conflicting_canonical_config_is_never_replaced() {
    let workspace = Workspace::new();
    let config = fs::read_to_string(workspace.0.join(CONFIG)).unwrap();
    workspace.write(
        "approved.toml",
        &(config + "\n# Different approved bytes\n"),
    );
    workspace.rejects(&["init", "--config", "approved.toml"], "conflicting");
}

#[test]
fn init_rejects_foreign_only_or_different_foreign_destination_before_any_writes() {
    for foreign_only in [false, true] {
        let workspace = Workspace::new();
        let settings = fs::read_to_string(workspace.0.join(CONFIG)).unwrap();
        let approved = shared_config::with_foreign(&settings);
        workspace.write("approved.toml", &approved);
        let destination = if foreign_only {
            "[another_tool]\nkeep = 'reviewed destination'\n".to_owned()
        } else {
            approved.replace("retain spelling", "different reviewed value")
        };
        workspace.write(CONFIG, &destination);
        if !foreign_only {
            assert_eq!(
                acme::FactoryConfig::from_toml(&approved).unwrap(),
                acme::FactoryConfig::from_toml(&destination).unwrap()
            );
        }
        workspace.rejects(&["init", "--config", "approved.toml"], "conflicting");
    }
}

#[test]
fn conflicting_output_is_detected_before_copying_config() {
    let workspace = Workspace::new();
    fs::rename(workspace.0.join(CONFIG), workspace.0.join("approved.toml")).unwrap();
    workspace.write(CI, "# Human workflow\n");
    workspace.rejects(&["init", "--config", "approved.toml"], "conflicting");
}

#[test]
fn existing_records_including_malformed_records_direct_to_sync() {
    let workspace = Workspace::new();
    succeeds(&workspace.run(&["init"]));
    workspace.rejects(&["init"], "acme sync");
    workspace.write(RECORD, "malformed");
    workspace.rejects(&["init"], "acme sync");
    fs::remove_file(workspace.0.join(RECORD)).unwrap();
    fs::create_dir(workspace.0.join(RECORD)).unwrap();
    workspace.rejects(&["init"], "acme sync");
}

#[test]
fn invalid_config_contracts_fail_without_writes() {
    let cases: &[(&str, &str, toml::Value, &str)] = &[
        ("schema_version", "", 99.into(), "schema version"),
        ("autonomy", "", "L4".into(), "L3"),
        ("profile", "", "web".into(), "preset"),
        ("languages", "", vec!["python"].into(), "preset"),
        ("toolchain.acme", "bootstrap", true.into(), "bootstrap"),
        (
            "toolchain.acme",
            "target_version",
            "0.1.0".into(),
            "target_version",
        ),
        (
            "toolchain.acme",
            "target_version",
            "HEAD".into(),
            "target_version",
        ),
        ("modules.intake", "enabled", true.into(), "agent"),
        ("modules.build_cloud", "enabled", true.into(), "agent"),
        ("modules.intake", "workflow_enabled", true.into(), "agent"),
        (
            "modules.build_cloud",
            "assignment_enabled",
            true.into(),
            "agent",
        ),
        ("engines.review", "enabled", true.into(), "agent"),
        (
            "coordinator",
            "automatic_dispatch",
            true.into(),
            "automatic_dispatch",
        ),
        (
            "modules.merge",
            "needs",
            vec!["missing"].into(),
            "missing capability",
        ),
        ("modules.release", "enabled", true.into(), "release"),
    ];
    for (section, field, value, message) in cases {
        let workspace = Workspace::new();
        workspace.change(|config| {
            if field.is_empty() {
                config[*section] = value.clone();
            } else {
                let mut table = config;
                for part in section.split('.') {
                    if table.get(part).is_none() {
                        table
                            .as_table_mut()
                            .unwrap()
                            .insert(part.to_owned(), toml::Value::Table(toml::map::Map::new()));
                    }
                    table = &mut table[part];
                }
                table
                    .as_table_mut()
                    .unwrap()
                    .insert((*field).to_owned(), value.clone());
            }
        });
        workspace.rejects(&["init"], message);
    }
}

#[test]
fn missing_and_malformed_configs_fail_without_writes() {
    let workspace = Workspace::new();
    workspace.write(CONFIG, "schema_version = [");
    workspace.rejects(&["init"], "parse");
    fs::remove_file(workspace.0.join(CONFIG)).unwrap();
    workspace.rejects(&["init"], "config");
}

#[test]
fn missing_project_inputs_fail_without_writes() {
    for path in ["Cargo.toml", "Cargo.lock", "src/main.rs"] {
        let workspace = Workspace::new();
        fs::remove_file(workspace.0.join(path)).unwrap();
        workspace.rejects(&["init"], path);
    }
}

#[test]
fn malformed_project_inputs_and_unsupported_layouts_fail_without_writes() {
    for (path, bytes, message) in [
        ("Cargo.toml", "", "package"),
        ("Cargo.toml", "[package]\nname = \"sample\"\n", "version"),
        (
            "Cargo.toml",
            "[workspace]\nmembers = []\n",
            "single-package",
        ),
        ("Cargo.lock", "not toml", "Cargo.lock"),
        ("src/main.rs", "", "source"),
        ("rust-toolchain.toml", "[toolchain", "rust-toolchain.toml"),
        (".cargo/config.toml", "[alias]\ntest = \"run\"\n", ".cargo"),
    ] {
        let workspace = Workspace::new();
        workspace.write(path, bytes);
        workspace.rejects(&["init"], message);
    }
}

#[test]
fn declared_targets_and_build_scripts_are_preflighted() {
    for (extra, message) in [
        (
            "[[bin]]\nname = \"other\"\npath = \"other.rs\"\n",
            "other.rs",
        ),
        ("[lib]\npath = \"../outside.rs\"\n", "path"),
    ] {
        let workspace = Workspace::new();
        let manifest = fs::read_to_string(workspace.0.join("Cargo.toml")).unwrap();
        workspace.write("Cargo.toml", &(manifest + extra));
        workspace.rejects(&["init"], message);
    }
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nbuild = \"build.rs\"\n",
    );
    workspace.rejects(&["init"], "build.rs");
}

#[test]
fn custom_library_target_and_matching_toolchain_are_supported() {
    let workspace = Workspace::new();
    fs::remove_file(workspace.0.join("src/main.rs")).unwrap();
    workspace.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n[lib]\npath = \"code/lib.rs\"\n",
    );
    workspace.write("code/lib.rs", "pub fn sample() {}\n");
    workspace.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.85\"\ncomponents = [\"clippy\", \"rustfmt\"]\n",
    );
    succeeds(&workspace.run(&["init"]));
}

#[test]
fn arbitrary_commands_and_unsupported_cargo_flags_are_not_accepted() {
    for command in [
        "just check",
        "python3 scripts/check-configs-sync.py",
        "cargo run --bin generate-schema",
        "cargo test; touch executed",
        "cargo test\ntrue",
        "cargo test --manifest-path other/Cargo.toml",
        "cargo +nightly test",
        "cargo test --features missing",
        "cargo test --target unknown",
        "cargo fmt",
    ] {
        let workspace = Workspace::new();
        workspace.change(|config| {
            config["modules"]["ci"]["commands"] = vec![command].into();
            config["modules"]["ci"]["step_names"] = vec!["Check"].into();
        });
        workspace.rejects(&["init"], "supported CI commands");
    }
}

#[test]
fn unlocked_cargo_check_does_not_require_a_lockfile() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        config["modules"]["ci"]["commands"] = vec!["cargo check --all-targets"].into();
        config["modules"]["ci"]["step_names"] = vec!["Check"].into();
    });
    fs::remove_file(workspace.0.join("Cargo.lock")).unwrap();
    succeeds(&workspace.run(&["init"]));
}

#[test]
fn changie_init_preflights_and_records_both_stable_release_intent_outputs() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        let release_intent: toml::Value = toml::from_str(
            "[modules.release_intent]\nenabled = true\nimplementation = \"changie\"\n\
             [modules.release_intent.settings]\nchangie = \"1.27.0\"\n\
             [modules.release_intent.changie]\nversion_files = [\"Cargo.toml:package.version\"]\n\
             update_cargo_lock = false\n",
        )
        .unwrap();
        config["modules"].as_table_mut().unwrap().insert(
            "release_intent".to_owned(),
            release_intent["modules"]["release_intent"].clone(),
        );
    });
    workspace.write(".changie.yaml", "changesDir: .changes\n");
    workspace.write(".mise.toml", "[tools]\nchangie = \"latest\"\n");

    succeeds(&workspace.run(&["init"]));

    for path in [
        ".github/workflows/changelog-check.yml",
        ".github/workflows/release-intent.yml",
    ] {
        assert!(workspace.0.join(path).is_file(), "missing {path}");
    }
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.0.join(RECORD)).unwrap()).unwrap();
    let entries = record["entries"].as_array().unwrap();
    assert_eq!(record["settings"][0]["last_value"], "1.27.0");
    assert_eq!(record["settings"].as_array().unwrap().len(), 1);
    let mise = fs::read_to_string(workspace.0.join(".mise.toml")).unwrap();
    assert!(mise.contains("acme.modules.release_intent.settings.changie"));
    assert!(mise.contains("changie = \"1.27.0\""));
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry["module"] == "release_intent")
            .count(),
        2
    );
    assert!(workspace.run(&["sync", "--check"]).status.success());
}

#[test]
fn invalid_release_intent_prerequisite_blocks_init_before_writes() {
    let workspace = Workspace::new();
    workspace.change(|config| {
        let release_intent: toml::Value = toml::from_str(
            "[modules.release_intent]\nenabled = true\nimplementation = \"changie\"\n\
             [modules.release_intent.settings]\nchangie = \"1.27.0\"\n\
             [modules.release_intent.changie]\nversion_files = [\"Cargo.toml:package.version\"]\n\
             update_cargo_lock = false\n",
        )
        .unwrap();
        config["modules"].as_table_mut().unwrap().insert(
            "release_intent".to_owned(),
            release_intent["modules"]["release_intent"].clone(),
        );
    });
    workspace.write(".changie.yaml", "changesDir: .changes\n");
    workspace.write(".mise.toml", "[tools]\nchangie = \n");

    workspace.rejects(&["init"], "valid UTF-8 TOML");
    assert!(!workspace.0.join(RECORD).exists());
    assert!(
        !workspace
            .0
            .join(".github/workflows/changelog-check.yml")
            .exists()
    );
}

#[test]
fn declared_bin_targets_need_explicit_paths() {
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n[[bin]]\nname = \"missing\"\n",
    );
    workspace.rejects(&["init"], "explicit");
}

#[test]
fn empty_lockfile_fails_before_writes() {
    let workspace = Workspace::new();
    workspace.write("Cargo.lock", "");
    workspace.rejects(&["init"], "Cargo.lock");
}

#[test]
fn init_leaves_cargo_compatibility_and_dependency_resolution_to_cargo() {
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.2.0-beta.1\"\nedition = \"2021\"\nrust-version = \"1.84.1\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
         [patch.crates-io]\nother = { path = \"../other\" }\n",
    );
    workspace.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.85\"\ncomponents = [\"rustfmt\", \"clippy\", \"llvm-tools-preview\"]\n",
    );
    succeeds(&workspace.run(&["init"]));
}

#[test]
fn all_supported_cargo_forms_are_accepted() {
    for command in [
        "cargo fmt -- --check",
        "cargo check",
        "cargo build --locked",
        "cargo test --no-default-features",
        "cargo clippy --all-targets -- -D warnings",
    ] {
        let workspace = Workspace::new();
        workspace.change(|config| {
            config["modules"]["ci"]["commands"] = vec![command].into();
            config["modules"]["ci"]["step_names"] = vec!["Check"].into();
        });
        succeeds(&workspace.run(&["init"]));
    }
}

#[cfg(unix)]
#[test]
fn external_config_symlink_and_symlink_ancestor_are_rejected() {
    use std::os::unix::fs::symlink;
    let source = Workspace::new();
    let target = Workspace::new();
    symlink(source.0.join(CONFIG), target.0.join("approved.toml")).unwrap();
    target.rejects(&["init", "--config", "approved.toml"], "symlink");
    symlink(source.0.join("factory"), target.0.join("approval")).unwrap();
    target.rejects(&["init", "--config", "approval/factory.toml"], "symlink");
}

#[test]
fn malformed_cli_arguments_do_not_mutate() {
    let workspace = Workspace::new();
    for (args, message) in [
        (vec!["init", "--config"], "requires a path"),
        (vec!["init", "--config", "--check"], "requires a path"),
        (vec!["init", "--config", ""], "requires a path"),
        (vec!["init", "--config", CONFIG, "--config", CONFIG], "once"),
        (vec!["init", "--check"], "unknown init argument"),
        (vec!["init", "extra"], "unknown init argument"),
    ] {
        workspace.rejects(&args, message);
    }
}

#[cfg(unix)]
#[test]
fn symlink_files_and_ancestors_are_rejected_without_writes() {
    use std::os::unix::fs::symlink;
    for path in [
        CONFIG,
        "Cargo.toml",
        "Cargo.lock",
        "src/main.rs",
        RECORD,
        CI,
    ] {
        let workspace = Workspace::new();
        let target = workspace.0.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        if target.exists() {
            fs::rename(&target, workspace.0.join("saved")).unwrap();
        }
        symlink(workspace.0.join("saved"), &target).unwrap();
        workspace.rejects(
            &["init"],
            if path == RECORD {
                "acme sync"
            } else {
                "symlink"
            },
        );
    }
    for directory in ["factory", "src", ".github", ".github/workflows"] {
        let workspace = Workspace::new();
        let target = workspace.0.join(directory);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        if target.exists() {
            fs::rename(&target, workspace.0.join("saved")).unwrap();
        } else {
            fs::create_dir(workspace.0.join("saved")).unwrap();
        }
        symlink(workspace.0.join("saved"), &target).unwrap();
        workspace.rejects(&["init"], "symlink");
    }
}

#[test]
fn directories_in_place_of_input_and_output_files_are_rejected_without_writes() {
    for path in [CONFIG, "Cargo.toml", "Cargo.lock", "src/main.rs", CI] {
        let workspace = Workspace::new();
        let target = workspace.0.join(path);
        if target.exists() {
            fs::remove_file(&target).unwrap();
        }
        fs::create_dir_all(target).unwrap();
        workspace.rejects(&["init"], "regular file");
    }
}
