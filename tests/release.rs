use acme::FactoryConfig;
use acme::render::{build_render_plan, render_to_directory_with_compiled_inputs, sync_repository};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const ACME_CARGO_CONFIG: &str = include_str!("fixtures/acme-cargo-config.toml");

fn release_document(settings: &str) -> String {
    FACTORY.replace(
        "[acme.modules.release]\nenabled = false",
        &format!("[acme.modules.release]\n{settings}"),
    )
}

#[test]
fn selected_release_config_is_typed_and_bounded() {
    let document = release_document(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"existing\"",
    );
    assert!(FactoryConfig::from_toml(&document).is_ok());
    let generated = release_document(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\"]",
    );
    assert!(FactoryConfig::from_toml(&generated).is_ok());
    for settings in [
        "enabled = true",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"",
        "enabled = true\nimplementation = \"other\"\nrelease_label = \"release\"\ndist_config = \"existing\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"\"\ndist_config = \"existing\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"${{ github.token }}\"\ndist_config = \"existing\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"existing\"\nbinary = \"demo\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"existing\"\ninclude = [\"LICENSE\"]",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"generated\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"generated\"\nbinary = \"demo\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = []",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\", \"LICENSE\"]",
        "enabled = false\nunknown = true",
    ] {
        assert!(
            FactoryConfig::from_toml(&release_document(settings)).is_err(),
            "{settings}"
        );
    }
    assert!(
        FactoryConfig::from_toml(&document.replace("profile = \"cli\"", "profile = \"library\""))
            .is_err()
    );
    let with_bypass = document.replace(
        "[acme.bootstrap]",
        "[acme.github.ruleset]\nbypass_actors = [{ actor_type = \"Team\", actor_id = 1, bypass_mode = \"always\" }]\n\n[acme.bootstrap]",
    );
    assert!(FactoryConfig::from_toml(&with_bypass).is_err());
    assert!(FactoryConfig::from_toml(&release_document("")).is_ok());
    let unchanged = FactoryConfig::from_toml(FACTORY).unwrap();
    assert_eq!(
        serde_json::to_value(&unchanged.modules.release).unwrap(),
        serde_json::json!({"enabled": false})
    );
}

