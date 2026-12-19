use acme::{FactoryConfig, config::factory_schema};
use acme::{
    GitHubError, GitHubTransport, run_doctor_fix_with_compiled_inputs,
    run_doctor_with_compiled_inputs,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
const MANAGED_MARKER: &str = "# Managed by Acme. Edit acme.modules.release_intent.changie.pin_version in the factory config (default: factory/factory.toml).";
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
    doc["acme"]["toolchain"]["acme"]["target_version"] = env!("CARGO_PKG_VERSION").into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    doc["acme"]["modules"]["spec"]["enabled"] = false.into();
    doc["acme"]["modules"]["build_cloud"]["enabled"] = false.into();
    toml::to_string(&doc).expect("factory fixture should serialize")
}

fn changie_config(enabled: bool, runner: &str) -> String {
    format!(
        "{}

[acme.modules.release_intent]
enabled = {enabled}
implementation = \"changie\"
runs_on = \"{runner}\"

[acme.modules.release_intent.changie]
version_files = [\"Cargo.toml:package.version\"]
update_cargo_lock = false
",
        base_factory()
    )
}

fn managed_changie_config(version: &str) -> String {
    changie_config(true, "ubuntu-24.04").replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        &format!(
            "version_files = [\"Cargo.toml:package.version\"]\npin_management = \"managed\"\npin_version = \"{version}\""
        ),
    )
}

