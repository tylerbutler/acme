use acme::{FactoryConfig, config::factory_schema};
use acme::{
    GitHubError, GitHubTransport, run_doctor_fix_with_compiled_inputs,
    run_doctor_with_compiled_inputs,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("../factory/factory.toml");
static NEXT_PROJECT: AtomicU64 = AtomicU64::new(0);

struct TempProject(PathBuf);

impl TempProject {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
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
    FACTORY
        .replace(
            "[acme.modules.intake]\nenabled = true",
            "[acme.modules.intake]\nenabled = false",
        )
        .replace(
            "[acme.modules.spec]\nenabled = true",
            "[acme.modules.spec]\nenabled = false",
        )
        .replace(
            "[acme.modules.build_cloud]\nenabled = true",
            "[acme.modules.build_cloud]\nenabled = false",
        )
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
                workflow.contains("changie-version: ${{ steps.trusted-version.outputs.version }}")
            );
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
            assert!(workflow.contains("python 3.11.13"));
            assert!(workflow.contains("MISE_CONFIG_FILE: /dev/null"));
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
fn trellis_render_resolves_tools_from_trusted_mise_before_pr_checkout() {
    let project = TempProject::new();
    project.write(
        "mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = { version = \"1.8.2\" }\ngleam = \"1.12.0\"\n",
    );
    project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
    let output = project.0.join("rendered");
    render(&trellis_config(), &project.0, &output).expect("Trellis prerequisites should render");

    let changelog =
        fs::read_to_string(output.join(".github/workflows/changelog-check.yml")).unwrap();
    let release = fs::read_to_string(output.join(".github/workflows/release-intent.yml")).unwrap();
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
    assert!(changelog.contains("TRELLIS_GLEAM_BIN"));
    assert!(changelog.contains("requested_version"));
    assert!(changelog.contains("tomllib.load"));
    assert!(changelog.contains("python 3.11.13"));
    assert!(release.contains("tomllib.load"));
    assert!(!changelog.contains("run: trellis "));
    assert!(release.contains("phase: prepare"));
    assert!(release.contains("REQUESTED_REF: ${{ github.ref }}"));
    assert!(!release.contains("GITHUB_REF: ${{ github.ref }}"));
    assert!(release.contains("trellis_version"));
    assert!(!release.contains("HEXPM_API_KEY"));
    let version_check = release
        .find("Validate trusted mise config and release ref")
        .unwrap();
    let mise_setup = release.find("Set up trusted project tools").unwrap();
    assert!(version_check < mise_setup);
    assert!(release.contains("! -L mise.toml"));
    assert!(release.contains("github:tylerbutler/trellis"));
    assert_workflow_pins(&changelog);
    assert_workflow_pins(&release);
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
        let result = render(&changie_config(true, "ubuntu-24.04"), &project.0, &output);
        assert!(result.is_err(), "accepted {mise_state} mise config");
        assert!(
            !output.exists(),
            "wrote output for {mise_state} mise config"
        );
    }
}

#[test]
fn trellis_preflight_rejects_moving_versions_invalid_toml_and_ambiguous_aliases() {
    for mise in [
        "[tools]\ntrellis = \"latest\"\n",
        "[tools]\ntrellis = \"1.8.2\"\n\"github:tylerbutler/trellis\" = \"1.8.2\"\n",
        "[tools]\ntrellis = { version = 1.8 }\n",
        "[tools\n trellis = \"1.8.2\"\n",
    ] {
        let project = TempProject::new();
        project.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        project.write(".mise.toml", mise);
        let output = project.0.join("output");
        let error = render(&trellis_config(), &project.0, &output)
            .expect_err("unsafe Trellis mise config should be rejected");
        assert!(!output.exists());
        assert!(!error.is_empty());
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
fn omitted_and_disabled_release_intent_have_identical_normalized_config() {
    let omitted = FactoryConfig::from_toml(&base_factory()).unwrap();
    let disabled = FactoryConfig::from_toml(&changie_config(false, "ubuntu-24.04")).unwrap();

    assert_eq!(
        serde_json::to_vec(&omitted).unwrap(),
        serde_json::to_vec(&disabled).unwrap()
    );
}