#[test]
fn publication_and_targets_defaults_and_schema_match_the_bounded_contract() {
    let schema = serde_json::to_value(acme::config::factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (fields, valid) in [
        ("", true),
        ("publication_enabled = false", true),
        ("publication_enabled = true", true),
        ("publication_enabled = \"true\"", false),
        (
            "targets = [\"aarch64-apple-darwin\", \"x86_64-unknown-linux-gnu\"]",
            true,
        ),
        ("targets = []", false),
        (
            "targets = [\"x86_64-unknown-linux-gnu\", \"x86_64-unknown-linux-gnu\"]",
            false,
        ),
        ("targets = [\"wasm32-unknown-unknown\"]", false),
        ("targets = [1]", false),
    ] {
        let document = release_document(&format!(
            "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"\ndist_config = \"existing\"\n{fields}"
        ));
        let raw: toml::Value = toml::from_str(&document).unwrap();
        assert_eq!(
            FactoryConfig::from_toml(&document).is_ok(),
            valid,
            "{fields}"
        );
        assert_eq!(
            validator.is_valid(&serde_json::to_value(raw).unwrap()),
            valid,
            "{fields}"
        );
    }
    let config = config();
    assert!(!config.modules.release.publication_enabled());
    assert_eq!(config.modules.release.targets().len(), 5);
    for fields in [
        "publication_enabled = false",
        "targets = [\"x86_64-unknown-linux-gnu\"]",
    ] {
        let document = release_document(&format!(
            "enabled = true\nimplementation = \"rust_coordinated\"\n{fields}\n[acme.modules.release.rust_coordinated]\ncrates_io = true"
        ));
        let raw: toml::Value = toml::from_str(&document).unwrap();
        assert!(FactoryConfig::from_toml(&document).is_err());
        assert!(!validator.is_valid(&serde_json::to_value(raw).unwrap()));
    }
}

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = Self(std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-release-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir_all(&project.0).unwrap();
        project.write("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\nrust-version = \"1.85\"\npublish = false\n\n[package.metadata.dist]\ndist = true\n\n[profile.dist]\ninherits = \"release\"\n");
        project.write("src/main.rs", "fn main() {}\n");
        project.write(
            "Cargo.lock",
            "version = 4\n[[package]]\nname = \"demo\"\nversion = \"1.2.3\"\n",
        );
        project.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.85\"\n");
        project.write("LICENSE", "Reviewed license\n");
        project.write(
            "CHANGELOG.md",
            "# Changelog\n\n## 1.2.3\n\nRelease notes.\n",
        );
        project.write("dist-workspace.toml", DIST);
        project
    }

    fn new_fresh() -> Self {
        let project = Self::new();
        fs::remove_file(project.0.join("dist-workspace.toml")).unwrap();
        project.write("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\nrust-version = \"1.85\"\npublish = false\n\n[profile.dist]\ninherits = \"release\"\n");
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const DIST: &str = r#"[workspace]
    members = ["cargo:."]
    [dist]
    cargo-dist-version = "0.32.0"
    dist = true
    targets = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
    include = ["LICENSE"]
    auto-includes = false
    [dist.binaries]
    x86_64-unknown-linux-gnu = ["demo"]
    aarch64-unknown-linux-gnu = ["demo"]
    x86_64-apple-darwin = ["demo"]
    aarch64-apple-darwin = ["demo"]
    x86_64-pc-windows-msvc = ["demo"]
    "#;

fn config() -> FactoryConfig {
    config_with(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release: reviewed\"\ndist_config = \"existing\"",
    )
}

fn generated_config() -> FactoryConfig {
    config_with(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\"]",
    )
}

#[test]
fn selected_targets_render_and_sync_without_adopting_mismatched_existing_dist() {
    let mut config = generated_config();
    config.modules.release.targets = Some(vec![
        acme::config::ReleaseTarget::MacArm,
        acme::config::ReleaseTarget::LinuxX86,
    ]);
    config.modules.release.publication_enabled = Some(true);
    let project = Project::new_fresh();
    sync_repository(&config, &project.0, false).unwrap();
    sync_repository(&config, &project.0, true).unwrap();
    let dist: toml::Value =
        toml::from_str(&fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap())
            .unwrap();
    assert_eq!(
        dist["dist"]["targets"].as_array().unwrap(),
        &[
            toml::Value::String("x86_64-unknown-linux-gnu".into()),
            toml::Value::String("aarch64-apple-darwin".into()),
        ]
    );
    assert_eq!(dist["dist"]["binaries"].as_table().unwrap().len(), 2);
    let workflow =
        fs::read_to_string(project.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(
        workflow.contains("ACME_RELEASE_PUBLICATION_ENABLED: \"true\""),
        "{workflow}"
    );
    assert!(!workflow.contains("ACME_GITHUB_RELEASE_ENABLED"));
    assert!(
        workflow.contains(
            "ACME_RELEASE_TARGETS: '[\"x86_64-unknown-linux-gnu\",\"aarch64-apple-darwin\"]'"
        ),
        "{workflow}"
    );
    let labels: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(project.0.join(".github/labels.yml")).unwrap()).unwrap();
    assert_eq!(
        labels
            .iter()
            .filter(|label| label["name"] == "release: reviewed")
            .count(),
        1
    );

    let authored = Project::new();
    config.modules.release.dist_config = Some(acme::config::ReleaseDistConfig::Existing);
    config.modules.release.binary = None;
    config.modules.release.include.clear();
    let error = sync_repository(&config, &authored.0, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("targets must match"), "{error}");
    assert!(!authored.0.join(".github").exists());
    let mut selected: toml::Value = toml::from_str(DIST).unwrap();
    selected["dist"]["targets"] = dist["dist"]["targets"].clone();
    selected["dist"]["binaries"] = dist["dist"]["binaries"].clone();
    authored.write("dist-workspace.toml", &toml::to_string(&selected).unwrap());
    sync_repository(&config, &authored.0, false).unwrap();
    sync_repository(&config, &authored.0, true).unwrap();
}

#[test]
fn selected_release_label_does_not_duplicate_an_existing_label() {
    let mut config = generated_config();
    config.modules.release.release_label =
        Some(serde_json::from_value(serde_json::json!("task")).unwrap());
    let project = Project::new_fresh();
    sync_repository(&config, &project.0, false).unwrap();
    let labels: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(project.0.join(".github/labels.yml")).unwrap()).unwrap();
    assert_eq!(
        labels
            .iter()
            .filter(|label| label["name"] == "task")
            .count(),
        1
    );
}

