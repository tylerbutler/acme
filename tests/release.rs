use acme::FactoryConfig;
use acme::render::{build_render_plan, render_to_directory_with_compiled_inputs, sync_repository};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("../factory/factory.toml");

fn release_document(settings: &str) -> String {
    FACTORY.replace(
        "[acme.modules.release]\nenabled = false",
        &format!("[acme.modules.release]\n{settings}"),
    )
}

#[test]
fn selected_release_config_is_typed_and_bounded() {
    let document = release_document(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"",
    );
    assert!(FactoryConfig::from_toml(&document).is_ok());
    for settings in [
        "enabled = true",
        "enabled = true\nimplementation = \"other\"\nrelease_label = \"release\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"${{ github.token }}\"",
        "enabled = false\nunknown = true",
    ] {
        assert!(FactoryConfig::from_toml(&release_document(settings)).is_err());
    }
    assert!(
        FactoryConfig::from_toml(&document.replace("profile = \"cli\"", "profile = \"library\""))
            .is_err()
    );
    assert!(FactoryConfig::from_toml(&release_document("")).is_ok());
    let unchanged = FactoryConfig::from_toml(FACTORY).unwrap();
    assert_eq!(
        serde_json::to_value(&unchanged.modules.release).unwrap(),
        serde_json::json!({"enabled": false})
    );
}

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = Self(std::env::temp_dir().join(format!(
            "acme-release-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir_all(&project.0).unwrap();
        project.write("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\nrust-version = \"1.85\"\npublish = false\n\n[package.metadata.dist]\ndist = true\n");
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
    let mut config = FactoryConfig::from_toml(&release_document(
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release: reviewed\"",
    ))
    .unwrap();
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
    for path in ["Cargo.toml", "Cargo.lock", "LICENSE", "dist-workspace.toml"] {
        let project = Project::new();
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
        .replace("\n[package.metadata.dist]\ndist = true\n", "")
        + "\n[package.metadata.dist]\n"
        + &DIST
            .split_once("[dist]\n")
            .unwrap()
            .1
            .replace("[dist.binaries]", "[package.metadata.dist.binaries]");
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
            "all five targets",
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
    let cargo = fs::read_to_string(project.0.join("Cargo.toml")).unwrap()
        + "\nauto-includes = false\ninclude = [\"LICENSE\"]\n";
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
    reads: std::cell::Cell<usize>,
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
    let remote = Remote {
        gate: Ok(vec![serde_json::json!({"total_count":0, "variables":[]})]),
        reads: std::cell::Cell::new(0),
    };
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
fn release_doctor_never_treats_unknown_gate_as_inactive() {
    let project = Project::new();
    let config = config();
    for gate in [
        Err(acme::GitHubError::AuthenticationRequired),
        Ok(vec![serde_json::json!({"total_count":2,"variables":[]})]),
        Ok(vec![serde_json::json!({"total_count":2,"variables":[
            {"name":"ACME_GITHUB_RELEASE_ENABLED","value":"true"},
            {"name":"ACME_GITHUB_RELEASE_ENABLED","value":"false"}
        ]})]),
    ] {
        let report = acme::run_doctor(
            &config,
            &project.0,
            &Remote {
                gate,
                reads: std::cell::Cell::new(0),
            },
        );
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "github.release.gate" && !check.passed),
            "{report}"
        );
    }
}
