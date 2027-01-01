use acme::{FactoryConfig, config::factory_schema};
use acme::{
    GitHubError, GitHubTransport, run_doctor_fix_with_compiled_inputs,
    run_doctor_with_compiled_inputs,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
static NEXT_PROJECT: AtomicU64 = AtomicU64::new(0);

struct TempProject(PathBuf);

impl TempProject {
    fn new() -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-release-intent-{}-{}",
            std::process::id(),
            NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn base_factory() -> String {
    let mut doc: toml::Value = toml::from_str(FACTORY).expect("factory fixture should parse");
    doc["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    doc["acme"]["modules"]["build_cloud"]["enabled"] = false.into();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    toml::to_string(&doc).expect("factory fixture should serialize")
}

fn changie_config(enabled: bool, runner: &str) -> String {
    format!(
        "{}

[acme.modules.release_intent]
enabled = {enabled}
implementation = \"changie\"
runs_on = \"{runner}\"
",
        base_factory()
    )
}

fn trellis_config() -> String {
    format!(
        "{}

[acme.modules.release_intent]
enabled = true
implementation = \"trellis\"
",
        base_factory()
    )
}

fn assert_schema_matches_parser(input: &str) {
    let raw: toml::Value = toml::from_str(input).expect("case should be valid TOML");
    let instance = serde_json::to_value(raw).unwrap();
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert_eq!(
        FactoryConfig::from_toml(input).is_ok(),
        validator.is_valid(&instance),
        "parser and schema disagree for:\n{input}"
    );
}

fn render(config_text: &str, root: &Path, destination: &Path) -> Result<(), String> {
    let config = FactoryConfig::from_toml(config_text).map_err(|error| error.to_string())?;
    acme::render::render_to_directory_with_compiled_inputs(&config, root, destination, None)
        .map_err(|error| error.to_string())
}

fn unmanaged(config_text: &str) -> String {
    let mut document: toml::Value = toml::from_str(config_text).unwrap();
    document["acme"]["modules"]["toolchain"]["enabled"] = false.into();
    toml::to_string(&document).unwrap()
}

fn sync(config_text: &str, root: &Path, check: bool) -> Result<acme::render::SyncReport, String> {
    let config = FactoryConfig::from_toml(config_text).map_err(|error| error.to_string())?;
    acme::render::sync_repository(&config, root, check).map_err(|error| error.to_string())
}

fn changie_project(project: &TempProject, mise_name: &str, mise_contents: &str) {
    project.write(
        ".changie.yaml",
        "changesDir: .changes\nunreleasedDir: unreleased\nreplacements:\n  - path: Cargo.toml\n    find: '(?m)^version = \"[^\"]*\"'\n    replace: 'version = \"{{.VersionNoPrefix}}\"'\n",
    );
    project.write(
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"1.0.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    );
    project.write(
        "Cargo.lock",
        "version=4\n[[package]]\nname='fixture'\nversion='1.0.0'\n",
    );
    project.write("src/main.rs", "fn main() {}\n");
    project.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel='1.88'\ncomponents=['rustfmt','clippy']\n",
    );
    project.write(mise_name, mise_contents);
}

fn assert_workflow_pins(workflow: &str) {
    let pins: Vec<_> = workflow
        .lines()
        .filter_map(|line| {
            let (_, reference) = line.split_once("uses:")?;
            let reference = reference.trim();
            let (action, ratchet) = reference.split_once("# ratchet:")?;
            let (_, sha) = action.rsplit_once('@')?;
            Some((sha.trim(), ratchet.trim()))
        })
        .collect();
    assert!(!pins.is_empty(), "workflow must have pinned actions");
    for (sha, ratchet) in pins {
        assert_eq!(sha.len(), 40, "action reference must use a full SHA: {sha}");
        assert!(
            sha.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "action reference must use a hexadecimal SHA: {sha}"
        );
        assert!(
            !ratchet.is_empty(),
            "action reference needs a ratchet comment"
        );
    }
}

#[test]
fn sync_migrates_old_guidance_and_preserves_user_comments_and_table_options() {
    let project = TempProject::new();
    let original = "[tools]\n# My comment\n# Managed by Acme. Edit acme.modules.release_intent.settings.changie in the factory config (default: factory/factory.toml).\nchangie = { version = '1.26.0', source = 'keep' } # keep\n";
    changie_project(&project, "mise.toml", original);
    let config = changie_config(true, "ubuntu-24.04");
    sync(&config, &project.0, false).unwrap();
    let record_path = project.0.join("factory/managed-files.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 2);
    record["settings"][0]["last_value"] = "1.26.0".into();
    fs::write(&record_path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    project.write("mise.toml", original);
    assert!(!sync(&config, &project.0, true).unwrap().is_clean());
    assert_eq!(
        fs::read_to_string(project.0.join("mise.toml")).unwrap(),
        original
    );
    sync(&config, &project.0, false).unwrap();
    let managed = fs::read_to_string(project.0.join("mise.toml")).unwrap();
    assert!(!managed.contains("acme.modules.release_intent.settings"));
    assert!(managed.contains("# My comment\n"));
    assert!(managed.contains("version = '1.27.0', source = 'keep' } # keep"));
    assert!(sync(&config, &project.0, true).unwrap().is_clean());
    sync(&base_factory(), &project.0, false).unwrap();
    assert_eq!(fs::read_to_string(project.0.join("mise.toml")).unwrap(),
        original.replace("# Managed by Acme. Edit acme.modules.release_intent.settings.changie in the factory config (default: factory/factory.toml).\n", "").replace("1.26.0", "1.27.0"));
}

#[test]
fn project_verify_mismatch_does_not_block_managed_changes() {
    let project = TempProject::new();
    let config = format!(
        "{}\n{}",
        base_factory(),
        r#"
    [[acme.settings]]
    file = "other.toml"
    key = 'tools."npm:a.b"'
    mode = "managed"
    value = [1, 2.5, true]
    [[acme.settings]]
    file = "other.toml"
    key = "tools.keep"
    mode = "verify"
    value = false
    "#
    );
    project.write("other.toml", "[tools]\nkeep = true\n");
    let result = sync(&config, &project.0, false);
    assert!(result.unwrap_err().contains("verify mismatch"));
    let text = fs::read_to_string(project.0.join("other.toml")).unwrap();
    assert!(text.contains("keep = true"));
    assert_eq!(text.matches("# Managed by Acme").count(), 1);
    assert!(!sync(&config, &project.0, true).unwrap().is_clean());
    project.write("other.toml", text.replace("keep = true", "keep = false"));
    assert!(sync(&config, &project.0, true).unwrap().is_clean());
}

#[test]
fn changie_pin_restores_local_edits_and_preserves_unrelated_changes() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\njust = 'latest'\n");
    let path = project.0.join("mise.toml");
    let config = changie_config(true, "ubuntu-24.04");
    let github = ReleaseGitHub {
        response: Ok(vec![]),
        calls: RefCell::new(vec![]),
    };
    let doctor = || {
        let config = FactoryConfig::from_toml(&config).unwrap();
        run_doctor_with_compiled_inputs(&config, &project.0, &github, None)
    };
    assert!(!check_doctor(&doctor(), "local.settings").passed);
    sync(&config, &project.0, false).unwrap();
    assert!(check_doctor(&doctor(), "local.settings").passed);
    let managed = fs::read_to_string(&path).unwrap();
    let no_marker = managed
        .lines()
        .filter(|line| !line.starts_with("# Managed"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    project.write("mise.toml", &no_marker);
    assert!(!check_doctor(&doctor(), "local.settings").passed);
    assert!(
        sync(&config, &project.0, true)
            .unwrap()
            .to_string()
            .contains("marker_changed=true")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), no_marker);
    sync(&config, &project.0, false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    project.write("mise.toml", managed.replace("1.27.0", "1.26.0"));
    assert!(
        sync(&config, &project.0, false)
            .unwrap()
            .to_string()
            .contains("local drift")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    project.write("mise.toml", "[tools]\njust = '1.43.0'\n");
    sync(&config, &project.0, false).unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        managed.replace("latest", "1.43.0")
    );
}

#[test]
fn managed_project_markers_follow_each_key_after_local_deletion() {
    let project = TempProject::new();
    let mut config = base_factory();
    for key in ["first", "second"] {
        writeln!(
            config,
            "\n[[acme.settings]]\nfile='extra.toml'\nkey='{key}'\nmode='managed'\nvalue=1"
        )
        .unwrap();
    }
    project.write("extra.toml", "first = 1\nunrelated = 2\nsecond = 1\n");
    sync(&config, &project.0, false).unwrap();
    let file = project.0.join("extra.toml");
    let managed = fs::read_to_string(&file).unwrap();
    project.write("extra.toml", managed.replace("first = 1\n", ""));
    sync(&config, &project.0, false).unwrap();
    let restored = fs::read_to_string(&file).unwrap();
    assert_eq!(
        restored.matches("# Managed by Acme").count(),
        2,
        "{restored}"
    );
    sync(&base_factory(), &project.0, false).unwrap();
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "first = 1\nunrelated = 2\nsecond = 1\n"
    );
}

#[test]
fn conflicting_claims_fail_before_installing_any_outputs() {
    for (file, key) in [
        ("mise.toml", "tools"),
        ("mise.toml", "tools.changie.version"),
        ("approved.toml", "x"),
    ] {
        let project = TempProject::new();
        let original = "[tools]\nchangie = 'latest'\n";
        changie_project(&project, "mise.toml", original);
        project.write("approved.toml", format!("{}\n[[acme.settings]]\nfile = '{file}'\nkey = '{key}'\nmode = 'verify'\nvalue = 'test'\n",changie_config(true, "ubuntu-24.04")));
        let config = FactoryConfig::load(project.0.join("approved.toml")).unwrap();
        for check in [true, false] {
            let error = acme::render::sync_repository(&config, &project.0, check)
                .unwrap_err()
                .to_string();
            assert!(error.contains("setting"), "{error}");
            assert!(!project.0.join("factory").exists());
            assert!(!project.0.join(".github").exists());
            assert_eq!(
                fs::read_to_string(project.0.join("mise.toml")).unwrap(),
                original
            );
        }
    }
}

fn workflow_steps(workflow: &str, job: &str) -> Vec<Value> {
    let document: Value = serde_yaml_ng::from_str(workflow).unwrap();
    document["jobs"][job]["steps"].as_array().unwrap().clone()
}

#[test]
fn release_intent_accepts_changie_with_each_supported_runner() {
    for runner in ["ubuntu-26.04", "ubuntu-24.04"] {
        let input = changie_config(true, runner);
        assert_schema_matches_parser(&input);
        let config =
            FactoryConfig::from_toml(&input).expect("valid Changie release intent should parse");
        let serialized = serde_json::to_value(config).unwrap();
        assert_eq!(serialized["modules"]["release_intent"]["runs_on"], runner);
    }
}

#[test]
fn release_intent_rejects_the_retired_ubuntu_2204_runner() {
    let input = changie_config(true, "ubuntu-22.04");
    let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
    assert!(error.contains("ubuntu-22.04"), "{error}");
    assert_schema_matches_parser(&input);
}

#[test]
fn changie_handoff_rejects_retired_label_configuration() {
    for (intent_enabled, publisher_enabled) in [(true, true), (true, false), (false, true)] {
        let input = changie_config(intent_enabled, "ubuntu-24.04").replace(
            "[acme.modules.release]\nenabled = false",
            &format!(
                "[acme.modules.release]\nenabled = {publisher_enabled}\nimplementation = \"cargo_dist\"\nrelease_label = \"release, reviewed\""
            ),
        );
        assert!(FactoryConfig::from_toml(&input).is_err());
        assert_schema_matches_parser(&input);
    }
}

fn cargo_dist_changie_project() -> (TempProject, String) {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    project.write(
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"1.0.0\"\nedition = \"2024\"\nrust-version = \"1.85\"\npublish = false\n[profile.dist]\ninherits = \"release\"\n",
    );
    project.write(
        "Cargo.lock",
        "version = 4\n[[package]]\nname = \"fixture\"\nversion = \"1.0.0\"\n",
    );
    project.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.85\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
    );
    project.write("src/main.rs", "fn main() {}\n");
    project.write("LICENSE", "Reviewed license\n");
    project.write("CHANGELOG.md", "# Changelog\n\n## 1.0.0\n\nChanges.\n");
    let document = changie_config(true, "ubuntu-24.04").replace(
        "[acme.modules.release]\nenabled = false",
        "[acme.modules.release]\nenabled = true\nimplementation = \"cargo_dist\"",
    );
    let mut document: toml::Value = toml::from_str(&document).unwrap();
    document["acme"]["modules"]["ci"]["enabled"] = true.into();
    document["acme"]["modules"]["merge"]["enabled"] = true.into();
    let document = toml::to_string(&document).unwrap();
    project.write(
        "dist-workspace.toml",
        include_str!("../modules/github-release-execution/assets/dist-workspace.toml"),
    );
    project.write(
        ".github/workflows/release.yml",
        "# This file was autogenerated by dist: https://axodotdev.github.io/cargo-dist\non:\n  workflow_dispatch:\njobs:\n  plan:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7\n",
    );
    (project, document)
}

fn sync_cargo_dist(config: &str, root: &Path, check: bool) -> acme::render::SyncReport {
    struct CheckedDist;
    impl acme::external::ExternalToolRunner for CheckedDist {
        fn run(&self, _: &Path, executable: &str, args: &[&str]) -> Result<Vec<u8>, String> {
            assert_eq!(executable, "dist");
            match args {
                ["--version"] => Ok(b"cargo-dist 0.34.0\n".to_vec()),
                ["generate", "--mode", "ci", "--check"] => Ok(Vec::new()),
                _ => panic!("unexpected cargo-dist command: {args:?}"),
            }
        }
    }
    let config = FactoryConfig::from_toml(config).unwrap();
    acme::render::sync_repository_with_tools(&config, root, check, None, &CheckedDist).unwrap()
}

#[test]
fn sync_manages_acme_pin_and_releases_it_without_changing_unrelated_bytes() {
    let (project, document) = cargo_dist_changie_project();
    let original = "# Project tools\r\n[tools]\r\njust = '1.43.0' # keep\r\n";
    project.write("mise.toml", original);
    sync_cargo_dist(&document, &project.0, false);
    let path = project.0.join("mise.toml");
    let managed = fs::read_to_string(&path).unwrap();
    assert!(managed.starts_with("# Project tools\r\n[tools]\r\n"));
    assert!(managed.contains("just = '1.43.0' # keep\r\n"));
    let parsed: toml::Value = toml::from_str(&managed).unwrap();
    assert_eq!(
        parsed["tools"]["github:tylerbutler/acme"].as_str(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert!(sync_cargo_dist(&document, &project.0, true).is_clean());

    let record_path = project.0.join("factory/managed-files.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    let pin = record["settings"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|claim| claim["setting"] == "github:tylerbutler/acme")
        .unwrap();
    assert_eq!(pin["owner"], "toolchain");
    assert_eq!(pin["key"], json!(["tools", "github:tylerbutler/acme"]));
    pin["last_value"] = "0.0.1".into();
    project.write(
        "factory/managed-files.json",
        serde_json::to_vec_pretty(&record).unwrap(),
    );
    let managed = managed.replace(
        &format!("\"{}\"", env!("CARGO_PKG_VERSION")),
        &format!(
            "{{ version = '{}', asset_pattern = 'keep' }}",
            env!("CARGO_PKG_VERSION")
        ),
    );
    let previous = managed.replace(env!("CARGO_PKG_VERSION"), "0.0.1");
    project.write("mise.toml", &previous);
    assert!(!sync_cargo_dist(&document, &project.0, true).is_clean());
    assert_eq!(fs::read_to_string(&path).unwrap(), previous);
    let github = ReleaseGitHub {
        response: Ok(vec![]),
        calls: RefCell::new(vec![]),
    };
    let config = FactoryConfig::from_toml(&document).unwrap();
    let doctor = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(doctor.checks.iter().any(|check| {
        check.id == "local.settings"
            && !check.passed
            && check.observed.contains("github:tylerbutler/acme")
    }));
    sync_cargo_dist(&document, &project.0, false);
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    let doctor = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(
        doctor
            .checks
            .iter()
            .filter(|check| check.id == "local.settings")
            .all(|check| check.passed)
    );

    let mut disabled: toml::Value = toml::from_str(&document).unwrap();
    disabled["acme"]["modules"]["release_intent"]["enabled"] = false.into();
    sync_cargo_dist(&toml::to_string(&disabled).unwrap(), &project.0, false);
    let released = fs::read_to_string(&path).unwrap();
    assert_eq!(released, managed.replace("# Managed by Acme. Set acme.version in the factory config.\r\n", "")
        .replace("# Managed by Acme. The changie release-intent integration requires this version.\r\n", ""));
    let record: Value = serde_json::from_slice(&fs::read(record_path).unwrap()).unwrap();
    assert!(
        !record["settings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim["setting"] == "github:tylerbutler/acme")
    );
}

#[test]
fn unmanaged_acme_pin_must_match_before_render_or_sync_writes() {
    for tool in [
        String::new(),
        "\"github:tylerbutler/acme\" = '0.0.1'\n".into(),
        "\"github:tylerbutler/acme\" = 'latest'\n".into(),
        "\"github:tylerbutler/acme\" = ['0.0.1']\n".into(),
    ] {
        let (project, document) = cargo_dist_changie_project();
        let document = unmanaged(&document);
        let original = format!("[tools]\nchangie = '1.27.0'\ncargo-dist = '0.34.0'\n{tool}");
        project.write("mise.toml", &original);
        let dist = fs::read(project.0.join("dist-workspace.toml")).unwrap();
        for check in [true, false] {
            let error = sync(&document, &project.0, check).unwrap_err();
            assert!(error.contains("github:tylerbutler/acme"), "{error}");
        }
        let out = project.0.join("out");
        assert!(render(&document, &project.0, &out).is_err());
        assert!(!out.exists());
        assert!(!project.0.join("factory").exists());
        assert!(
            !project
                .0
                .join(".github/workflows/release-intent.yml")
                .exists()
        );
        assert_eq!(
            fs::read_to_string(project.0.join("mise.toml")).unwrap(),
            original
        );
        assert_eq!(
            fs::read(project.0.join("dist-workspace.toml")).unwrap(),
            dist
        );
        for dist_pin in ["", "cargo-dist = '0.1.0'\n"] {
            project.write("mise.toml", format!(
                "[tools]\n{dist_pin}\"github:tylerbutler/acme\" = {{ version = 'v{}', asset_pattern = 'keep' }}\n",
                env!("CARGO_PKG_VERSION")
            ));
            for check in [true, false] {
                assert!(
                    sync(&document, &project.0, check)
                        .unwrap_err()
                        .contains("cargo-dist")
                );
            }
        }
        assert!(
            render(&document, &project.0, &out)
                .unwrap_err()
                .contains("cargo-dist")
        );
        assert!(!out.exists());
        assert!(!project.0.join("factory").exists());
        project.write("mise.toml", format!(
            "[tools]\nchangie = '1.27.0'\ncargo-dist = '0.34.0'\n\"github:tylerbutler/acme\" = {{ version = 'v{}', asset_pattern = 'keep' }}\n",
            env!("CARGO_PKG_VERSION")
        ));
        render(&document, &project.0, &out).unwrap();
    }
}

#[test]
fn unmanaged_trellis_sync_requires_its_mise_pin_before_writes() {
    for contents in [
        None,
        Some("[tools]\n"),
        Some("[tools]\ntrellis = '0.1.0'\n"),
    ] {
        let project = TempProject::new();
        project.write("gleam.toml", "[tools.trellis]\nversion = '1.8.2'\n");
        if let Some(contents) = contents {
            project.write("mise.toml", contents);
        }
        let config = unmanaged(&trellis_config());
        for check in [true, false] {
            assert!(sync(&config, &project.0, check).is_err());
        }
        assert!(!project.0.join("factory").exists());
        assert_eq!(
            fs::read_to_string(project.0.join("mise.toml"))
                .ok()
                .as_deref(),
            contents
        );
    }
}

#[test]
fn sync_retires_only_the_unedited_owned_preparation_helper() {
    use sha2::{Digest, Sha256};
    for edited in [false, true] {
        let project = TempProject::new();
        changie_project(&project, "mise.toml", "[tools]\nchangie = '1.27.0'\n");
        let config = changie_config(true, "ubuntu-24.04");
        sync(&config, &project.0, false).unwrap();
        let helper = ".github/acme/prepare-release.py";
        let original = b"# Previous managed release helper\n";
        project.write(helper, original);
        let record_path = project.0.join("factory/managed-files.json");
        let mut record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
        let entries = record["entries"].as_array_mut().unwrap();
        entries.push(json!({
            "module": "release_intent", "path": helper, "sha256": hex::encode(Sha256::digest(original))
        }));
        entries.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        project.write(
            "factory/managed-files.json",
            serde_json::to_vec_pretty(&record).unwrap(),
        );
        let record_before = fs::read(&record_path).unwrap();
        let workflow_before =
            fs::read(project.0.join(".github/workflows/release-intent.yml")).unwrap();
        if edited {
            project.write(helper, "# Local edit\n");
            for check in [true, false] {
                assert!(
                    sync(&config, &project.0, check)
                        .unwrap_err()
                        .contains(helper)
                );
            }
            assert_eq!(fs::read(project.0.join(helper)).unwrap(), b"# Local edit\n");
            assert_eq!(fs::read(record_path).unwrap(), record_before);
            assert_eq!(
                fs::read(project.0.join(".github/workflows/release-intent.yml")).unwrap(),
                workflow_before
            );
        } else {
            assert_eq!(sync(&config, &project.0, true).unwrap().removals, [helper]);
            assert_eq!(fs::read(project.0.join(helper)).unwrap(), original);
            assert_eq!(fs::read(&record_path).unwrap(), record_before);
            assert_eq!(sync(&config, &project.0, false).unwrap().removals, [helper]);
            assert!(!project.0.join(helper).exists());
            assert!(sync(&config, &project.0, true).unwrap().is_clean());
        }
    }
}

#[test]
fn changie_handoff_uses_the_fixed_release_label() {
    let (project, document) = cargo_dist_changie_project();
    let destination = project.0.join("rendered");
    render(&document, &project.0, &destination).unwrap();
    let workflow =
        fs::read_to_string(destination.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(workflow.contains("labels: release"));
}

#[test]
fn managed_mise_can_render_before_native_pin_creation() {
    let project = TempProject::new();
    project.write(".changie.yaml", "changesDir: .changes\n");
    render(
        &changie_config(true, "ubuntu-24.04"),
        &project.0,
        &project.0.join("out"),
    )
    .unwrap();
    assert!(
        project
            .0
            .join("out/.github/workflows/release-intent.yml")
            .is_file()
    );
    assert!(!project.0.join("mise.toml").exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn unmanaged_changie_sync_ignores_unused_mise_pin() {
    for contents in [
        None,
        Some("[tools]\njust = '1.0.0'\n"),
        Some("[tools]\nchangie = '0.1.0'\n"),
    ] {
        let project = TempProject::new();
        changie_project(&project, "mise.toml", contents.unwrap_or(""));
        if contents.is_none() {
            fs::remove_file(project.0.join("mise.toml")).unwrap();
        }
        let config = unmanaged(&changie_config(true, "ubuntu-24.04"));
        sync(&config, &project.0, false).unwrap();
        assert!(sync(&config, &project.0, true).unwrap().is_clean());
        assert_eq!(
            fs::read_to_string(project.0.join("mise.toml"))
                .ok()
                .as_deref(),
            contents
        );
        assert!(
            project
                .0
                .join(".github/workflows/release-intent.yml")
                .is_file()
        );
    }
}

#[cfg(unix)]
fn run_post_batch(
    project: &TempProject,
    workflow: &str,
    fail_lock: bool,
    expected_config: Option<&str>,
    environment: &[(&str, &str)],
) -> std::process::Output {
    use std::os::unix::fs::PermissionsExt;

    let scalar = workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("post-batch-command: "))
        .expect("cargo-dist release preparation must supply a post-batch command");
    let command = if scalar.starts_with('"') {
        serde_json::from_str::<String>(scalar).unwrap()
    } else {
        scalar.to_owned()
    };
    for (name, script) in [
        (
            "cargo",
            "#!/bin/sh\n[ \"$*\" = 'update --workspace' ] || exit 97\n\
             if [ -n \"$EXPECTED_RUSTUP_TOOLCHAIN\" ]; then\n\
               [ \"$RUSTUP_TOOLCHAIN\" = \"$EXPECTED_RUSTUP_TOOLCHAIN\" ] || exit 96\n\
             fi\n\
             [ \"$FAIL_LOCK\" != true ] || exit 19\nprintf 'lock\\n' >> \"$ORDER\"\n",
        ),
        (
            "acme",
            "#!/bin/sh\n\
             if [ \"$1\" = --version ]; then printf 'acme %s\\n' \"$EXPECTED_ACME_VERSION\"; exit; fi\n\
             [ \"$1\" = prepare-release ] || exit 98\nshift\n\
             if [ \"$1\" = --check ]; then shift; fi\n\
             if [ -n \"$EXPECTED_CONFIG_PATH\" ]; then\n\
               [ \"$#\" = 2 ] && [ \"$1\" = --config ] && [ \"$2\" = \"$EXPECTED_CONFIG_PATH\" ] || exit 98\n\
             else [ \"$#\" = 0 ] || exit 98; fi\n\
             [ \"$FAIL_ACME\" != true ] || exit 23\n\
             printf 'snapshot\\n' >> \"$ORDER\"\n",
        ),
    ] {
        project.write(&format!("tools/{name}"), script);
        fs::set_permissions(
            project.0.join(format!("tools/{name}")),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let original = std::env::var_os("PATH").unwrap();
    let path = std::iter::once(project.0.join("tools")).chain(std::env::split_paths(&original));
    Command::new("bash")
        .args(["-c", &command])
        .env("PATH", std::env::join_paths(path).unwrap())
        .env("ORDER", project.0.join("order"))
        .env("FAIL_LOCK", if fail_lock { "true" } else { "false" })
        .env("FAIL_ACME", "false")
        .env("EXPECTED_CONFIG_PATH", expected_config.unwrap_or(""))
        .env("EXPECTED_RUSTUP_TOOLCHAIN", "")
        .env("RUSTUP_TOOLCHAIN", "nightly")
        .envs(environment.iter().copied())
        .current_dir(&project.0)
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn cargo_dist_post_batch_records_snapshot_after_fixed_lock_refresh() {
    let (project, document) = cargo_dist_changie_project();
    let out = project.0.join("out");
    render(&document, &project.0, &out).unwrap();
    let workflow = fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
    let result = run_post_batch(&project, &workflow, false, None, &[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_to_string(project.0.join("order")).unwrap(),
        "lock\nsnapshot\n"
    );
}

#[cfg(unix)]
#[test]
fn cargo_dist_post_batch_stops_before_snapshot_when_native_preparation_fails() {
    let (project, document) = cargo_dist_changie_project();
    let out = project.0.join("out");
    render(&document, &project.0, &out).unwrap();
    let workflow = fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
    let result = run_post_batch(&project, &workflow, true, None, &[]);
    assert!(!result.status.success());
    assert!(
        fs::read_to_string(project.0.join("order"))
            .unwrap_or_default()
            .is_empty()
    );
    let result = run_post_batch(&project, &workflow, false, None, &[("FAIL_ACME", "true")]);
    assert_eq!(result.status.code(), Some(23));
    assert_eq!(
        fs::read_to_string(project.0.join("order")).unwrap(),
        "lock\n"
    );
}

#[cfg(unix)]
#[test]
fn cargo_dist_preparation_uses_the_selected_checkout_relative_config_path() {
    let (project, document) = cargo_dist_changie_project();
    project.write(
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\npython = \"3.10.18\"\n",
    );
    let config_path = "config/owner's approved.toml";
    project.write(config_path, document);
    let out = project.0.join("out");
    let result = Command::new(env!("CARGO_BIN_EXE_acme"))
        .args(["render", "--config", config_path, "--output"])
        .arg(&out)
        .current_dir(&project.0)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let workflow = fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
    let steps = workflow_steps(&workflow, "release");
    assert_eq!(workflow.matches("python").count(), 1);
    assert!(
        steps
            .iter()
            .any(|step| step["run"] == "python3 -B .github/acme/link-changelog-prs.py")
    );
    let baseline = steps
        .iter()
        .position(|step| step["name"] == "Validate release preparation baseline")
        .unwrap();
    let token = steps
        .iter()
        .position(|step| step["id"] == "app-token")
        .unwrap();
    assert!(baseline < token);
    let result = run_post_batch(&project, &workflow, false, Some(config_path), &[]);
    assert!(result.status.success(), "{result:?}");
    let ci = fs::read_to_string(out.join(".github/workflows/ci.yml")).unwrap();
    let original = std::env::var_os("PATH").unwrap();
    let paths = std::iter::once(project.0.join("tools")).chain(std::env::split_paths(&original));
    let path = std::env::join_paths(paths).unwrap();
    for (yaml, job, name) in [
        (
            &workflow,
            "release",
            "Validate release preparation baseline",
        ),
        (&ci, "ci", "Installed release compatibility"),
    ] {
        let steps = workflow_steps(yaml, job);
        let index = steps.iter().position(|step| step["name"] == name).unwrap();
        assert!(
            steps[index - 1]["uses"]
                .as_str()
                .unwrap()
                .starts_with("jdx/mise-action@")
        );
        let script = steps[index]["run"].as_str().unwrap();
        assert!(script.contains("prepare-release --check"));
        let result = Command::new("bash")
            .args(["-c", script])
            .env("PATH", &path)
            .env("ORDER", project.0.join("order"))
            .env("EXPECTED_CONFIG_PATH", config_path)
            .current_dir(&project.0)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "release compatibility preflight failed with {}: {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
        let failed = Command::new("bash")
            .args(["-c", script])
            .env("PATH", &path)
            .env("ORDER", project.0.join("order"))
            .env("EXPECTED_CONFIG_PATH", config_path)
            .env("FAIL_ACME", "true")
            .current_dir(&project.0)
            .output()
            .unwrap();
        assert_eq!(failed.status.code(), Some(23));
    }
}

#[test]
fn cargo_dist_snapshot_preparation_requires_the_running_acme_pin() {
    let (project, document) = cargo_dist_changie_project();
    let mut document: toml::Value = toml::from_str(&document).unwrap();
    document["acme"]["version"] = "0.0.1".into();
    let document = toml::to_string(&document).unwrap();
    let out = project.0.join("out");
    let failure = render(&document, &project.0, &out).unwrap_err();
    assert!(failure.contains("acme.version"), "{failure}");
    assert!(!out.exists());
}

#[test]
fn changie_render_uses_manifest_versions_without_project_tools_and_is_deterministic() {
    for (mise_name, tool) in [
        ("mise.toml", "changie = \"1.27.0\""),
        (
            ".mise.toml",
            "changie = { version = \"1.27.0\", source = \"aqua:example/changie\" }",
        ),
    ] {
        let project = TempProject::new();
        changie_project(&project, mise_name, &format!("[tools]\n{tool}\n"));
        let first = project.0.join("first");
        let second = project.0.join("second");
        render(&changie_config(true, "ubuntu-26.04"), &project.0, &first)
            .expect("Changie prerequisites should render");
        render(&changie_config(true, "ubuntu-26.04"), &project.0, &second)
            .expect("repeated rendering should succeed");

        for path in [
            ".github/workflows/changelog-check.yml",
            ".github/workflows/release-intent.yml",
        ] {
            let first_bytes = fs::read(first.join(path)).unwrap();
            assert_eq!(first_bytes, fs::read(second.join(path)).unwrap());
            let workflow = String::from_utf8(first_bytes).unwrap();
            assert!(workflow.contains("runs-on: ubuntu-26.04"));
            assert!(workflow.contains("changie-version: v1.27.0"));
            assert!(!workflow.contains("python3 -c"));
            assert!(!workflow.contains("<<"));
            assert!(!workflow.contains("mise"));
            assert!(!workflow.contains("acme prepare-release"));
            assert!(!workflow.ends_with("\n\n"));
            assert_workflow_pins(&workflow);
            if path == ".github/workflows/release-intent.yml" {
                assert!(!workflow.contains("version-files:"));
                assert!(workflow.contains("pr-title-template:"));
                // Shallow history would hide which PR added each fragment.
                assert_eq!(
                    workflow_steps(&workflow, "release")[0]["with"]["fetch-depth"],
                    0
                );
            }
        }
        assert!(
            fs::read_to_string(first.join(".github/workflows/release-intent.yml"))
                .unwrap()
                .contains("${{ secrets.RELEASE_APP_ID }}")
        );
    }
}

#[test]
fn changie_preflight_does_not_suggest_init_for_existing_config_or_missing_version_file() {
    let project = TempProject::new();
    project.write("mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let config = changie_config(true, "ubuntu-24.04");
    let output = project.0.join("output");
    let check_error = |expected: &str| {
        let error = render(&config, &project.0, &output).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("changie init"), "{error}");
        assert!(!output.exists());
    };

    project.write(".changie.yaml", " \n");
    check_error("native Changie YAML mapping");
    project.write(".changie.yaml", [0xff]);
    check_error("native Changie YAML mapping");
    project.write(".changie.yaml", "changesDir: .changes\nreplacements:\n  - path: Cargo.toml\n    find: version\n    replace: '{{.Version}}'\n");
    check_error("missing native replacement file Cargo.toml");

    #[cfg(unix)]
    {
        let path = project.0.join(".changie.yaml");
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("missing-target", path).unwrap();
        check_error("symlink file");
    }
}

#[test]
fn preflight_rejects_hostile_or_ambiguous_mise_files_before_render_writes() {
    for mise_state in ["ambiguous", "symlink", "invalid-utf8", "invalid-toml"] {
        let project = TempProject::new();
        project.write(".changie.yaml", "changesDir: .changes\n");
        project.write("Cargo.toml", "version = \"1.0.0\"\n");
        match mise_state {
            "ambiguous" => {
                project.write("mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
                project.write(".mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
            }
            "symlink" => {
                project.write("trusted.toml", "[tools]\nchangie = \"1.27.0\"\n");
                #[cfg(unix)]
                std::os::unix::fs::symlink(
                    project.0.join("trusted.toml"),
                    project.0.join(".mise.toml"),
                )
                .unwrap();
            }
            "invalid-utf8" => project.write(".mise.toml", [0xff]),
            "invalid-toml" => project.write(".mise.toml", "[tools\nchangie = \"1.27.0\"\n"),
            _ => unreachable!(),
        }
        let output = project.0.join("output");
        let error = render(
            &unmanaged(&changie_config(true, "ubuntu-24.04")),
            &project.0,
            &output,
        )
        .expect_err(&format!("accepted {mise_state} mise config"));
        assert!(
            !output.exists(),
            "wrote output for {mise_state} mise config"
        );
        let expected = match mise_state {
            "ambiguous" => "both root mise.toml and .mise.toml",
            "symlink" => "symlink",
            "invalid-utf8" | "invalid-toml" => "valid UTF-8 TOML",
            _ => unreachable!(),
        };
        assert!(
            error.contains(expected),
            "expected {mise_state} error to contain {expected:?}, got: {error}"
        );
    }
}

#[test]
fn trellis_preflight_rejects_moving_versions_invalid_toml_and_ambiguous_aliases() {
    for (mise, expected) in [
        (
            "[tools]\ntrellis = \"latest\"\n",
            "selected module requirement",
        ),
        (
            "[tools]\ntrellis = \"1.8.2\"\n\"github:tylerbutler/trellis\" = \"1.8.2\"\n",
            "must not define both",
        ),
        (
            "[tools]\ntrellis = { version = 1.8 }\n",
            "selected module requirement",
        ),
        ("[tools\n trellis = \"1.8.2\"\n", "valid UTF-8 TOML"),
    ] {
        let project = TempProject::new();
        project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        project.write(".mise.toml", mise);
        let output = project.0.join("output");
        let error = render(&unmanaged(&trellis_config()), &project.0, &output)
            .expect_err("unsafe Trellis mise config should be rejected");
        assert!(!output.exists());
        assert!(
            error.contains(expected),
            "expected error containing {expected:?}, got: {error}"
        );
    }
}

#[test]
fn preflight_accepts_only_the_selected_manifest_version() {
    let version_cases = [
        ("1.2.3", true),
        ("v1.2.3-alpha.1+build.2", true),
        ("1.2.3-foo..bar", false),
        ("1.2.3+build..2", false),
        ("1.2.3-.foo", false),
        ("1.2.3+bar.", false),
    ];
    for (version, _) in version_cases.into_iter().chain([
        ("1.27.0", true),
        ("v1.27.0", true),
        ("1.9.0", true),
        ("v1.9.0", true),
        ("1.27.0-01", false),
        ("1.9.0-01", false),
    ]) {
        let trellis = TempProject::new();
        trellis.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        trellis.write("mise.toml", format!("[tools]\ntrellis = \"{version}\"\n"));
        let trellis_output = trellis.0.join("trellis-output");
        let trellis_result = render(&unmanaged(&trellis_config()), &trellis.0, &trellis_output);
        let expected_trellis = matches!(version, "1.11.0" | "v1.11.0");
        assert_eq!(
            trellis_result.is_ok(),
            expected_trellis,
            "Trellis pin: {version}"
        );
        assert_eq!(
            trellis_output.exists(),
            expected_trellis,
            "Trellis pin: {version}"
        );
    }
}

#[test]
fn sync_disables_only_stable_owned_workflows() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    project.write(
        ".github/workflows/release.yml",
        "# Unowned release workflow\n",
    );
    sync(&changie_config(true, "ubuntu-24.04"), &project.0, false)
        .expect("Changie outputs should be synchronized");
    assert!(
        sync(&changie_config(true, "ubuntu-24.04"), &project.0, true)
            .unwrap()
            .is_clean()
    );

    let disabled = changie_config(false, "ubuntu-24.04");
    let report = sync(&disabled, &project.0, false).unwrap();
    assert_eq!(report.removals.len(), 3);
    assert!(
        !project
            .0
            .join(".github/acme/link-changelog-prs.py")
            .exists()
    );
    assert!(
        !project
            .0
            .join(".github/workflows/changelog-check.yml")
            .exists()
    );
    assert!(
        !project
            .0
            .join(".github/workflows/release-intent.yml")
            .exists()
    );
    assert!(project.0.join(".github/workflows/release.yml").is_file());
}

#[derive(Clone)]
struct ReleaseGitHub {
    response: Result<Vec<Value>, GitHubError>,
    calls: RefCell<Vec<String>>,
}

impl GitHubTransport for ReleaseGitHub {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        self.calls.borrow_mut().push(endpoint.to_owned());
        self.response.clone()
    }
}

#[test]
fn doctor_checks_release_secret_names_and_marks_permission_errors_unverified() {
    let project = TempProject::new();
    changie_project(&project, ".mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let config = FactoryConfig::from_toml(&changie_config(true, "ubuntu-24.04")).unwrap();
    let github = ReleaseGitHub {
        response: Ok(vec![json!({
            "total_count": 2,
            "secrets": [
                {"name": "RELEASE_APP_ID"},
                {"name": "RELEASE_APP_PRIVATE_KEY"}
            ]
        })]),
        calls: RefCell::new(Vec::new()),
    };

    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(check_doctor(&report, "github.release-intent.secret.app-id").passed);
    assert!(check_doctor(&report, "github.release-intent.secret.app-private-key").passed);
    assert!(
        github
            .calls
            .borrow()
            .contains(&"repos/tylerbutler/acme/actions/secrets?per_page=100".to_owned())
    );
    assert!(
        report
            .unverified
            .iter()
            .any(|item| { item.id == "unverified.release-intent.other-writers" })
    );

    let denied = ReleaseGitHub {
        response: Err(GitHubError::PermissionDenied),
        calls: RefCell::new(Vec::new()),
    };
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &denied, None);
    assert!(
        report
            .unverified
            .iter()
            .any(|item| item.id == "github.release-intent.secret-names")
    );
    assert!(
        !report
            .checks
            .iter()
            .any(|check| check.id == "github.release-intent.secret.app-id")
    );

    let no_requests = ReleaseGitHub {
        response: Ok(Vec::new()),
        calls: RefCell::new(Vec::new()),
    };
    let _ = run_doctor_fix_with_compiled_inputs(&config, &project.0, &no_requests, None, None);
    assert!(no_requests.calls.borrow().is_empty());
}

#[test]
fn doctor_notes_a_changelog_format_without_pr_links() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let enabled = changie_config(true, "ubuntu-24.04");
    sync(&enabled, &project.0, false).unwrap();
    let config = FactoryConfig::from_toml(&enabled).unwrap();
    let github = ReleaseGitHub {
        response: Err(GitHubError::ApiFailure),
        calls: RefCell::new(Vec::new()),
    };
    let note = || {
        let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
        assert!(check_doctor(&report, "local.release-intent.prerequisites").passed);
        report
            .unverified
            .into_iter()
            .find(|item| item.id == "unverified.release-intent.changelog-links")
            .map(|item| item.detail)
    };

    let detail = note().expect("a format without the PR value should be noted");
    let link = format!(
        "{{{{with .Custom.PR}}}} ([#{{{{.}}}}](https://github.com/{}/pull/{{{{.}}}})){{{{end}}}}",
        config.repository
    );
    assert!(detail.contains(&link), "{detail}");

    let native = fs::read_to_string(project.0.join(".changie.yaml")).unwrap();
    project.write(
        ".changie.yaml",
        format!("changeFormat: '- {{{{.Body}}}}{link}'\n{native}"),
    );
    assert_eq!(note(), None);
}

#[test]
fn doctor_checks_rendered_release_workflows_and_ignores_disabled_module() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let enabled = changie_config(true, "ubuntu-24.04");
    sync(&enabled, &project.0, false).unwrap();
    let config = FactoryConfig::from_toml(&enabled).unwrap();
    let github = ReleaseGitHub {
        response: Err(GitHubError::ApiFailure),
        calls: RefCell::new(Vec::new()),
    };

    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(check_doctor(&report, "local.release-intent.prerequisites").passed);
    assert!(check_doctor(&report, "local.release-intent.changelog-workflow").passed);
    assert!(check_doctor(&report, "local.release-intent.release-workflow").passed);

    let workflow_path = project.0.join(".github/workflows/changelog-check.yml");
    let workflow = fs::read_to_string(&workflow_path).unwrap();
    fs::write(&workflow_path, workflow.replace("3d3c42e5", "00000000")).unwrap();
    let drift = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(!check_doctor(&drift, "local.release-intent.changelog-workflow").passed);
    assert!(check_doctor(&drift, "local.release-intent.changelog-script").passed);
    project.write(".github/acme/link-changelog-prs.py", "# edited\n");
    let drift = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(!check_doctor(&drift, "local.release-intent.changelog-script").passed);

    let disabled = FactoryConfig::from_toml(&changie_config(false, "ubuntu-24.04")).unwrap();
    let report = run_doctor_with_compiled_inputs(&disabled, &project.0, &github, None);
    assert!(
        !report
            .checks
            .iter()
            .any(|check| check.id.starts_with("local.release-intent."))
    );
    assert!(
        !report
            .checks
            .iter()
            .any(|check| check.id.starts_with("github.release-intent."))
    );
}

fn check_doctor<'a>(report: &'a acme::DoctorReport, id: &str) -> &'a acme::Check {
    report.checks.iter().find(|check| check.id == id).unwrap()
}

#[test]
fn release_intent_rejects_mismatched_and_unsafe_configuration() {
    let changie = changie_config(true, "ubuntu-24.04");
    let both_definitions = format!(
        "{changie}

[acme.modules.release_intent.trellis]
release_mode = \"hex\"
"
    );
    let invalid_inputs = [
        changie.replace("ubuntu-24.04", "windows-latest"),
        changie.replace(
            "implementation = \"changie\"",
            "implementation = \"changie\"\napp_id_secret = \"GITHUB_TOKEN\"",
        ),
        changie.replace(
            "implementation = \"changie\"",
            "implementation = \"changie\"\napp_id_secret = \"not-a-secret-name\"",
        ),
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\nversion_files = [\"Cargo.toml:package.version\"]"),
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\nprepare_command = \"cargo update\""),
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\nversion_source = \"mise\""),
        changie.replace("implementation = \"changie\"", "implementation = \"unknown\""),
        format!("{changie}\n[acme.modules.release_intent.changie]\n"),
        both_definitions,
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\npr_title_template = \"Release {branch}\""),
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\nmissing_entry_hint = \"Add entry\""),
        changie.replace("implementation = \"changie\"", "implementation = \"changie\"\npr_title_template = \"Release ${{ secrets.RELEASE_APP_PRIVATE_KEY }} {version}\""),
    ];

    for input in invalid_inputs {
        assert_schema_matches_parser(&input);
        assert!(
            FactoryConfig::from_toml(&input).is_err(),
            "accepted invalid release-intent configuration:\n{input}"
        );
    }
}

#[test]
fn release_intent_rejects_empty_title_template() {
    let empty_title = changie_config(true, "ubuntu-24.04").replace(
        "implementation = \"changie\"",
        "implementation = \"changie\"\npr_title_template = \"\"",
    );
    assert_schema_matches_parser(&empty_title);
    assert!(FactoryConfig::from_toml(&empty_title).is_err());
}

#[test]
fn omitted_and_retained_disabled_release_intent_preserve_selection_and_settings() {
    let omitted = FactoryConfig::from_toml(&base_factory()).unwrap();
    let disabled = FactoryConfig::from_toml(&changie_config(false, "ubuntu-24.04")).unwrap();

    assert!(
        serde_json::to_value(&omitted).unwrap()["modules"]
            .get("release_intent")
            .is_none()
    );
    assert_eq!(
        serde_json::to_value(&disabled).unwrap()["modules"]["release_intent"]["implementation"],
        "changie"
    );
    assert_eq!(
        acme::render::build_render_plan(&omitted).unwrap(),
        acme::render::build_render_plan(&disabled).unwrap()
    );
}

#[test]
fn changie_lock_refresh_renders_fixed_command_and_requires_pinned_toolchain() {
    let config = changie_config(true, "ubuntu-24.04");

    let missing_toolchain = TempProject::new();
    changie_project(
        &missing_toolchain,
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\n",
    );
    fs::remove_file(missing_toolchain.0.join("rust-toolchain.toml")).unwrap();
    let error = render(
        &config,
        &missing_toolchain.0,
        &missing_toolchain.0.join("out"),
    )
    .expect_err("lock refresh must require rust-toolchain.toml");
    assert!(error.contains("rust-toolchain.toml"));

    let moving_toolchain = TempProject::new();
    changie_project(
        &moving_toolchain,
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\n",
    );
    moving_toolchain.write("rust-toolchain.toml", "[toolchain]\nchannel = \"stable\"\n");
    let error = render(
        &config,
        &moving_toolchain.0,
        &moving_toolchain.0.join("out"),
    )
    .expect_err("lock refresh must reject moving rust channel");
    assert!(error.contains("exact pinned version"));

    let valid = TempProject::new();
    changie_project(&valid, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    valid.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.85.0\"\n");
    let out = valid.0.join("out");
    render(&config, &valid.0, &out).expect("valid lock-refresh prerequisites should render");
    let release = fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(release.contains("post-batch-command:"));
    assert!(release.contains("cargo update --workspace"));
    assert!(!release.ends_with("\n\n"));
}

#[test]
fn changelog_comment_uses_action_output_with_failure_fallback_before_failing() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = '1.27.0'\n");
    let out = project.0.join("out");
    render(&changie_config(true, "ubuntu-24.04"), &project.0, &out).unwrap();
    let workflow = fs::read_to_string(out.join(".github/workflows/changelog-check.yml")).unwrap();
    let steps = workflow_steps(&workflow, "changelog");
    assert_eq!(steps.len(), 4);
    assert_eq!(
        steps[0]["with"]["ref"],
        "${{ github.event.pull_request.head.sha }}"
    );
    assert_eq!(steps[0]["with"]["fetch-depth"], 0);
    assert_eq!(steps[0]["with"]["persist-credentials"], false);
    assert!(
        steps[1]["uses"]
            .as_str()
            .unwrap()
            .starts_with("tylerbutler/actions/changie-check@")
    );
    assert_workflow_pins(&workflow);
    // The action also requires an entry for each breaking change, such as `refactor!`.
    assert_eq!(steps[1]["with"]["require-for-types"], "feat,fix,security");
    assert_eq!(
        steps[2]["if"],
        "always() && github.event.pull_request.head.repo.full_name == github.repository"
    );
    assert_eq!(
        steps[2]["with"]["message"],
        "${{ steps.changie-check.outputs.comment || 'The changelog check failed before completing.' }}"
    );
    assert_eq!(
        steps[3]["if"],
        "steps.changie-check.outputs.needs-entry == 'true'"
    );
    assert_eq!(steps[3]["run"], "exit 1");
}

#[test]
fn doctor_paginated_secrets_decoupled_workflows_and_library_preset() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let enabled = changie_config(true, "ubuntu-24.04");
    sync(&enabled, &project.0, false).unwrap();

    // Missing prerequisite must fail only the prerequisite check, not valid workflow files.
    fs::remove_file(project.0.join(".changie.yaml")).unwrap();
    let config = FactoryConfig::from_toml(&enabled).unwrap();
    let paginated = ReleaseGitHub {
        response: Ok(vec![
            json!({
                "total_count": 2,
                "secrets": [{"name": "RELEASE_APP_ID"}]
            }),
            json!({
                "total_count": 2,
                "secrets": [{"name": "RELEASE_APP_PRIVATE_KEY"}]
            }),
        ]),
        calls: RefCell::new(Vec::new()),
    };
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &paginated, None);
    let prerequisites = check_doctor(&report, "local.release-intent.prerequisites");
    assert!(!prerequisites.passed);
    let message = &prerequisites.observed;
    assert!(
        message.contains("missing required regular file .changie.yaml"),
        "{message}"
    );
    assert!(!message.contains("changie init"));
    assert!(check_doctor(&report, "local.release-intent.changelog-workflow").passed);
    assert!(check_doctor(&report, "local.release-intent.release-workflow").passed);
    assert!(check_doctor(&report, "github.release-intent.secret.app-id").passed);
    assert!(check_doctor(&report, "github.release-intent.secret.app-private-key").passed);

    // Rust library preset with release_intent must not emit duplicate workflow checks.
    let library_project = TempProject::new();
    changie_project(
        &library_project,
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\n",
    );
    library_project.write(
        "Cargo.toml",
        "[package]\nname = \"demo-lib\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.85\"\n",
    );
    library_project.write(
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"demo-lib\"\nversion = \"0.1.0\"\n",
    );
    library_project.write("src/lib.rs", "pub fn demo() {}\n");
    fs::remove_file(library_project.0.join("src/main.rs")).unwrap();
    library_project.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.85.0\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
    );
    let mut library_doc: toml::Value =
        toml::from_str(&changie_config(true, "ubuntu-24.04")).unwrap();
    let acme_table = library_doc["acme"].as_table_mut().unwrap();
    let ci_table = acme_table["modules"]["ci"].as_table_mut().unwrap();
    ci_table.insert("enabled".into(), true.into());
    acme_table["modules"]["merge"]["enabled"] = true.into();
    let ci_table = acme_table["modules"]["ci"].as_table_mut().unwrap();
    ci_table.insert(
        "steps".into(),
        toml::Value::Array(
            [
                "cargo fmt --all -- --check",
                "cargo clippy --locked --all-targets --all-features -- -D warnings",
                "cargo test --locked --all-features",
                "cargo doc --locked --no-deps --all-features",
            ]
            .into_iter()
            .enumerate()
            .map(|(index, command)| {
                toml::Value::Table(toml::Table::from_iter([
                    ("name".into(), format!("Check {index}").into()),
                    ("command".into(), command.into()),
                ]))
            })
            .collect(),
        ),
    );
    let library_config = toml::to_string(&library_doc).unwrap();
    sync(&library_config, &library_project.0, false).unwrap();
    let parsed_library = FactoryConfig::from_toml(&library_config).unwrap();
    let library_report =
        run_doctor_with_compiled_inputs(&parsed_library, &library_project.0, &paginated, None);
    assert!(check_doctor(&library_report, "local.release-intent.changelog-workflow").passed);
    assert!(check_doctor(&library_report, "local.release-intent.release-workflow").passed);
    assert!(
        !library_report
            .checks
            .iter()
            .any(|check| check.id.contains("changelog-check-yml")
                || check.id.contains("release-intent-yml")),
        "library doctor must not duplicate release_intent workflow checks"
    );
}

#[test]
fn sync_enforces_ownership_safety_and_render_to_directory_requires_root() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let enabled = changie_config(true, "ubuntu-24.04");
    let parsed = FactoryConfig::from_toml(&enabled).unwrap();

    // Non-root-aware render_to_directory must reject enabled release_intent.
    let err = acme::render::render_to_directory(&parsed, &project.0.join("out"))
        .expect_err("render_to_directory must require an explicit repository root");
    assert!(err.to_string().contains("repository root"));

    // Unowned conflicting file blocks sync before writes.
    project.write(".github/workflows/changelog-check.yml", "# conflicting\n");
    assert!(sync(&enabled, &project.0, false).is_err());
    assert!(
        !project
            .0
            .join(".github/workflows/release-intent.yml")
            .exists()
    );

    // Exact-byte adoption succeeds when unowned file matches planned bytes.
    let rendered = project.0.join("rendered");
    render(&enabled, &project.0, &rendered).unwrap();
    let exact = fs::read(rendered.join(".github/workflows/changelog-check.yml")).unwrap();
    project.write(".github/workflows/changelog-check.yml", &exact);
    sync(&enabled, &project.0, false).expect("exact unowned workflow should be adopted");

    // Sync recreates a missing owned output.
    fs::remove_file(project.0.join(".github/workflows/release-intent.yml")).unwrap();
    let recreated = sync(&enabled, &project.0, false).unwrap();
    assert_eq!(
        recreated.creates,
        vec![".github/workflows/release-intent.yml"]
    );
    assert!(
        project
            .0
            .join(".github/workflows/release-intent.yml")
            .is_file()
    );

    // Edited owned file blocks removal on disable before any write.
    project.write(".github/workflows/changelog-check.yml", "# manual edit\n");
    let disabled = changie_config(false, "ubuntu-24.04");
    assert!(sync(&disabled, &project.0, false).is_err());
    assert!(
        project
            .0
            .join(".github/workflows/release-intent.yml")
            .is_file()
    );
}