#[cfg(unix)]
#[test]
fn changie_handoff_applies_comma_label_as_one_api_array_entry() {
    use std::os::unix::fs::PermissionsExt;
    let mut config = generated_config();
    let label = "release, reviewed";
    config.modules.release.release_label =
        Some(serde_json::from_value(serde_json::json!(label)).unwrap());
    config.modules.release_intent = Some(toml::from_str(
        "enabled = true\nimplementation = \"changie\"\n[changie]\nversion_files = [\"Cargo.toml:package.version\"]\nupdate_cargo_lock = false",
    ).unwrap());
    let project = Project::new_fresh();
    project.write(".changie.yaml", "changesDir: .changes\n");
    project.write("mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    sync_repository(&config, &project.0, false).unwrap();
    let workflow =
        fs::read_to_string(project.0.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(workflow.contains("id: prepare-release"));
    assert!(workflow.contains("labels: ''"));
    assert!(
        workflow.contains("RELEASE_LABEL: release, reviewed"),
        "{workflow}"
    );
    let step = workflow
        .split("      - name: Apply exact publisher release label\n")
        .nth(1)
        .unwrap();
    let script = step
        .split("        run: |\n")
        .nth(1)
        .unwrap()
        .lines()
        .map(|line| line.strip_prefix("          ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    project.write(
        "bin/gh",
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$CAPTURE_ARGS\"\ncat > \"$CAPTURE_BODY\"\n",
    );
    fs::set_permissions(project.0.join("bin/gh"), fs::Permissions::from_mode(0o755)).unwrap();
    let output = std::process::Command::new("bash")
        .args(["-c", &script])
        .env(
            "PATH",
            format!(
                "{}:{}",
                project.0.join("bin").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env("RELEASE_LABEL", label)
        .env("RELEASE_PR", "281")
        .env("GH_REPO", "owner/project")
        .env("CAPTURE_ARGS", project.0.join("args"))
        .env("CAPTURE_BODY", project.0.join("body"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("body")).unwrap()).unwrap();
    assert_eq!(body, serde_json::json!({"labels": [label]}));
    assert_eq!(
        fs::read_to_string(project.0.join("args")).unwrap(),
        "api --method POST repos/owner/project/issues/281/labels --input -\n"
    );
}

#[test]
fn generated_release_preserves_acme_cargo_config_through_render_init_and_check() {
    let project = Project::new_fresh();
    let cargo_config = ACME_CARGO_CONFIG;
    project.write(".cargo/config.toml", cargo_config);
    let config = generated_config();
    project.write(
        "approved.toml",
        &toml::to_string(&std::collections::BTreeMap::from([("acme", &config)])).unwrap(),
    );
    let destination = project.0.join("rendered");
    render_to_directory_with_compiled_inputs(&config, &project.0, &destination, None).unwrap();
    let dist: toml::Value =
        toml::from_str(&fs::read_to_string(destination.join("dist-workspace.toml")).unwrap())
            .unwrap();
    assert_eq!(dist["dist"]["dist"].as_bool(), Some(true));
    acme::render::init_repository(&project.0, std::path::Path::new("approved.toml")).unwrap();
    sync_repository(&config, &project.0, true).unwrap();
    assert_eq!(
        fs::read_to_string(project.0.join(".cargo/config.toml")).unwrap(),
        cargo_config
    );
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(project.0.join("Cargo.toml")).unwrap()).unwrap();
    assert_eq!(manifest["package"]["publish"].as_bool(), Some(false));
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert!(
        !record["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == ".cargo/config.toml")
    );
}

#[test]
fn release_cargo_config_rejects_unsupported_overrides_before_writes() {
    for config in [config(), generated_config()] {
        for (path, text) in [
            (".cargo/config", ""),
            (
                ".cargo/config.toml",
                "[build]\nrustflags = [\"--cfg=custom\"]\n",
            ),
            (
                ".cargo/config.toml",
                "[build]\nrustc-wrapper = \"wrapper\"\n",
            ),
            (".cargo/config.toml", "[build]\njobs = 0\n"),
            (".cargo/config.toml", "[build]\njobs = true\n"),
            (".cargo/config.toml", "[alias]\nb = \"!custom-command\"\n"),
            (".cargo/config.toml", "[net]\nretry = -1\n"),
            (".cargo/config.toml", "[net]\nretry = true\n"),
            (".cargo/config.toml", "[env]\nCUSTOM = \"value\"\n"),
            (
                ".cargo/config.toml",
                "[source.crates-io]\nreplace-with = \"custom\"\n",
            ),
            (
                ".cargo/config.toml",
                "[target.x86_64-unknown-linux-gnu]\nlinker = \"custom\"\n",
            ),
            (
                ".cargo/config.toml",
                "[target.x86_64-unknown-linux-gnu]\nrunner = \"custom\"\n",
            ),
            (".cargo/config.toml", "[target.aarch64-apple-darwin]\n"),
            (".cargo/config.toml", "[build\n"),
        ] {
            let project = if config.modules.release.dist_config
                == Some(acme::config::ReleaseDistConfig::Generated)
            {
                Project::new_fresh()
            } else {
                Project::new()
            };
            project.write(".cargo/config.toml", ACME_CARGO_CONFIG);
            project.write(path, text);
            let destination = project.0.join("rendered");
            let error =
                render_to_directory_with_compiled_inputs(&config, &project.0, &destination, None)
                    .unwrap_err()
                    .to_string();
            assert!(error.contains("release preflight"), "{path}: {error}");
            assert!(!destination.exists());
            assert!(sync_repository(&config, &project.0, false).is_err());
            assert!(!project.0.join("factory/managed-files.json").exists());
            assert!(!project.0.join(".github").exists());
        }
    }
}

fn config_with(release_settings: &str) -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(&release_document(release_settings)).unwrap();
    config.toolchain.acme.bootstrap = false;
    config.toolchain.acme.target_version = env!("CARGO_PKG_VERSION").into();
    config.modules.intake.enabled = false;
    config.modules.spec.enabled = false;
    config.modules.build_cloud.enabled = false;
    config.modules.intake.workflow_enabled = false;
    config.modules.build_cloud.workflow_enabled = false;
    config.modules.build_cloud.assignment_enabled = false;
    config.modules.ci.commands = vec!["cargo test --locked".into()];
    config.modules.ci.step_names = vec!["Tests".into()];
    config
}

#[test]
fn release_inventory_is_exact_and_sync_removal_preserves_authored_inputs() {
    let project = Project::new();
    let mut config = config();
    let plan = build_render_plan(&config).unwrap();
    let paths: Vec<_> = plan
        .outputs
        .iter()
        .filter(|output| output.module == "github-release-execution")
        .map(|output| output.path)
        .collect();
    assert_eq!(
        paths,
        [
            ".github/acme/release.py",
            ".github/workflows/acme-release.yml"
        ]
    );
    sync_repository(&config, &project.0, false).unwrap();
    let workflow = fs::read_to_string(project.0.join(paths[1])).unwrap();
    assert!(workflow.contains("\"release: reviewed\""));
    assert!(workflow.contains("\"tylerbutler/acme\""));
    assert!(!workflow.contains("__ACME_"));
    assert!(
        !sync_repository(&config, &project.0, true)
            .unwrap()
            .metadata_changed
    );
    assert!(
        sync_repository(&config, &project.0, false)
            .unwrap()
            .creates
            .is_empty()
    );
    project.write(paths[0], "# owner modification\n");
    config.modules.release.enabled = false;
    assert!(
        sync_repository(&config, &project.0, false)
            .unwrap_err()
            .to_string()
            .contains("modified owned")
    );
    let helper = include_bytes!("../modules/github-release-execution/assets/release.py");
    fs::write(project.0.join(paths[0]), helper).unwrap();
    sync_repository(&config, &project.0, false).unwrap();
    for path in paths {
        assert!(!project.0.join(path).exists());
    }
    assert_eq!(
        fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap(),
        DIST
    );
    assert!(project.0.join("LICENSE").is_file());
    assert!(project.0.join("CHANGELOG.md").is_file());
}

fn assert_no_render(project: &Project, expected: &str) {
    let destination = project.0.join("rendered");
    let error = render_to_directory_with_compiled_inputs(&config(), &project.0, &destination, None)
        .unwrap_err()
        .to_string();
    assert!(error.contains(expected), "{error}");
    assert!(!destination.exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn incompatible_project_inputs_fail_before_writes() {
    for (path, text, expected) in [
        (
            "Cargo.lock",
            "version = 4\n[[package]]\nname = \"demo\"\nversion = \"1.2.2\"\n",
            "lock",
        ),
        (
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"stable\"\n",
            "toolchain",
        ),
        (
            "dist-workspace.toml",
            "[dist]\ncargo-dist-version = \"0.31.0\"\n",
            "0.32.0",
        ),
        (
            ".github/workflows/other.yml",
            "steps:\n  - run: gh release create v1\n",
            "publisher",
        ),
    ] {
        let project = Project::new();
        project.write(path, text);
        assert_no_render(&project, expected);
    }
}

#[test]
fn unowned_output_conflict_blocks_all_sync_writes() {
    let project = Project::new();
    project.write(".github/acme/release.py", "# project owned\n");
    let error = sync_repository(&config(), &project.0, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("conflicting unowned file"), "{error}");
    assert!(!project.0.join(".github/workflows/ci.yml").exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[cfg(unix)]
#[test]
fn release_inputs_reject_symlinks() {
    use std::os::unix::fs::symlink;
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "LICENSE",
        "dist-workspace.toml",
        ".cargo/config.toml",
        ".cargo",
    ] {
        let project = Project::new();
        project.write(".cargo/config.toml", ACME_CARGO_CONFIG);
        let original = project.0.join(path);
        let moved = project.0.join("authored-input");
        fs::rename(&original, &moved).unwrap();
        symlink(&moved, &original).unwrap();
        assert_no_render(&project, "symlink");
    }
}

#[test]
fn release_init_copies_config_but_never_adopts_project_owned_inputs() {
    let project = Project::new();
    project.write(".cargo/config.toml", ACME_CARGO_CONFIG);
    let config = config();
    let document = toml::to_string(&std::collections::BTreeMap::from([("acme", &config)])).unwrap();
    project.write("approved.toml", &document);
    acme::render::init_repository(&project.0, std::path::Path::new("approved.toml")).unwrap();
    assert_eq!(
        fs::read_to_string(project.0.join("factory/factory.toml")).unwrap(),
        document
    );
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "LICENSE",
        "dist-workspace.toml",
        ".cargo/config.toml",
    ] {
        assert!(project.0.join(path).is_file());
        assert!(
            !record["entries"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"] == path)
        );
    }
    assert!(
        !sync_repository(&config, &project.0, true)
            .unwrap()
            .metadata_changed
    );
}

#[test]
fn unsupported_release_init_leaves_config_and_outputs_unwritten() {
    let project = Project::new();
    fs::remove_file(project.0.join("Cargo.lock")).unwrap();
    let config = config();
    project.write(
        "approved.toml",
        &toml::to_string(&std::collections::BTreeMap::from([("acme", &config)])).unwrap(),
    );
    assert!(
        acme::render::init_repository(&project.0, std::path::Path::new("approved.toml")).is_err()
    );
    assert!(!project.0.join("factory").exists());
    assert!(!project.0.join(".github").exists());
}

#[test]
fn metadata_dist_format_does_not_require_acme_config_and_preserves_bytes() {
    let project = Project::new();
    fs::remove_file(project.0.join("dist-workspace.toml")).unwrap();
    let cargo = fs::read_to_string(project.0.join("Cargo.toml"))
        .unwrap()
        .replace(
            "\n[package.metadata.dist]\ndist = true\n",
            &format!(
                "\n[package.metadata.dist]\n{}",
                DIST.split_once("[dist]\n")
                    .unwrap()
                    .1
                    .replace("[dist.binaries]", "[package.metadata.dist.binaries]")
            ),
        );
    project.write("Cargo.toml", &cargo);
    sync_repository(&config(), &project.0, false).unwrap();
    assert_eq!(
        fs::read_to_string(project.0.join("Cargo.toml")).unwrap(),
        cargo
    );
}

#[test]
fn all_license_files_must_be_explicit_and_archive_names_must_not_collide() {
    let project = Project::new();
    project.write("LICENSE-OTHER", "Another license\n");
    assert_no_render(&project, "every project license");
    project.write(
        "dist-workspace.toml",
        &DIST.replace("[\"LICENSE\"]", "[\"LICENSE\", \"LICENSE-OTHER\"]"),
    );
    project.write("src/bin/developer.rs", "fn main() {}\n");
    render_to_directory_with_compiled_inputs(
        &config(),
        &project.0,
        &project.0.join("accepted"),
        None,
    )
    .unwrap();
    project.write(
        "dist-workspace.toml",
        &DIST
            .replace("[\"LICENSE\"]", "[\"LICENSE\", \"LICENSE-OTHER\"]")
            .replace("[\"demo\"]", "[\"developer\", \"demo\"]"),
    );
    assert_no_render(&project, "one identical selected release binary");
}

#[test]
fn cli_release_render_sync_and_check_are_local_and_idempotent() {
    let project = Project::new();
    project.write(
        "approved.toml",
        &toml::to_string(&std::collections::BTreeMap::from([("acme", config())])).unwrap(),
    );
    for args in [
        vec![
            "render",
            "--config",
            "approved.toml",
            "--output",
            "render-one",
        ],
        vec![
            "render",
            "--config",
            "approved.toml",
            "--output",
            "render-two",
        ],
        vec!["sync", "--config", "approved.toml"],
        vec!["sync", "--config", "approved.toml"],
        vec!["sync", "--config", "approved.toml", "--check"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&project.0)
            .env("PATH", "")
            .args(&args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for path in [
        ".github/workflows/acme-release.yml",
        ".github/acme/release.py",
    ] {
        let first = fs::read(project.0.join("render-one").join(path)).unwrap();
        assert_eq!(
            first,
            fs::read(project.0.join("render-two").join(path)).unwrap()
        );
        assert_eq!(first, fs::read(project.0.join(path)).unwrap());
    }
    assert_eq!(
        fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap(),
        DIST
    );
}

#[test]
fn unsupported_dist_shapes_and_package_overrides_fail_locally() {
    for (from, to, expected) in [
        (
            "auto-includes = false",
            "auto-includes = true",
            "auto-includes",
        ),
        (
            "include = [\"LICENSE\"]",
            "include = [\"src\"]",
            "regular file",
        ),
        (
            "include = [\"LICENSE\"]",
            "include = [\"LICENSE\", \"../outside\"]",
            "safe relative",
        ),
        (
            "x86_64-pc-windows-msvc = [\"demo\"]",
            "",
            "all selected targets",
        ),
        (
            "aarch64-apple-darwin = [\"demo\"]",
            "aarch64-apple-darwin = [\"other\"]",
            "one identical",
        ),
        (
            "cargo-dist-version = \"0.32.0\"",
            "cargo-dist-version = \"0.32.0\"\nfuture-unknown = true",
            "unsupported cargo-dist setting",
        ),
        (
            "include = [\"LICENSE\"]",
            "include = [\"LICENSE\"]\nfeatures = [\"custom\"]",
            "custom build",
        ),
    ] {
        let project = Project::new();
        project.write("dist-workspace.toml", &DIST.replace(from, to));
        assert_no_render(&project, expected);
    }
    let project = Project::new();
    let manifest = fs::read_to_string(project.0.join("Cargo.toml")).unwrap();
    project.write(
        "Cargo.toml",
        &manifest.replace("dist = true", "dist = true\nall-features = true"),
    );
    assert_no_render(&project, "custom features");
}

#[test]
fn release_template_injection_remains_literal_and_repository_identity_is_bounded() {
    let project = Project::new();
    let mut config = config();
    let label = "release: \"quoted\" __ACME_REPOSITORY__";
    config.modules.release.release_label = Some(label.to_owned().try_into().unwrap());
    sync_repository(&config, &project.0, false).unwrap();
    let workflow =
        fs::read_to_string(project.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(workflow.contains(&serde_json::to_string(label).unwrap()));
    config.repository = "${{ github.repository }}".into();
    let destination = project.0.join("rejected");
    assert!(
        render_to_directory_with_compiled_inputs(&config, &project.0, &destination, None).is_err()
    );
    assert!(!destination.exists());
}

#[test]
fn binary_discovery_ignores_regular_non_rust_files() {
    let project = Project::new();
    project.write(
        "src/bin/README.md",
        "Cargo ignores this regular documentation file.\n",
    );
    render_to_directory_with_compiled_inputs(
        &config(),
        &project.0,
        &project.0.join("rendered"),
        None,
    )
    .unwrap();
}

#[cfg(unix)]
#[test]
fn binary_discovery_rejects_symlink_candidates_even_when_not_selected() {
    let project = Project::new();
    fs::create_dir_all(project.0.join("src/bin")).unwrap();
    std::os::unix::fs::symlink("../main.rs", project.0.join("src/bin/developer.rs")).unwrap();
    assert_no_render(&project, "symlink");
}

#[test]
fn package_local_archive_inputs_override_workspace_defaults() {
    let project = Project::new();
    project.write(
        "dist-workspace.toml",
        &DIST
            .replace("auto-includes = false", "")
            .replace("include = [\"LICENSE\"]", ""),
    );
    let cargo = fs::read_to_string(project.0.join("Cargo.toml"))
        .unwrap()
        .replace(
            "[package.metadata.dist]\ndist = true\n",
            "[package.metadata.dist]\ndist = true\nauto-includes = false\ninclude = [\"LICENSE\"]\n",
        );
    project.write("Cargo.toml", &cargo);
    render_to_directory_with_compiled_inputs(
        &config(),
        &project.0,
        &project.0.join("rendered"),
        None,
    )
    .unwrap();
}

struct Remote {
    gate: Result<Vec<serde_json::Value>, acme::GitHubError>,
    rulesets: Result<Vec<serde_json::Value>, acme::GitHubError>,
    ruleset_detail: Result<Vec<serde_json::Value>, acme::GitHubError>,
    reads: std::cell::Cell<usize>,
}

impl Remote {
    fn clean(gate: Result<Vec<serde_json::Value>, acme::GitHubError>) -> Self {
        Self {
            gate,
            rulesets: Ok(vec![serde_json::json!([
                {"id": 1, "target": "branch", "enforcement": "active"}
            ])]),
            ruleset_detail: Ok(vec![serde_json::json!({
                "id": 1,
                "name": "main",
                "target": "branch",
                "enforcement": "active",
                "bypass_actors": [],
                "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
                "rules": []
            })]),
            reads: std::cell::Cell::new(0),
        }
    }
}

impl acme::GitHubTransport for Remote {
    fn get(&self, endpoint: &str) -> Result<Vec<serde_json::Value>, acme::GitHubError> {
        self.reads.set(self.reads.get() + 1);
        if endpoint.ends_with("/actions/variables?per_page=100") {
            return self.gate.clone();
        }
        if endpoint == "repos/tylerbutler/acme" {
            return Ok(vec![serde_json::json!({
                "id": 123, "full_name": "tylerbutler/acme", "default_branch": "main",
                "allow_squash_merge": true, "allow_merge_commit": false, "allow_rebase_merge": false
            })]);
        }
        if endpoint.ends_with("/rulesets?includes_parents=true&per_page=100") {
            return self.rulesets.clone();
        }
        if endpoint.ends_with("/rulesets/1") {
            return self.ruleset_detail.clone();
        }
        Err(acme::GitHubError::ApiFailure)
    }

    fn write(
        &self,
        _: acme::GitHubMethod,
        _: &str,
        _: &serde_json::Value,
    ) -> Result<(), acme::GitHubError> {
        panic!("release doctor must never write")
    }
}

#[test]
fn release_doctor_reports_exact_bytes_inactive_gate_and_assurance_without_writes() {
    let project = Project::new();
    let config = config();
    sync_repository(&config, &project.0, false).unwrap();
    let remote = Remote::clean(Ok(vec![
        serde_json::json!({"total_count":0, "variables":[]}),
    ]));
    let report = acme::run_doctor(&config, &project.0, &remote);
    assert!(
        report
            .checks
            .iter()
            .filter(|check| check.id.starts_with("local."))
            .all(|check| check.passed),
        "{report}"
    );
    let checks: Vec<_> = report
        .checks
        .iter()
        .filter(|check| check.id.starts_with("local.release"))
        .collect();
    assert_eq!(checks.len(), 4);
    assert!(checks.iter().all(|check| check.passed), "{report}");
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == "github.release.gate"
                && check.passed
                && check.observed.contains("inactive"))
    );
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == "github.release.ruleset-bypass" && check.passed),
        "{report}"
    );
    assert!(
        report
            .unverified
            .iter()
            .any(|check| check.id == "release.assurance")
    );
    assert!(
        report
            .unverified
            .iter()
            .any(|check| check.id == "github.release.activation-policy")
    );
    let before = remote.reads.get();
    assert!(!acme::run_doctor_fix(&config, &project.0, &remote, None).is_success());
    assert_eq!(remote.reads.get(), before);
    project.write(".github/acme/release.py", "# changed\n");
    let report = acme::run_doctor(&config, &project.0, &remote);
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id.ends_with("/release.py") && !check.passed)
    );
}

#[test]
fn release_doctor_enforces_explicit_empty_bypass_actors_with_admin_visibility() {
    let project = Project::new();
    let config = config();
    sync_repository(&config, &project.0, false).unwrap();
    for (detail, expected) in [
        (
            serde_json::json!({
                "id": 1, "name": "main", "target": "branch", "enforcement": "active",
                "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
                "rules": []
            }),
            "omitted bypass_actors",
        ),
        (
            serde_json::json!({
                "id": 1, "name": "main", "target": "branch", "enforcement": "active",
                "bypass_actors": [{"actor_type": "RepositoryRole", "actor_id": 5, "bypass_mode": "always"}],
                "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
                "rules": []
            }),
            "permits 1 bypass actor",
        ),
    ] {
        let mut remote = Remote::clean(Ok(vec![
            serde_json::json!({"total_count":0, "variables":[]}),
        ]));
        remote.ruleset_detail = Ok(vec![detail]);
        let report = acme::run_doctor(&config, &project.0, &remote);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "github.release.ruleset-bypass"
                    && !check.passed
                    && check.observed.contains(expected)),
            "{report}"
        );
    }
    let mut remote = Remote::clean(Ok(vec![
        serde_json::json!({"total_count":0, "variables":[]}),
    ]));
    remote.rulesets = Ok(vec![serde_json::json!([])]);
    let report = acme::run_doctor(&config, &project.0, &remote);
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == "github.release.ruleset-bypass"
                && !check.passed
                && check.observed.contains("no active branch ruleset")),
        "{report}"
    );
}