fn trellis_config() -> String {
    format!(
        "{}

[acme.modules.release_intent]
enabled = true
implementation = \"trellis\"

[acme.modules.release_intent.trellis]
release_mode = \"hex\"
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

fn sync(config_text: &str, root: &Path, check: bool) -> Result<acme::render::SyncReport, String> {
    let config = FactoryConfig::from_toml(config_text).map_err(|error| error.to_string())?;
    acme::render::sync_repository(&config, root, check).map_err(|error| error.to_string())
}

fn changie_project(project: &TempProject, mise_name: &str, mise_contents: &str) {
    project.write(
        ".changie.yaml",
        "changesDir: .changes\nunreleasedDir: unreleased\n",
    );
    project.write(
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"1.0.0\"\n",
    );
    project.write(mise_name, mise_contents);
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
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

fn literal_block_scalar(yaml: &str, key: &str) -> Option<String> {
    let lines: Vec<_> = yaml.lines().collect();
    let key_line = lines
        .iter()
        .position(|line| line.trim_start() == format!("{key}: |"))?;
    let parent_indent = lines[key_line].len() - lines[key_line].trim_start().len();
    let content_lines: Vec<_> = lines
        .iter()
        .skip(key_line + 1)
        .take_while(|line| {
            line.trim().is_empty() || line.len() - line.trim_start().len() > parent_indent
        })
        .copied()
        .collect();
    let content_indent = content_lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()?;
    Some(format!(
        "{}\n",
        content_lines
            .iter()
            .map(|line| {
                if line.trim().is_empty() {
                    ""
                } else {
                    line.get(content_indent..).unwrap_or("")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

#[test]
fn release_intent_accepts_changie_with_each_supported_runner() {
    for runner in ["ubuntu-26.04", "ubuntu-24.04", "ubuntu-22.04"] {
        let input = changie_config(true, runner);
        assert_schema_matches_parser(&input);
        let config =
            FactoryConfig::from_toml(&input).expect("valid Changie release intent should parse");
        let serialized = serde_json::to_value(config).unwrap();
        assert_eq!(serialized["modules"]["release_intent"]["runs_on"], runner);
    }
}

#[test]
fn changie_pin_modes_are_schema_aligned_and_keep_legacy_defaults() {
    let validated = changie_config(true, "ubuntu-24.04");
    assert_schema_matches_parser(&validated);
    let legacy = serde_json::to_value(FactoryConfig::from_toml(&validated).unwrap()).unwrap();
    assert!(
        legacy["modules"]["release_intent"]["changie"]
            .get("pin_management")
            .is_none()
    );
    assert!(
        legacy["modules"]["release_intent"]["changie"]
            .get("pin_version")
            .is_none()
    );

    let managed = validated.replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        "version_files = [\"Cargo.toml:package.version\"]\npin_management = \"managed\"\npin_version = \"v1.27.0-rc.1+build.2\"",
    );
    assert_schema_matches_parser(&managed);
    let configured = FactoryConfig::from_toml(&managed).unwrap();
    let changie = configured.modules.release_intent.unwrap().changie.unwrap();
    assert_eq!(
        changie.pin_management,
        acme::config::ChangiePinManagement::Managed
    );
    assert_eq!(changie.pin_version.as_deref(), Some("v1.27.0-rc.1+build.2"));

    let unmanaged = validated.replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        "version_files = [\"Cargo.toml:package.version\"]\npin_management = \"unmanaged\"",
    );
    assert_schema_matches_parser(&unmanaged);
    assert_schema_matches_parser(&validated.replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        "version_files = [\"Cargo.toml:package.version\"]\npin_management = \"managed\"",
    ));
    for invalid in [
        managed.replace("v1.27.0-rc.1+build.2", "latest"),
        unmanaged.replace(
            "pin_management = \"unmanaged\"",
            "pin_management = \"validated\"\npin_version = \"1.27.0\"",
        ),
        unmanaged.replace(
            "pin_management = \"unmanaged\"",
            "pin_management = \"unmanaged\"\npin_version = \"1.27.0\"",
        ),
        unmanaged.replace(
            "pin_management = \"unmanaged\"",
            "pin_management = \"future\"",
        ),
    ] {
        assert_schema_matches_parser(&invalid);
    }
}

#[test]
fn changie_render_uses_validated_mise_versions_and_is_deterministic() {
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
            assert!(
                workflow.contains(
                    "changie-version: ${{ steps.trusted-version.outputs.action-version }}"
                )
            );
            assert!(workflow.contains("action_version=\"v${version#v}\""));
            let version_check = workflow
                .find("Validate trusted mise config and Changie pin")
                .or_else(|| workflow.find("Validate trusted Changie pin before setup"))
                .unwrap_or_else(|| panic!("missing runtime pin check in:\n{workflow}"));
            let mise_setup = workflow
                .find("Set up trusted")
                .or_else(|| workflow.find("Set up project tools"))
                .unwrap();
            assert!(version_check < mise_setup);
            assert!(workflow.contains("! -L mise.toml"));
            assert!(workflow.contains("requested_version"));
            assert!(workflow.contains("tomllib.load"));
            assert!(workflow.contains("jdx/mise-action@"));
            assert!(workflow.contains("# ratchet:jdx/mise-action@"));
            assert!(workflow.contains("working_directory: ${{ runner.temp }}"));
            assert!(!workflow.contains("tylerbutler/actions/mise-setup"));
            assert!(workflow.contains("MISE_CONFIG_FILE: ${{ runner.temp }}/.tool-versions"));
            assert!(workflow.contains("MISE_GLOBAL_CONFIG_FILE:"));
            assert!(workflow.contains("MISE_IGNORED_CONFIG_PATHS:"));
            assert!(!workflow.contains("MISE_CONFIG_FILE: /dev/null"));
            assert!(!workflow.ends_with("\n\n"));
            assert_workflow_pins(&workflow);
            if path == ".github/workflows/release-intent.yml" {
                assert_eq!(
                    literal_block_scalar(&workflow, "version-files").as_deref(),
                    Some("Cargo.toml:package.version\n"),
                    "literal YAML block must contain the raw version-file entry"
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
#[allow(clippy::cognitive_complexity, clippy::too_many_lines)]
fn managed_changie_sync_reconciles_pin_marker_record_and_form() {
    let project = TempProject::new();
    changie_project(
        &project,
        "mise.toml",
        "[tools]\njust = \"latest\"\nchangie = '1.27.0' # local preview\n",
    );
    let config = managed_changie_config("1.27.0");
    sync(&changie_config(true, "ubuntu-24.04"), &project.0, false).unwrap();
    let mise_path = project.0.join("mise.toml");
    let mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("'1.27.0'", "'latest'");
    fs::write(&mise_path, mise).unwrap();
    let rendered = project.0.join("rendered");
    assert!(render(&config, &project.0, &rendered).is_err());
    assert!(!rendered.exists());

    let before_check = snapshot(&project.0);
    let preview = sync(&config, &project.0, true).unwrap();
    assert!(!preview.is_clean());
    assert_eq!(snapshot(&project.0), before_check);
    let preview_text = preview.to_string();
    assert!(preview_text.contains("release_intent mise.toml key=tools.changie"));
    assert!(preview_text.contains("form=string"));
    assert!(preview_text.contains("current=\"latest\""));
    assert!(preview_text.contains("configured=\"1.27.0\""));

    sync(&config, &project.0, false).unwrap();
    let mut mise = fs::read_to_string(&mise_path).unwrap();
    assert!(mise.contains(&format!(
        "{MANAGED_MARKER}\nchangie = '1.27.0' # local preview"
    )));
    let record_path = project.0.join("factory/managed-files.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 2);
    assert_eq!(
        record["settings"],
        json!([{
            "module": "release_intent",
            "path": "mise.toml",
            "key": ["tools", "changie"],
            "form": "string",
            "last_value": "1.27.0"
        }])
    );
    assert!(sync(&config, &project.0, true).unwrap().is_clean());

    let rendered = project.0.join("rendered");
    render(&config, &project.0, &rendered).unwrap();
    assert!(!rendered.join("mise.toml").exists());
    assert!(!rendered.join(".mise.toml").exists());
    assert!(!rendered.join("factory/managed-files.json").exists());

    mise = mise.replace(&format!("{MANAGED_MARKER}\n"), "");
    fs::write(&mise_path, &mise).unwrap();
    let before_check = snapshot(&project.0);
    let preview = sync(&config, &project.0, true).unwrap();
    assert!(preview.to_string().contains("marker=restore"));
    assert_eq!(snapshot(&project.0), before_check);
    sync(&config, &project.0, false).unwrap();

    let next = managed_changie_config("1.28.0");
    let before_check = snapshot(&project.0);
    let preview = sync(&next, &project.0, true).unwrap();
    assert!(preview.to_string().contains("recorded=\"1.27.0\""));
    assert!(preview.to_string().contains("configured=\"1.28.0\""));
    assert_eq!(snapshot(&project.0), before_check);
    sync(&next, &project.0, false).unwrap();
    assert!(
        fs::read_to_string(&mise_path)
            .unwrap()
            .contains("changie = '1.28.0' # local preview")
    );

    mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("'1.28.0'", "'1.26.0'");
    fs::write(&mise_path, &mise).unwrap();
    let preview = sync(&next, &project.0, true).unwrap();
    assert!(preview.to_string().contains("recorded=\"1.28.0\""));
    assert!(preview.to_string().contains("current=\"1.26.0\""));
    assert_eq!(fs::read_to_string(&mise_path).unwrap(), mise);
    sync(&next, &project.0, false).unwrap();
    assert!(
        fs::read_to_string(&mise_path)
            .unwrap()
            .contains("changie = '1.28.0' # local preview")
    );

    let update_and_drift = managed_changie_config("1.29.0");
    mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("'1.28.0'", "'1.26.0'");
    fs::write(&mise_path, &mise).unwrap();
    sync(&update_and_drift, &project.0, false).unwrap();
    assert!(
        fs::read_to_string(&mise_path)
            .unwrap()
            .contains("changie = '1.29.0' # local preview")
    );

    let record_only = managed_changie_config("1.30.0");
    mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("'1.29.0'", "'1.30.0'");
    fs::write(&mise_path, &mise).unwrap();
    let before_check = snapshot(&project.0);
    let preview = sync(&record_only, &project.0, true).unwrap();
    assert!(preview.metadata_changed);
    assert!(preview.updates.is_empty());
    assert!(preview.to_string().contains("recorded=\"1.29.0\""));
    assert!(preview.to_string().contains("current=\"1.30.0\""));
    assert_eq!(snapshot(&project.0), before_check);
    sync(&record_only, &project.0, false).unwrap();
    assert_eq!(
        fs::read(&mise_path).unwrap(),
        before_check[Path::new("mise.toml")]
    );

    mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace(&format!("{MANAGED_MARKER}\n"), "")
        .replace("changie = '1.30.0' # local preview\n", "");
    fs::write(&mise_path, &mise).unwrap();
    sync(&record_only, &project.0, false).unwrap();
    mise = fs::read_to_string(&mise_path).unwrap();
    assert!(mise.contains(&format!("{MANAGED_MARKER}\nchangie = \"1.30.0\"")));

    mise = mise.replace(
        &format!("{MANAGED_MARKER}\nchangie = \"1.30.0\"\n"),
        &format!("{MANAGED_MARKER}\nchangie = {{ version = \"1.30.0\", source = \"aqua\" }}\n"),
    );
    fs::write(&mise_path, &mise).unwrap();
    let preview = sync(&record_only, &project.0, true).unwrap();
    assert!(preview.metadata_changed);
    assert!(preview.to_string().contains("form=table"));
    sync(&record_only, &project.0, false).unwrap();
    record = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["settings"][0]["form"], "table");

    mise = format!(
        "[tools]\njust = \"latest\"\n{MANAGED_MARKER}\n[tools.changie]\nversion = \"1.30.0\" # local\nsource = \"aqua\"\n"
    );
    fs::write(&mise_path, &mise).unwrap();
    let preview = sync(&record_only, &project.0, true).unwrap();
    assert!(!preview.is_clean());
    assert_eq!(
        snapshot(&project.0)[Path::new("mise.toml")],
        mise.as_bytes()
    );
    sync(&record_only, &project.0, false).unwrap();
    mise = fs::read_to_string(&mise_path).unwrap();
    assert!(mise.contains(&format!(
        "[tools.changie]\n{MANAGED_MARKER}\nversion = \"1.30.0\" # local"
    )));
    assert!(!mise.contains(&format!("{MANAGED_MARKER}\n[tools.changie]")));
    assert!(sync(&record_only, &project.0, true).unwrap().is_clean());

    let validated = changie_config(true, "ubuntu-24.04");
    sync(&validated, &project.0, false).unwrap();
    mise = fs::read_to_string(&mise_path).unwrap();
    assert!(mise.contains("version = \"1.30.0\" # local"));
    assert!(!mise.contains(MANAGED_MARKER));
    record = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
}

#[test]
fn managed_changie_conflicts_fail_before_any_checkout_changes() {
    for (mise, alternate, message) in [
        (
            "[tools]\nchangie = { os = [\"linux\"] }\n",
            None,
            "needs a string version",
        ),
        (
            "[tools.other]\njust = \"latest\"\n",
            None,
            "implicit [tools] table",
        ),
        (
            "[tools]\nchangie = \"latest\"\n",
            Some("[tools]\nchangie = \"1.27.0\"\n"),
            "both root mise.toml and .mise.toml",
        ),
        ("[tools\nchangie = \"latest\"\n", None, "valid UTF-8 TOML"),
    ] {
        let project = TempProject::new();
        changie_project(&project, "mise.toml", mise);
        if let Some(alternate) = alternate {
            project.write(".mise.toml", alternate);
        }
        let before = snapshot(&project.0);
        for check in [true, false] {
            let error = sync(&managed_changie_config("1.27.0"), &project.0, check)
                .expect_err("unsafe or unsupported mise input must fail");
            assert!(error.contains(message), "{error}");
            assert_eq!(snapshot(&project.0), before);
        }
    }
}

#[test]
fn unmanaged_changie_keeps_an_exact_pin_without_claim_or_marker() {
    let project = TempProject::new();
    changie_project(
        &project,
        "mise.toml",
        "[tools]\nchangie = '1.27.0' # project\n",
    );
    let config = changie_config(true, "ubuntu-24.04").replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        "version_files = [\"Cargo.toml:package.version\"]\npin_management = \"unmanaged\"",
    );
    let before = fs::read(project.0.join("mise.toml")).unwrap();
    sync(&config, &project.0, false).unwrap();
    assert_eq!(fs::read(project.0.join("mise.toml")).unwrap(), before);
    let record: Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
}

#[cfg(unix)]
#[test]
fn changelog_check_rejects_a_head_only_pin_when_the_trusted_base_is_latest() {
    use std::os::unix::fs::PermissionsExt;

    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.28.0\"\n");
    let output = project.0.join("rendered");
    render(&changie_config(true, "ubuntu-24.04"), &project.0, &output).unwrap();
    let workflow =
        fs::read_to_string(output.join(".github/workflows/changelog-check.yml")).unwrap();
    let step = workflow
        .split("      - name: ")
        .find(|step| step.starts_with("Validate trusted Changie pin before setup\n"))
        .unwrap();
    let script = literal_block_scalar(step, "run").unwrap();

    let runner = TempProject::new();
    let runner_temp = runner.0.join("runner temp");
    let bin = runner.0.join("bin");
    fs::create_dir(&runner_temp).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(
        runner_temp.join("acme-trusted-mise.toml"),
        "[tools]\nchangie = \"latest\"\n",
    )
    .unwrap();
    let python = Command::new("python3")
        .args(["-c", "import sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(python.status.success());
    let python = String::from_utf8(python.stdout).unwrap().trim().to_owned();
    let mise = bin.join("mise");
    fs::write(&mise, format!("#!/bin/sh\nprintf '%s\\n' '{python}'\n")).unwrap();
    let mut permissions = fs::metadata(&mise).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&mise, permissions).unwrap();

    let output = Command::new("/bin/bash")
        .args(["-euo", "pipefail", "-c", &script])
        .current_dir(&project.0)
        .env("PATH", &bin)
        .env("RUNNER_TEMP", &runner_temp)
        .env("GITHUB_WORKSPACE", &project.0)
        .env("GITHUB_ENV", runner_temp.join("github-env"))
        .env("GITHUB_OUTPUT", runner_temp.join("github-output"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Trusted mise config must define one exact Changie version.")
    );
    assert!(project.0.join("mise.toml").is_file());
    assert!(
        fs::read_to_string(project.0.join("mise.toml"))
            .unwrap()
            .contains("changie = \"1.28.0\"")
    );
}

fn assert_python_config_is_isolated(project: &TempProject, config: &str, workflow_path: &str) {
    project.write(".tool-versions", "nodejs 22.14.0\n");
    let output = project.0.join("rendered");
    render(config, &project.0, &output).unwrap();
    let workflow = fs::read_to_string(output.join(workflow_path)).unwrap();
    let runner = TempProject::new();
    let runner_temp = runner.0.join("runner temp");
    fs::create_dir(&runner_temp).unwrap();

    for step in workflow.split("      - name: ").skip(1) {
        if step.starts_with("Provision isolated Python TOML parser\n") {
            for key in ["MISE_CONFIG_FILE", "MISE_GLOBAL_CONFIG_FILE"] {
                let value = step
                    .lines()
                    .find_map(|line| line.trim().strip_prefix(&format!("{key}: ")))
                    .expect("provisioning must select the isolated config");
                let config_path =
                    value.replace("${{ runner.temp }}", runner_temp.to_str().unwrap());
                assert_eq!(
                    fs::read_to_string(&config_path)
                        .unwrap_or_else(|error| panic!("{workflow_path}: {config_path}: {error}")),
                    "python 3.11.13\n",
                    "Python must be discoverable before mise setup"
                );
            }
            assert!(
                !step
                    .lines()
                    .any(|line| line.trim_start().starts_with("tool_versions:")),
                "mise-action writes tool_versions into the checkout, not working_directory"
            );
            assert_eq!(
                fs::read_to_string(project.0.join(".tool-versions")).unwrap(),
                "nodejs 22.14.0\n",
                "isolated provisioning must preserve checkout configuration"
            );
            return;
        }
        if let Some(script) = literal_block_scalar(step, "run") {
            let result = Command::new("bash")
                .args(["-euo", "pipefail", "-c", &script])
                .current_dir(&project.0)
                .env("RUNNER_TEMP", &runner_temp)
                .env("GITHUB_WORKSPACE", &project.0)
                .env("GITHUB_ENV", runner_temp.join("github-env"))
                .env("GITHUB_OUTPUT", runner_temp.join("github-output"))
                .env("EVENT_NAME", "push")
                .env("REQUESTED_REF", "refs/heads/main")
                .env("TRELLIS_BASE_BRANCH", "main")
                .output()
                .expect("bash must run workflow preparation");
            assert!(
                result.status.success(),
                "{workflow_path}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
    panic!("{workflow_path}: missing isolated Python provisioning");
}

fn assert_changie_python_config_is_isolated(workflow_path: &str) {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    assert_python_config_is_isolated(
        &project,
        &changie_config(true, "ubuntu-24.04"),
        workflow_path,
    );
}

#[test]
fn changie_changelog_prepares_python_config_at_the_provisioning_path() {
    assert_changie_python_config_is_isolated(".github/workflows/changelog-check.yml");
}

#[test]
fn changie_release_prepares_python_config_at_the_provisioning_path() {
    assert_changie_python_config_is_isolated(".github/workflows/release-intent.yml");
}

fn assert_trellis_python_config_is_isolated(workflow_path: &str, mise_name: &str) {
    let project = TempProject::new();
    let tools = "[tools]\ntrellis = \"1.8.2\"\npython = \"3.12.8\"\n";
    project.write(mise_name, tools);
    project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
    assert_python_config_is_isolated(&project, &trellis_config(), workflow_path);
    for name in ["mise.toml", ".mise.toml"] {
        let path = project.0.join(name);
        if name == mise_name {
            assert_eq!(fs::read_to_string(path).unwrap(), tools);
        } else {
            assert!(!path.try_exists().unwrap());
        }
    }
}

#[test]
fn trellis_changelog_preserves_project_tools_during_python_setup() {
    assert_trellis_python_config_is_isolated(".github/workflows/changelog-check.yml", "mise.toml");
}

#[test]
fn trellis_release_preserves_project_tools_during_python_setup() {
    assert_trellis_python_config_is_isolated(".github/workflows/release-intent.yml", ".mise.toml");
}

fn assert_trellis_release_workflow(release: &str) {
    assert!(release.contains("runs-on: ubuntu-26.04"));
    assert!(!release.contains("MISE_CONFIG_FILE: /dev/null"));
    assert!(release.contains("tomllib.load"));
    assert!(release.contains("phase: prepare"));
    assert!(release.contains("REQUESTED_REF: ${{ github.ref }}"));
    assert!(!release.contains("GITHUB_REF: ${{ github.ref }}"));
    assert!(release.contains("trellis_version"));
    assert!(!release.contains("HEXPM_API_KEY"));
    let ref_check = release.find("Check release target ref").unwrap();
    let checkout_step = release.find("Check out requested ref").unwrap();
    let version_check = release
        .find("Validate trusted mise config and Trellis pin")
        .unwrap();
    let mise_setup = release.find("Set up trusted project tools").unwrap();
    assert!(ref_check < checkout_step);
    assert!(checkout_step < version_check);
    assert!(version_check < mise_setup);
    assert!(release.contains("jdx/mise-action@"));
    assert!(release.contains("# ratchet:jdx/mise-action@"));
    assert!(release.contains("working_directory: ${{ runner.temp }}"));
    assert!(!release.contains("tylerbutler/actions/mise-setup"));
    assert!(release.contains("! -L mise.toml"));
    assert!(release.contains("github:tylerbutler/trellis"));
    assert_workflow_pins(release);
}

#[test]
fn trellis_render_resolves_tools_from_trusted_mise_before_pr_checkout() {
    let project = TempProject::new();
    project.write(
        "mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = { version = \"1.8.2\" }\ngleam = \"1.12.0\"\n",
    );
    project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
    let output = project.0.join("rendered");
    let trellis_2604 = trellis_config().replace(
        "implementation = \"trellis\"",
        "implementation = \"trellis\"\nruns_on = \"ubuntu-26.04\"",
    );
    render(&trellis_2604, &project.0, &output).expect("Trellis prerequisites should render");

    let changelog =
        fs::read_to_string(output.join(".github/workflows/changelog-check.yml")).unwrap();
    let release = fs::read_to_string(output.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(changelog.contains("runs-on: ubuntu-26.04"));
    assert!(!changelog.contains("MISE_CONFIG_FILE: /dev/null"));
    let base_checkout = changelog
        .find("github.event.pull_request.base.sha")
        .unwrap();
    let binary_resolution = changelog.find("mise which trellis").unwrap();
    let gleam_resolution = changelog.find("mise which gleam").unwrap();
    let version_check = changelog
        .find("Validate trusted Trellis pin before setup")
        .unwrap();
    let mise_setup = changelog.find("Set up trusted tools").unwrap();
    let head_checkout = changelog
        .find("github.event.pull_request.head.sha")
        .unwrap();
    assert!(version_check < mise_setup);
    assert!(changelog.contains("! -L mise.toml"));
    assert!(changelog.contains("github:tylerbutler/trellis"));
    assert!(base_checkout < binary_resolution);
    assert!(binary_resolution < head_checkout);
    assert!(gleam_resolution < head_checkout);
    assert!(changelog.contains("MISE_CONFIG_FILE"));
    assert!(changelog.contains("MISE_GLOBAL_CONFIG_FILE"));
    assert!(changelog.contains("MISE_IGNORED_CONFIG_PATHS"));
    assert!(changelog.contains("TRELLIS_GLEAM_BIN"));
    assert!(changelog.contains("requested_version"));
    assert!(changelog.contains("tomllib.load"));
    assert!(changelog.contains("jdx/mise-action@"));
    assert!(changelog.contains("# ratchet:jdx/mise-action@"));
    assert!(changelog.contains("working_directory: ${{ runner.temp }}"));
    assert!(!changelog.contains("tylerbutler/actions/mise-setup"));
    assert!(!changelog.contains("run: trellis "));
    assert_workflow_pins(&changelog);
    assert_trellis_release_workflow(&release);
}

#[test]
fn changie_preflight_does_not_suggest_init_for_existing_config_or_missing_version_file() {
    let project = TempProject::new();
    let config = changie_config(true, "ubuntu-24.04");
    let output = project.0.join("output");
    let check_error = |expected: &str| {
        let error = render(&config, &project.0, &output).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("changie init"), "{error}");
        assert!(!output.exists());
    };

    project.write(".changie.yaml", " \n");
    check_error(".changie.yaml must not be empty");
    project.write(".changie.yaml", [0xff]);
    check_error(".changie.yaml must be valid UTF-8");
    project.write(".changie.yaml", "changesDir: .changes\n");
    check_error("missing required regular file Cargo.toml");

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
    for mise_state in [
        "missing",
        "ambiguous",
        "symlink",
        "invalid-utf8",
        "invalid-toml",
        "moving",
    ] {
        let project = TempProject::new();
        project.write(".changie.yaml", "changesDir: .changes\n");
        project.write("Cargo.toml", "version = \"1.0.0\"\n");
        match mise_state {
            "missing" => {}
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
            "moving" => project.write(".mise.toml", "[tools]\nchangie = \"latest\"\n"),
            _ => unreachable!(),
        }
        let output = project.0.join("output");
        let error = render(&changie_config(true, "ubuntu-24.04"), &project.0, &output)
            .expect_err(&format!("accepted {mise_state} mise config"));
        assert!(
            !output.exists(),
            "wrote output for {mise_state} mise config"
        );
        let expected = match mise_state {
            "missing" => "expected exactly one root mise.toml or .mise.toml",
            "ambiguous" => "both root mise.toml and .mise.toml",
            "symlink" => "symlink",
            "invalid-utf8" | "invalid-toml" => "valid UTF-8 TOML",
            "moving" => "exact pinned version",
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
        ("[tools]\ntrellis = \"latest\"\n", "exact pinned version"),
        (
            "[tools]\ntrellis = \"1.8.2\"\n\"github:tylerbutler/trellis\" = \"1.8.2\"\n",
            "must not define both",
        ),
        (
            "[tools]\ntrellis = { version = 1.8 }\n",
            "exact pinned version",
        ),
        ("[tools\n trellis = \"1.8.2\"\n", "valid UTF-8 TOML"),
    ] {
        let project = TempProject::new();
        project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        project.write(".mise.toml", mise);
        let output = project.0.join("output");
        let error = render(&trellis_config(), &project.0, &output)
            .expect_err("unsafe Trellis mise config should be rejected");
        assert!(!output.exists());
        assert!(
            error.contains(expected),
            "expected error containing {expected:?}, got: {error}"
        );
    }
}

#[test]
fn workflow_and_preflight_share_exact_tool_version_validation() {
    let version_cases = [
        ("1.2.3", true),
        ("v1.2.3-alpha.1+build.2", true),
        ("1.2.3-foo..bar", false),
        ("1.2.3+build..2", false),
        ("1.2.3-.foo", false),
        ("1.2.3+bar.", false),
    ];
    let workflows = [
        include_str!("../modules/release-intent/assets/changelog-check-changie.yml.tmpl"),
        include_str!("../modules/release-intent/assets/release-intent-changie.yml.tmpl"),
        include_str!("../modules/release-intent/assets/changelog-check-trellis.yml.tmpl"),
        include_str!("../modules/release-intent/assets/release-intent-trellis.yml.tmpl"),
    ];
    let expected_pattern = r"v?(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?";
    for workflow in workflows {
        let pattern = workflow
            .split_once("re.fullmatch(r\"")
            .and_then(|(_, rest)| rest.split_once("\", version)"))
            .map(|(pattern, _)| pattern)
            .expect("workflow must use its exact-version validator");
        let versions: Vec<_> = version_cases.iter().map(|(version, _)| *version).collect();
        let expected: Vec<_> = version_cases
            .iter()
            .map(|(_, expected)| *expected)
            .collect();
        let input = serde_json::to_string(&versions).unwrap();
        let output = Command::new("python3")
            .args([
                "-c",
                "import json,re,sys; print(json.dumps([bool(re.fullmatch(sys.argv[1], v)) for v in json.loads(sys.argv[2])]))",
                pattern,
                &input,
            ])
            .output()
            .expect("Python standard-library regex should be available");
        assert!(output.status.success());
        let accepted: Vec<bool> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(accepted, expected);
        assert_eq!(pattern, expected_pattern);
    }

    for (version, expected) in version_cases {
        let changie = TempProject::new();
        changie_project(
            &changie,
            "mise.toml",
            &format!("[tools]\nchangie = \"{version}\"\n"),
        );
        let changie_output = changie.0.join("changie-output");
        let changie_result = render(
            &changie_config(true, "ubuntu-24.04"),
            &changie.0,
            &changie_output,
        );
        assert_eq!(changie_result.is_ok(), expected, "Changie pin: {version}");
        assert_eq!(changie_output.exists(), expected, "Changie pin: {version}");

        let trellis = TempProject::new();
        trellis.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        trellis.write("mise.toml", format!("[tools]\ntrellis = \"{version}\"\n"));
        let trellis_output = trellis.0.join("trellis-output");
        let trellis_result = render(&trellis_config(), &trellis.0, &trellis_output);
        assert_eq!(trellis_result.is_ok(), expected, "Trellis pin: {version}");
        assert_eq!(trellis_output.exists(), expected, "Trellis pin: {version}");
    }
}

#[test]
fn sync_swaps_definitions_and_disables_only_stable_owned_workflows() {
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

    fs::remove_file(project.0.join("mise.toml")).unwrap();
    project.write(
        ".mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = { version = \"1.8.2\" }\n",
    );
    project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
    let swapped = sync(&trellis_config(), &project.0, false).unwrap();
    assert_eq!(swapped.updates.len(), 2);
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    let owned: Vec<_> = record["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["module"] == "release_intent")
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        owned,
        [
            ".github/workflows/changelog-check.yml",
            ".github/workflows/release-intent.yml"
        ]
    );

    let disabled = changie_config(false, "ubuntu-24.04");
    let report = sync(&disabled, &project.0, false).unwrap();
    assert_eq!(report.removals.len(), 2);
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

#[test]
fn doctor_separates_managed_pin_compatibility_claim_drift_and_pending_changes() {
    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
    let managed = managed_changie_config("1.27.0");
    sync(&managed, &project.0, false).unwrap();
    let config = FactoryConfig::from_toml(&managed).unwrap();
    let github = ReleaseGitHub {
        response: Err(GitHubError::ApiFailure),
        calls: RefCell::new(Vec::new()),
    };

    let before = snapshot(&project.0);
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(check_doctor(&report, "local.release-intent.pin.compatibility").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.drift").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.pending").passed);
    assert_eq!(snapshot(&project.0), before);

    let changed_config = FactoryConfig::from_toml(&managed_changie_config("1.28.0")).unwrap();
    let report = run_doctor_with_compiled_inputs(&changed_config, &project.0, &github, None);
    assert!(check_doctor(&report, "local.release-intent.pin.compatibility").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.drift").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.pending").passed);

    let mise_path = project.0.join("mise.toml");
    let mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("1.27.0", "1.26.0");
    fs::write(&mise_path, mise).unwrap();
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(check_doctor(&report, "local.release-intent.pin.compatibility").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.drift").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.pending").passed);

    let mise = fs::read_to_string(&mise_path)
        .unwrap()
        .replace("changie = \"1.26.0\"", "changie = { version = \"1.26.0\" }");
    fs::write(&mise_path, mise).unwrap();
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(check_doctor(&report, "local.release-intent.pin.compatibility").passed);
    assert!(check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.drift").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.pending").passed);

    fs::remove_file(project.0.join("factory/managed-files.json")).unwrap();
    let report = run_doctor_with_compiled_inputs(&config, &project.0, &github, None);
    assert!(!check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.pending").passed);

    let disabled_project = TempProject::new();
    changie_project(
        &disabled_project,
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\n",
    );
    sync(&managed, &disabled_project.0, false).unwrap();
    let disabled = FactoryConfig::from_toml(&changie_config(false, "ubuntu-24.04")).unwrap();
    let report = run_doctor_with_compiled_inputs(&disabled, &disabled_project.0, &github, None);
    assert!(!check_doctor(&report, "local.release-intent.pin.claim").passed);
    assert!(!check_doctor(&report, "local.release-intent.pin.pending").passed);
}

fn check_doctor<'a>(report: &'a acme::DoctorReport, id: &str) -> &'a acme::Check {
    report.checks.iter().find(|check| check.id == id).unwrap()
}

#[test]
fn release_intent_accepts_trellis_with_its_defaulted_fields() {
    let input = trellis_config();
    assert_schema_matches_parser(&input);
    let config = FactoryConfig::from_toml(&input).expect("valid Trellis release intent parses");
    let serialized = serde_json::to_value(config).unwrap();
    assert_eq!(
        serialized["modules"]["release_intent"]["trellis"]["base_branch"],
        "main"
    );
    assert_eq!(
        serialized["modules"]["release_intent"]["trellis"]["release_branch"],
        "release/pending"
    );
    assert_eq!(
        serialized["modules"]["release_intent"]["app_id_secret"],
        "RELEASE_APP_ID"
    );
}

#[test]
fn release_intent_rejects_mismatched_and_unsafe_configuration() {
    let changie = changie_config(true, "ubuntu-24.04");
    let missing_definition = changie
        .split("[acme.modules.release_intent.changie]")
        .next()
        .unwrap();
    let mismatched_definition = changie.replace(
        "implementation = \"changie\"",
        "implementation = \"trellis\"",
    );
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
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"../Cargo.toml:package.version\"]",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = []",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.toml:package.version\"]\nversion_source = \"latest\"",
        ),
        changie.replace("implementation = \"changie\"", "implementation = \"unknown\""),
        missing_definition.to_owned(),
        mismatched_definition,
        both_definitions,
        trellis_config().replace(
            "release_mode = \"hex\"",
            "release_mode = \"hex\"\nrelease_branch = \"../main\"",
        ),
        trellis_config().replace(
            "release_mode = \"hex\"",
            "release_mode = \"hex\"\nbase_branch = \"bad branch\"",
        ),
        trellis_config().replace(
            "release_mode = \"hex\"",
            "release_mode = \"hex\"\nversion_source = \"latest\"",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.yaml:package.version\"]",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.toml:package.version\"]\npr_title_template = \"Release {branch}\"",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.toml:package.version\"]\nmissing_entry_hint = \"line\\nnext\"",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.toml:package.version\"]\nmissing_entry_hint = \"${{ secrets.RELEASE_APP_PRIVATE_KEY }}\"",
        ),
        changie.replace(
            "version_files = [\"Cargo.toml:package.version\"]",
            "version_files = [\"Cargo.toml:package.version\"]\npr_title_template = \"Release ${{ secrets.RELEASE_APP_PRIVATE_KEY }} {version}\"",
        ),
        trellis_config().replace(
            "release_mode = \"hex\"",
            "release_mode = \"hex\"\nbase_branch = \"main-${{ github.ref_name }}\"",
        ),
        trellis_config().replace(
            "release_mode = \"hex\"",
            "release_mode = \"hex\"\nrelease_branch = \"release/${{ github.ref_name }}\"",
        ),
    ];

    for input in invalid_inputs {
        assert_schema_matches_parser(&input);
        assert!(
            FactoryConfig::from_toml(&input).is_err(),
            "accepted invalid release-intent configuration:\n{input}"
        );
    }

    // Draft 7 cannot compare sibling property values; the parser enforces this cross-field rule.
    let duplicate_branches = trellis_config().replace(
        "release_mode = \"hex\"",
        "release_mode = \"hex\"\nbase_branch = \"main\"\nrelease_branch = \"main\"",
    );
    assert!(FactoryConfig::from_toml(&duplicate_branches).is_err());
}

#[test]
fn release_intent_rejects_empty_title_template_and_at_branch() {
    let empty_title = changie_config(true, "ubuntu-24.04").replace(
        "version_files = [\"Cargo.toml:package.version\"]",
        "version_files = [\"Cargo.toml:package.version\"]\npr_title_template = \"\"",
    );
    let at_branch = trellis_config().replace(
        "release_mode = \"hex\"",
        "release_mode = \"hex\"\nbase_branch = \"@\"",
    );
    for input in [empty_title, at_branch] {
        assert_schema_matches_parser(&input);
        assert!(FactoryConfig::from_toml(&input).is_err());
    }
}

#[test]
fn omitted_and_disabled_release_intent_have_identical_normalized_config() {
    let omitted = FactoryConfig::from_toml(&base_factory()).unwrap();
    let disabled = FactoryConfig::from_toml(&changie_config(false, "ubuntu-24.04")).unwrap();

    assert_eq!(
        serde_json::to_vec(&omitted).unwrap(),
        serde_json::to_vec(&disabled).unwrap()
    );
}

#[test]
fn changie_lock_refresh_renders_fixed_command_and_requires_pinned_toolchain() {
    let config = changie_config(true, "ubuntu-24.04")
        .replace("update_cargo_lock = false", "update_cargo_lock = true");

    let missing_toolchain = TempProject::new();
    changie_project(
        &missing_toolchain,
        "mise.toml",
        "[tools]\nchangie = \"1.27.0\"\n",
    );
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
    assert!(release.contains("post-batch-command: cargo update --workspace"));
    assert!(!release.ends_with("\n\n"));
}

#[test]
fn sticky_comment_builders_handle_failures_and_escape_untrusted_text() {
    let extract_python = |template: &str| -> String {
        let (_, rest) = template
            .split_once("\"${ACME_PYTHON_BIN:-python3}\" -c '")
            .expect("template must contain sticky comment builder");
        let (script, _) = rest
            .split_once("'\n")
            .expect("sticky comment script must end with quote");
        script.to_owned()
    };

    let changie_script = extract_python(include_str!(
        "../modules/release-intent/assets/changelog-check-changie.yml.tmpl"
    ));
    let runner_temp = TempProject::new();
    let run_changie = |outcome: &str, needs: &str, hint: &str, preview: &str| -> String {
        let status = Command::new("python3")
            .args(["-c", &changie_script])
            .env("RUNNER_TEMP", &runner_temp.0)
            .env("CHECK_OUTCOME", outcome)
            .env("NEEDS_ENTRY", needs)
            .env("MISSING_HINT", hint)
            .env("PREVIEW", preview)
            .status()
            .expect("python3 must run sticky comment script");
        assert!(status.success());
        fs::read_to_string(runner_temp.0.join("acme-changelog-comment.md")).unwrap()
    };

    let failed = run_changie("failure", "", "Add entry", "");
    assert!(failed.contains("failed before completing"));
    assert!(!failed.contains("passed"));

    let skipped = run_changie("skipped", "", "Add entry", "");
    assert!(skipped.contains("failed before completing"));
    assert!(!skipped.contains("passed"));

    let needs_entry = run_changie(
        "success",
        "true",
        "Ping @team to run `changie new`",
        "<script>@evil</script> [link](https://example.com)",
    );
    assert!(needs_entry.contains("A changelog entry is required"));
    assert!(needs_entry.contains("@\u{200b}team"));
    assert!(needs_entry.contains("@\u{200b}evil"));
    assert!(needs_entry.contains("&lt;script&gt;"));
    assert!(!needs_entry.contains("<script>"));

    let passed = run_changie("success", "false", "Add entry", "### Added");
    assert!(passed.contains("The changelog check passed"));
    assert!(!passed.contains("Add entry"));

    let trellis_script = extract_python(include_str!(
        "../modules/release-intent/assets/changelog-check-trellis.yml.tmpl"
    ));
    let trellis_temp = TempProject::new();
    let status = Command::new("python3")
        .args(["-c", &trellis_script])
        .env("RUNNER_TEMP", &trellis_temp.0)
        .env("CHECK_OUTCOME", "skipped")
        .env("DOCTOR_STATUS", "")
        .env("CHANGELOG_STATUS", "")
        .status()
        .expect("python3 must run Trellis sticky comment script");
    assert!(status.success());
    let missing_reports =
        fs::read_to_string(trellis_temp.0.join("trellis-changelog-comment.md")).unwrap();
    assert!(missing_reports.contains("Doctor exit: unavailable"));
    assert!(missing_reports.contains("Changelog exit: unavailable"));
    assert!(missing_reports.contains("No report produced"));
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
    let (warning, action) = message.split_once("changie init").expect(message);
    assert!(
        warning.contains("missing required regular file .changie.yaml"),
        "{message}"
    );
    assert!(warning.contains("Back up"), "{message}");
    assert!(warning.contains("CHANGELOG.md"), "{message}");
    assert!(warning.contains("overwrite"), "{message}");
    assert!(warning.contains("even without --force"), "{message}");
    assert!(action.contains("project root"), "{message}");
    assert!(action.contains("retry"), "{message}");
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
    library_project.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.85.0\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
    );
    let mut library_doc: toml::Value =
        toml::from_str(&changie_config(true, "ubuntu-24.04")).unwrap();
    let acme_table = library_doc["acme"].as_table_mut().unwrap();
    acme_table.insert("profile".into(), toml::Value::String("library".into()));
    let ci_table = acme_table["modules"]["ci"].as_table_mut().unwrap();
    ci_table.insert(
        "commands".into(),
        toml::Value::Array(
            [
                "cargo fmt --all -- --check",
                "cargo clippy --locked --all-targets --all-features -- -D warnings",
                "cargo test --locked --all-features",
                "cargo doc --locked --no-deps --all-features",
            ]
            .into_iter()
            .map(|item| toml::Value::String(item.into()))
            .collect(),
        ),
    );
    ci_table.insert(
        "step_names".into(),
        toml::Value::Array(
            ["Format", "Clippy", "Test", "Docs"]
                .into_iter()
                .map(|item| toml::Value::String(item.into()))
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
