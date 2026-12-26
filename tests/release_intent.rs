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
    doc["acme"]["toolchain"]["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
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

#[test]
fn rendered_checks_require_the_manifest_pin_from_the_trusted_base() {
    for (tool, expected, config) in [
        ("changie", "1.27.0", changie_config(true, "ubuntu-24.04")),
        ("trellis", "1.9.0", trellis_config()),
    ] {
        let project = TempProject::new();
        changie_project(
            &project,
            "mise.toml",
            &format!("[tools]\n{tool} = '{expected}'\n"),
        );
        project.write("gleam.toml", "[tools.trellis]\n");
        let rendered = project.0.join("rendered");
        render(&config, &project.0, &rendered).unwrap();
        for filename in ["changelog-check.yml", "release-intent.yml"] {
            let workflow =
                fs::read_to_string(rendered.join(".github/workflows").join(filename)).unwrap();
            let step = workflow
                .split("      - name: ")
                .find(|step| {
                    step.starts_with("Validate trusted ") && step.contains("id: trusted-version")
                })
                .unwrap();
            let script = literal_block_scalar(step, "run").unwrap();
            for (trusted, valid) in [
                (format!("[tools]\n{tool} = '{expected}'\n"), true),
                (format!("[tools]\n{tool} = 'v{expected}'\n"), true),
                (
                    format!("[tools]\n{tool} = {{ version = '{expected}', source = 'keep' }}\n"),
                    true,
                ),
                ("[tools]\n".to_owned(), false),
                (format!("[tools]\n{tool} = '1.2.3'\n"), false),
                (format!("[tools]\n{tool} = 'latest'\n"), false),
                (format!("[tools]\n{tool} = '{expected}-01'\n"), false),
                (
                    format!("[tools]\n{tool} = '{expected}+unexpected'\n"),
                    false,
                ),
            ] {
                let (result, tool_used) = run_trusted_pin_validation(
                    &project,
                    tool,
                    &script,
                    &trusted,
                    filename == "release-intent.yml",
                );
                assert_eq!(
                    result.status.success(),
                    valid,
                    "{tool}: {trusted}: {}",
                    String::from_utf8_lossy(&result.stderr)
                );
                assert_eq!(tool_used, valid, "{tool}: {filename}: {trusted}");
            }
        }
    }
}

fn run_trusted_pin_validation(
    project: &TempProject,
    tool: &str,
    script: &str,
    trusted: &str,
    release: bool,
) -> (std::process::Output, bool) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let runner = TempProject::new();
    runner.write("acme-trusted-mise.toml", trusted);
    if release {
        project.write("mise.toml", trusted);
    }
    let python = Command::new("python3")
        .args(["-c", "import sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(python.status.success());
    runner.write("mise", format!(
        "#!/bin/sh\nif [ \"$1\" = install ] && [ \"$2\" = {tool} ]; then : > \"$RUNNER_TEMP/tool-used\"; exit 0; fi\n[ \"$1\" = '-C' ] && [ \"$3\" = 'which' ] && [ \"$4\" = 'python3' ] || exit 99\nprintf '%s\\n' '{}'\n",
        String::from_utf8(python.stdout).unwrap().trim()
    ));
    fs::set_permissions(runner.0.join("mise"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("/bin/cp", runner.0.join("cp")).unwrap();
    let result = Command::new("/bin/bash")
        .args([
            "-euo",
            "pipefail",
            "-c",
            &format!("{script}\nmise install {tool}\n"),
        ])
        .current_dir(&project.0)
        .env("PATH", &runner.0)
        .env("RUNNER_TEMP", &runner.0)
        .env("GITHUB_WORKSPACE", &project.0)
        .env("GITHUB_ENV", runner.0.join("env"))
        .env("GITHUB_OUTPUT", runner.0.join("output"))
        .output()
        .unwrap();
    if !result.status.success() {
        assert!(
            !runner.0.join("output").exists(),
            "bad trusted pin reached downstream tool setup"
        );
    }
    (result, runner.0.join("tool-used").exists())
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
fn managed_trellis_repairs_drift_and_relinquishes_only_the_marker() {
    let project = TempProject::new();
    project.write("gleam.toml", "[tools.trellis]\n");
    let path = project.0.join("mise.toml");
    let original = "[tools.\"github:tylerbutler/trellis\"]\nversion = 'latest' # keep\nother = 1\n";
    project.write("mise.toml", original);
    let config = trellis_config();
    assert!(!sync(&config, &project.0, true).unwrap().is_clean());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    sync(&config, &project.0, false).unwrap();
    let managed = fs::read_to_string(&path).unwrap();
    assert!(managed.contains("trellis release-intent integration"));
    assert!(managed.contains("version = '1.9.0' # keep"));
    assert!(sync(&config, &project.0, true).unwrap().is_clean());
    project.write("mise.toml", managed.replace("1.9.0", "latest"));
    let report = sync(&config, &project.0, false).unwrap();
    assert!(report.to_string().contains("local drift"));
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    sync(&base_factory(), &project.0, false).unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        original.replace("latest", "1.9.0")
    );
    let record: Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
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

#[cfg(unix)]
#[test]
fn changelog_check_rejects_a_head_only_pin_when_the_trusted_base_is_latest() {
    use std::os::unix::fs::PermissionsExt;

    let project = TempProject::new();
    changie_project(&project, "mise.toml", "[tools]\nchangie = \"1.27.0\"\n");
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
    runner.write("acme-trusted-mise.toml", "[tools]\nchangie = \"latest\"\n");
    let python = Command::new("python3")
        .args(["-c", "import sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(python.status.success());
    let python = String::from_utf8(python.stdout).unwrap();
    runner.write(
        "mise",
        format!("#!/bin/sh\nprintf '%s\\n' '{}'\n", python.trim()),
    );
    fs::set_permissions(runner.0.join("mise"), fs::Permissions::from_mode(0o755)).unwrap();
    let output = Command::new("/bin/bash")
        .args(["-euo", "pipefail", "-c", &script])
        .current_dir(&project.0)
        .env("PATH", &runner.0)
        .env("RUNNER_TEMP", &runner.0)
        .env("GITHUB_WORKSPACE", &project.0)
        .env("GITHUB_ENV", runner.0.join("github-env"))
        .env("GITHUB_OUTPUT", runner.0.join("github-output"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Trusted mise config must define one exact Changie version.")
    );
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
fn changie_handoff_rejects_comma_labels_only_for_the_enabled_composition() {
    for (intent_enabled, publisher_enabled, label, valid) in [
        (true, true, "release, reviewed", false),
        (true, false, "release, reviewed", true),
        (false, true, "release, reviewed", true),
        (true, true, "release: reviewed", true),
    ] {
        let input = changie_config(intent_enabled, "ubuntu-24.04").replace(
            "[acme.modules.release]\nenabled = false",
            &format!(
                "[acme.modules.release]\nenabled = {publisher_enabled}\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"{label}\""
            ),
        );
        assert_eq!(
            FactoryConfig::from_toml(&input).is_ok(),
            valid,
            "unexpected composition validation for {label:?}"
        );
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
    project.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.85\"\n");
    project.write("src/main.rs", "fn main() {}\n");
    project.write("LICENSE", "Reviewed license\n");
    project.write("CHANGELOG.md", "# Changelog\n\n## 1.0.0\n\nChanges.\n");
    let document = changie_config(true, "ubuntu-24.04").replace(
        "[acme.modules.release]\nenabled = false",
        "[acme.modules.release]\nenabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"",
    );
    project.write(
        "dist-workspace.toml",
        include_str!("../modules/github-release-execution/assets/dist-workspace.toml"),
    );
    (project, document)
}

#[test]
fn changie_handoff_uses_the_selected_publishers_literal_release_label() {
    let (project, document) = cargo_dist_changie_project();
    let destination = project.0.join("rendered");
    render(&document, &project.0, &destination).unwrap();
    let workflow =
        fs::read_to_string(destination.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(workflow.contains("labels: \"release: reviewed\""));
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
        .env("ACME_PREPARATION_BIN", project.0.join("tools/acme"))
        .env("ORDER", project.0.join("order"))
        .env("FAIL_LOCK", if fail_lock { "true" } else { "false" })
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
fn cargo_dist_post_batch_records_snapshot_after_lock_and_project_preparation() {
    for update_lock in [false, true] {
        for project_command in [None, Some("printf 'project\\n' >> \"$ORDER\"")] {
            let (project, mut document) = cargo_dist_changie_project();
            if update_lock {
                document =
                    document.replace("update_cargo_lock = false", "update_cargo_lock = true");
            }
            if let Some(command) = project_command {
                writeln!(
                    document,
                    "\nprepare_command = {}",
                    serde_json::to_string(command).unwrap()
                )
                .unwrap();
            }
            let out = project.0.join("out");
            render(&document, &project.0, &out).unwrap();
            let workflow =
                fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
            let result = run_post_batch(&project, &workflow, false, None, &[]);
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let mut expected = String::new();
            if update_lock {
                expected.push_str("lock\n");
            }
            if project_command.is_some() {
                expected.push_str("project\n");
            }
            expected.push_str("snapshot\n");
            assert_eq!(
                fs::read_to_string(project.0.join("order")).unwrap(),
                expected
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn cargo_dist_post_batch_stops_before_snapshot_when_native_preparation_fails() {
    for (command, fail_lock) in [
        ("printf 'project\\n' >> \"$ORDER\" || true", true),
        ("printf 'project\\n' >> \"$ORDER\"; exit 23", false),
        ("set -e; false; printf 'continued\\n' >> \"$ORDER\"", false),
        ("false; printf 'continued\\n' >> \"$ORDER\"", false),
        ("false | cat; printf 'continued\\n' >> \"$ORDER\"", false),
    ] {
        let (project, document) = cargo_dist_changie_project();
        let document = format!(
            "{}\nprepare_command = {}\n",
            document.replace("update_cargo_lock = false", "update_cargo_lock = true"),
            serde_json::to_string(command).unwrap(),
        );
        let out = project.0.join("out");
        render(&document, &project.0, &out).unwrap();
        let workflow =
            fs::read_to_string(out.join(".github/workflows/release-intent.yml")).unwrap();
        let result = run_post_batch(&project, &workflow, fail_lock, None, &[]);
        assert!(!result.status.success());
        let order = fs::read_to_string(project.0.join("order")).unwrap_or_default();
        assert!(!order.contains("snapshot"));
        if fail_lock {
            assert!(order.is_empty());
        }
    }
}

#[cfg(unix)]
fn isolated_python_tools(project: &TempProject, runner: &TempProject) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;

    let python = Command::new("python3")
        .args(["-c", "import sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(python.status.success());
    let python = String::from_utf8(python.stdout).unwrap();
    project.write("tools/python3", "#!/bin/sh\nexit 87\n");
    project.write(
        "tools/mise",
        format!(
            "#!{}\nimport os, sys\n\
             assert sys.argv[1:] == ['-C', os.environ['RUNNER_TEMP'], 'which', 'python3']\n\
             expected = os.path.join(os.environ['RUNNER_TEMP'], '.tool-versions')\n\
             assert os.environ['MISE_CONFIG_FILE'] == expected\n\
             assert os.environ['MISE_GLOBAL_CONFIG_FILE'] == expected\n\
             assert os.environ['MISE_CEILING_PATHS'] == os.environ['RUNNER_TEMP']\n\
             assert os.environ['MISE_IGNORED_CONFIG_PATHS'] == os.getcwd()\n\
             print(sys.executable)\n",
            python.trim(),
        ),
    );
    for name in ["python3", "mise"] {
        fs::set_permissions(
            project.0.join(format!("tools/{name}")),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    runner.write(".tool-versions", "python 3.11.13\n");
    let original = std::env::var_os("PATH").unwrap();
    std::env::join_paths(
        std::iter::once(project.0.join("tools")).chain(std::env::split_paths(&original)),
    )
    .unwrap()
}

#[cfg(unix)]
#[test]
fn cargo_dist_preparation_uses_the_selected_checkout_relative_config_path() {
    let (project, document) = cargo_dist_changie_project();
    let document = document.replace("update_cargo_lock = false", "update_cargo_lock = true");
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
    let result = run_post_batch(&project, &workflow, false, Some(config_path), &[]);
    assert!(result.status.success(), "{result:?}");
    let (_, preflight) = workflow
        .split_once("      - name: Validate release preparation baseline\n")
        .unwrap();
    let release_script = literal_block_scalar(preflight, "run").unwrap();
    let ci = fs::read_to_string(out.join(".github/workflows/ci.yml")).unwrap();
    let (_, check) = ci
        .split_once("name: Installed release compatibility\n")
        .expect("generated CI must check installed release compatibility");
    let command = check
        .lines()
        .find_map(|line| line.trim().strip_prefix("run: "))
        .unwrap();
    let ci_script = if command.starts_with('"') {
        serde_json::from_str::<String>(command).unwrap()
    } else {
        command.to_owned()
    };
    project.write(
        ".github/acme/prepare-release.py",
        fs::read(out.join(".github/acme/prepare-release.py")).unwrap(),
    );
    let cache = TempProject::new();
    for path in [
        "acme-release-preparation/bin/acme".to_owned(),
        format!(
            "acme/release-preparation/{}/1.85/bin/acme",
            env!("CARGO_PKG_VERSION")
        ),
    ] {
        cache.write(&path, fs::read(project.0.join("tools/acme")).unwrap());
        fs::set_permissions(
            cache.0.join(path),
            fs::metadata(project.0.join("tools/acme"))
                .unwrap()
                .permissions(),
        )
        .unwrap();
    }
    for (script, path) in [
        (release_script, isolated_python_tools(&project, &cache)),
        (ci_script, std::env::var_os("PATH").unwrap()),
    ] {
        let result = Command::new("bash")
            .args(["-c", &script])
            .env("PATH", path)
            .env("GITHUB_WORKSPACE", &project.0)
            .env("RUNNER_TEMP", &cache.0)
            .env("XDG_CACHE_HOME", &cache.0)
            .env("GITHUB_ENV", cache.0.join("github-env"))
            .env("GITHUB_PATH", cache.0.join("github-path"))
            .env("ORDER", project.0.join("order"))
            .env("EXPECTED_CONFIG_PATH", config_path)
            .env("EXPECTED_ACME_VERSION", env!("CARGO_PKG_VERSION"))
            .current_dir(&project.0)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "release compatibility preflight failed with {}: {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let exported = fs::read_to_string(cache.0.join("github-env")).unwrap();
    let mut environment: Vec<_> = exported
        .lines()
        .map(|line| line.split_once('=').unwrap())
        .collect();
    environment.push(("EXPECTED_RUSTUP_TOOLCHAIN", "1.85"));
    let result = run_post_batch(&project, &workflow, false, Some(config_path), &environment);
    assert!(
        result.status.success(),
        "post-batch lost the provisioned Rust channel: {}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn cargo_dist_snapshot_preparation_requires_a_concrete_nonbootstrap_acme_pin() {
    let (project, document) = cargo_dist_changie_project();
    let document = document.replace("bootstrap = false", "bootstrap = true");
    let out = project.0.join("out");
    let failure = render(&document, &project.0, &out).unwrap_err();
    assert!(failure.contains("concrete"), "{failure}");
    assert!(!out.exists());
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
    let tools = "[tools]\ntrellis = \"1.9.0\"\npython = \"3.12.8\"\n";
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
        "[tools]\n\"github:tylerbutler/trellis\" = { version = \"1.9.0\" }\ngleam = \"1.12.0\"\n",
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
        let expected_changie = matches!(version, "1.27.0" | "v1.27.0");
        assert_eq!(
            changie_result.is_ok(),
            expected_changie,
            "Changie pin: {version}"
        );
        assert_eq!(
            changie_output.exists(),
            expected_changie,
            "Changie pin: {version}"
        );

        let trellis = TempProject::new();
        trellis.write("gleam.toml", "[tools.trellis]\nversion = \"1.8.2\"\n");
        trellis.write("mise.toml", format!("[tools]\ntrellis = \"{version}\"\n"));
        let trellis_output = trellis.0.join("trellis-output");
        let trellis_result = render(&trellis_config(), &trellis.0, &trellis_output);
        let expected_trellis = matches!(version, "1.9.0" | "v1.9.0");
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
    assert_eq!(swapped.updates.len(), 3);
    assert!(swapped.updates.iter().any(|path| path == ".mise.toml"));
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
    let run_changie =
        |outcome: &str, has_entries: &str, needs: &str, hint: &str, preview: &str| -> String {
            let status = Command::new("python3")
                .args(["-c", &changie_script])
                .env("RUNNER_TEMP", &runner_temp.0)
                .env("CHECK_OUTCOME", outcome)
                .env("HAS_ENTRIES", has_entries)
                .env("NEEDS_ENTRY", needs)
                .env("MISSING_HINT", hint)
                .env("PREVIEW", preview)
                .status()
                .expect("python3 must run sticky comment script");
            assert!(status.success());
            fs::read_to_string(runner_temp.0.join("acme-changelog-comment.md")).unwrap()
        };

    let failed = run_changie("failure", "true", "", "Add entry", "");
    assert!(failed.contains("failed before completing"));
    assert!(!failed.contains("passed"));

    let skipped = run_changie("skipped", "", "", "Add entry", "");
    assert!(skipped.contains("failed before completing"));
    assert!(!skipped.contains("passed"));

    // When the PR adds an entry, the action skips its requirement step.
    // Then `needs-entry` is empty, and only `has-entries` shows the result.
    let with_entry = run_changie("success", "true", "", "Add entry", "### Added");
    assert!(
        with_entry.contains("The changelog check passed"),
        "{with_entry}"
    );
    assert!(!with_entry.contains("failed before completing"));
    assert!(with_entry.contains("Added"));

    let missing_outputs = run_changie("success", "", "", "Add entry", "");
    assert!(missing_outputs.contains("failed before completing"));
    assert!(!missing_outputs.contains("passed"));

    let needs_entry = run_changie(
        "success",
        "false",
        "true",
        "Ping @team to run `changie new`",
        "<script>@evil</script> [link](https://example.com)",
    );
    assert!(needs_entry.contains("A changelog entry is required"));
    assert!(needs_entry.contains("@\u{200b}team"));
    assert!(needs_entry.contains("@\u{200b}evil"));
    assert!(needs_entry.contains("&lt;script&gt;"));
    assert!(!needs_entry.contains("<script>"));

    let passed = run_changie("success", "false", "false", "Add entry", "### Added");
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