#[test]
fn release_doctor_uses_factory_activation_not_repository_variables() {
    let project = Project::new();
    for gate in [
        Err(acme::GitHubError::AuthenticationRequired),
        Ok(vec![serde_json::json!({"total_count":2,"variables":[]})]),
        Ok(vec![serde_json::json!({"total_count":2,"variables":[
            {"name":"ACME_GITHUB_RELEASE_ENABLED","value":"true"},
            {"name":"ACME_GITHUB_RELEASE_ENABLED","value":"false"}
        ]})]),
    ] {
        let mut config = config_with(
            "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release: reviewed\"\ndist_config = \"existing\"\npublication_enabled = true",
        );
        let remote = Remote::clean(gate);
        let report = acme::run_doctor(&config, &project.0, &remote);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "github.release.gate"
                    && check.passed
                    && check.observed.contains("ACTIVE")),
            "{report}"
        );
        config.modules.release.publication_enabled = Some(false);
        let report = acme::run_doctor(&config, &project.0, &remote);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "github.release.gate"
                    && check.passed
                    && check.observed.contains("inactive")),
            "{report}"
        );
    }
}

#[test]
fn generated_dist_config_renders_syncs_detects_drift_and_removes_cleanly() {
    let project = Project::new_fresh();
    let mut config = generated_config();
    let plan = build_render_plan(&config).unwrap();
    let paths: Vec<_> = plan
        .outputs
        .iter()
        .filter(|output| output.module == "github-release-execution")
        .map(|output| output.path)
        .collect();
    assert_eq!(
        paths,
        [
            ".github/acme/release.py",
            ".github/workflows/acme-release.yml",
            "dist-workspace.toml",
        ]
    );
    let destination = project.0.join("rendered");
    render_to_directory_with_compiled_inputs(&config, &project.0, &destination, None).unwrap();
    let rendered_dist = fs::read_to_string(destination.join("dist-workspace.toml")).unwrap();
    assert!(rendered_dist.contains("cargo-dist-version = \"0.32.0\""));
    assert!(rendered_dist.contains("include = [\"LICENSE\"]"));
    assert!(rendered_dist.contains("x86_64-unknown-linux-gnu = [\"demo\"]"));
    assert!(!rendered_dist.contains("__ACME_"));
    assert!(!project.0.join("dist-workspace.toml").exists());

    sync_repository(&config, &project.0, false).unwrap();
    assert_eq!(
        fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap(),
        rendered_dist
    );
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert!(
        record["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == "dist-workspace.toml")
    );
    assert!(
        !sync_repository(&config, &project.0, true)
            .unwrap()
            .metadata_changed
    );

    let remote = Remote::clean(Ok(vec![
        serde_json::json!({"total_count":0, "variables":[]}),
    ]));
    let report = acme::run_doctor(&config, &project.0, &remote);
    let release_checks: Vec<_> = report
        .checks
        .iter()
        .filter(|check| check.id.starts_with("local.release"))
        .collect();
    assert_eq!(release_checks.len(), 5);
    assert!(release_checks.iter().all(|check| check.passed), "{report}");

    project.write("dist-workspace.toml", "# manual edit\n");
    let drift_report = acme::run_doctor(&config, &project.0, &remote);
    assert!(
        drift_report
            .checks
            .iter()
            .any(|check| check.id == "local.release.bytes.dist-workspace.toml" && !check.passed)
    );
    config.modules.release.enabled = false;
    assert!(
        sync_repository(&config, &project.0, false)
            .unwrap_err()
            .to_string()
            .contains("modified owned")
    );
    project.write("dist-workspace.toml", &rendered_dist);
    sync_repository(&config, &project.0, false).unwrap();
    for path in paths {
        assert!(!project.0.join(path).exists(), "{path} should be removed");
    }
    assert!(project.0.join("LICENSE").is_file());
    assert!(project.0.join("CHANGELOG.md").is_file());
}

#[test]
fn generated_dist_config_adopts_exact_bytes_and_rejects_conflicts_and_metadata_dist() {
    let project = Project::new_fresh();
    let config = generated_config();
    project.write("dist-workspace.toml", "# custom unowned dist\n");
    let conflict = sync_repository(&config, &project.0, false)
        .unwrap_err()
        .to_string();
    assert!(conflict.contains("conflicting unowned file"), "{conflict}");
    assert!(!project.0.join("factory/managed-files.json").exists());

    let destination = project.0.join("rendered");
    render_to_directory_with_compiled_inputs(&config, &project.0, &destination, None).unwrap();
    let exact = fs::read_to_string(destination.join("dist-workspace.toml")).unwrap();
    project.write("dist-workspace.toml", &exact);
    let summary = sync_repository(&config, &project.0, false).unwrap();
    assert!(
        !summary
            .creates
            .iter()
            .any(|path| path == "dist-workspace.toml")
    );
    assert!(
        !summary
            .updates
            .iter()
            .any(|path| path == "dist-workspace.toml")
    );
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert!(
        record["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == "dist-workspace.toml")
    );

    let metadata_project = Project::new_fresh();
    let cargo = fs::read_to_string(metadata_project.0.join("Cargo.toml")).unwrap()
        + "\n[package.metadata.dist]\ndist = true\n";
    metadata_project.write("Cargo.toml", &cargo);
    let metadata_error = render_to_directory_with_compiled_inputs(
        &config,
        &metadata_project.0,
        &metadata_project.0.join("out"),
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(
        metadata_error.contains("forbids [package.metadata.dist]"),
        "{metadata_error}"
    );

    let no_profile = Project::new_fresh();
    no_profile.write(
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\nrust-version = \"1.85\"\npublish = false\n",
    );
    let profile_error = render_to_directory_with_compiled_inputs(
        &config,
        &no_profile.0,
        &no_profile.0.join("out"),
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(profile_error.contains("[profile.dist]"), "{profile_error}");
}

#[test]
fn switching_from_generated_to_existing_dist_config_requires_manual_handoff() {
    let project = Project::new_fresh();
    let generated = generated_config();
    sync_repository(&generated, &project.0, false).unwrap();
    let before = fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap();

    let existing = config();
    let error = sync_repository(&existing, &project.0, false)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("hand off or remove dist-workspace.toml"),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(project.0.join("dist-workspace.toml")).unwrap(),
        before
    );
}
