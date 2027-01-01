use acme::external::{ExternalToolRunner, ToolOutput};
use acme::render::{SyncReport, sync_repository_with_tools};
use acme::{FactoryConfig, GitHubError, GitHubTransport, run_doctor_with_compiled_inputs};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const PR: &str = ".github/workflows/trellis-pr.yml";
const PREPARE: &str = ".github/workflows/trellis-prepare.yml";
const PUBLISH: &str = ".github/workflows/trellis-publish.yml";
const RECORD: &str = "factory/external-files.json";
const VERSION: &str = "1.11.0";

/// Report the version in the format of a released Trellis binary.
#[derive(Default)]
struct Trellis {
    calls: RefCell<Vec<String>>,
    drift: bool,
}

impl ExternalToolRunner for Trellis {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
        if executable == "git" {
            if arguments.first() == Some(&"log") {
                return Err("no recorded Git baseline".into());
            }
            assert_eq!(arguments, ["rev-parse", "--show-toplevel"]);
            return Ok(root.to_str().unwrap().as_bytes().to_vec());
        }
        assert_eq!(executable, "trellis");
        self.calls.borrow_mut().push(arguments.join(" "));
        match arguments {
            ["--version"] => Ok(format!("trellis {VERSION} (v{VERSION})\n").into_bytes()),
            ["ci", "generate", "--check"] if self.drift => Err("out of date".into()),
            ["ci", "generate", "--check"] => Ok(Vec::new()),
            _ => panic!("unexpected external command: {arguments:?}"),
        }
    }

    fn run_output(
        &self,
        _: &Path,
        executable: &str,
        arguments: &[&str],
    ) -> Result<ToolOutput, String> {
        assert_eq!(executable, "mise");
        if arguments.last() == Some(&"--version") {
            assert_eq!(
                arguments,
                [
                    "exec",
                    &format!("github:tylerbutler/trellis@{VERSION}"),
                    "--",
                    "trellis",
                    "--version"
                ]
            );
            return Ok(ToolOutput {
                code: Some(0),
                stdout: format!("trellis {VERSION}\n").into_bytes(),
                stderr: Vec::new(),
            });
        }
        assert_eq!(
            arguments,
            [
                "exec",
                &format!("github:tylerbutler/trellis@{VERSION}"),
                "--",
                "trellis",
                "ci",
                "generate",
                "--check"
            ]
        );
        self.calls.borrow_mut().push(arguments.join(" "));
        Ok(ToolOutput {
            code: Some(i32::from(self.drift)),
            stdout: if self.drift {
                format!("{PUBLISH}: out of date\n").into_bytes()
            } else {
                Vec::new()
            },
            stderr: Vec::new(),
        })
    }
}

struct NoTools;

impl ExternalToolRunner for NoTools {
    fn run(&self, _: &Path, _: &str, _: &[&str]) -> Result<Vec<u8>, String> {
        panic!("check mode must not run tools");
    }
}

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = Self(std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-trellis-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        project.write(
            "gleam.toml",
            "name = \"demo\"\nversion = \"1.0.0\"\n[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n",
        );
        project.write(
            "mise.toml",
            &format!("[tools]\n\"github:tylerbutler/trellis\" = \"{VERSION}\"\n"),
        );
        project.write(PR, "name: Trellis PR\n");
        project.write(
            PREPARE,
            "app-id: ${{ secrets.RELEASE_APP_ID }}\nprivate-key: ${{ secrets.RELEASE_APP_PRIVATE_KEY }}\n",
        );
        project.write(PUBLISH, "HEXPM_API_KEY: ${{ secrets.HEXPM_API_KEY }}\n");
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn json(&self, path: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(path)).unwrap()).unwrap()
    }

    fn sync(&self, modules: &str) -> Result<SyncReport, String> {
        self.sync_with(modules, false, &Trellis::default())
    }

    fn check(&self, modules: &str) -> Result<SyncReport, String> {
        self.sync_with(modules, true, &NoTools)
    }

    fn sync_with(
        &self,
        modules: &str,
        check: bool,
        tools: &impl ExternalToolRunner,
    ) -> Result<SyncReport, String> {
        sync_repository_with_tools(&config(modules), &self.0, check, None, tools)
            .map_err(|error| error.to_string())
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const INTENT: &str = "[acme.modules.release_intent]\nenabled = true\nimplementation = 'trellis'\n";
const RELEASE: &str = "[acme.modules.release]\nenabled = true\nimplementation = 'trellis'\n";

fn document(modules: &str) -> String {
    format!(
        "[acme]\nschema_version = 2\nversion = '{}'\nrepository = 'owner/demo'\n[acme.modules.toolchain]\nenabled = true\nimplementation = 'mise'\n[acme.modules.ci]\nenabled = false\n[acme.modules.merge]\nenabled = false\n{modules}",
        env!("CARGO_PKG_VERSION")
    )
}

fn config(modules: &str) -> FactoryConfig {
    FactoryConfig::from_toml(&document(modules)).unwrap()
}

fn both() -> String {
    format!("{INTENT}{RELEASE}")
}

fn assert_recovery(error: &str) {
    let executable = std::env::current_exe().unwrap();
    let executable = executable.to_str().unwrap().replace('\'', "'\\''");
    assert!(
        error.contains(&format!(
            "mise exec github:tylerbutler/trellis@{VERSION} -- '{executable}' sync"
        )),
        "{error}"
    );
}

#[test]
fn each_module_records_only_its_own_generated_workflows() {
    for (modules, expected) in [
        (
            INTENT.to_owned(),
            json!([["release_intent", [PR, PREPARE]], ["trellis", [PUBLISH]]]),
        ),
        (
            RELEASE.to_owned(),
            json!([
                ["github-release-execution", [PUBLISH]],
                ["trellis", [PR, PREPARE]]
            ]),
        ),
        (
            both(),
            json!([
                ["release_intent", [PR, PREPARE]],
                ["github-release-execution", [PUBLISH]]
            ]),
        ),
    ] {
        let project = Project::new();
        project.sync(&modules).unwrap();
        let recorded: Vec<_> = project.json(RECORD)["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| {
                assert_eq!(tool["tool"], "trellis");
                assert_eq!(tool["version"], VERSION);
                let outputs: Vec<_> = tool["outputs"].as_object().unwrap().keys().collect();
                json!([tool["module"], outputs])
            })
            .collect();
        assert_eq!(json!(recorded), expected);
        assert!(project.check(&modules).unwrap().is_clean());
    }
}

#[test]
fn trellis_owns_the_workflows_and_acme_owns_none() {
    let project = Project::new();
    project.sync(&both()).unwrap();
    let managed = fs::read_to_string(project.0.join("factory/managed-files.json")).unwrap();
    assert!(!managed.contains("trellis-"), "{managed}");
    for path in [
        ".github/workflows/acme-release.yml",
        ".github/acme/release.py",
        ".github/workflows/release-intent.yml",
        ".github/workflows/changelog-check.yml",
    ] {
        assert!(!project.0.join(path).exists(), "{path}");
    }
    assert_eq!(
        fs::read_to_string(project.0.join(PR)).unwrap(),
        "name: Trellis PR\n"
    );
}

#[test]
fn a_release_version_bump_keeps_the_record_current() {
    let project = Project::new();
    project.sync(&both()).unwrap();
    project.write(
        "gleam.toml",
        "name = \"demo\"\nversion = \"1.1.0\"\n[tools.trellis.ci]\nworkflows = [\"pr\", \"release\"]\n",
    );
    assert!(project.check(&both()).unwrap().is_clean());
}

#[test]
fn check_reports_an_edited_workflow_and_sync_reports_generator_drift() {
    let project = Project::new();
    project.sync(&both()).unwrap();
    project.write(PUBLISH, "name: edited\n");
    let error = project.check(&both()).unwrap_err();
    assert!(error.contains("trellis ci generate"), "{error}");
    assert_recovery(&error);
    let before = fs::read(project.0.join(RECORD)).unwrap();
    let stale = Trellis {
        drift: true,
        ..Trellis::default()
    };
    let error = project.sync_with(&both(), false, &stale).unwrap_err();
    assert!(
        error.contains("possible manual edit") && error.contains(PUBLISH),
        "{error}"
    );
    assert_recovery(&error);
    assert!(!error.contains("cargo-dist"), "{error}");
    assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
    project.sync(&both()).unwrap();
    assert!(project.check(&both()).unwrap().is_clean());
}

#[test]
fn sync_names_a_workflow_that_was_not_generated() {
    let project = Project::new();
    fs::remove_file(project.0.join(PUBLISH)).unwrap();
    project.sync(INTENT).unwrap();
    let error = project.sync(&both()).unwrap_err();
    assert!(
        error.contains(PUBLISH) && error.contains("trellis ci generate"),
        "{error}"
    );
    assert_recovery(&error);
}

#[cfg(unix)]
#[test]
fn recovery_runs_the_local_binary_despite_a_different_acme_on_path() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let project = Project::new();
    fs::remove_file(project.0.join(PUBLISH)).unwrap();
    project.write("factory/factory.toml", &document(&both()));
    project.write(".tools/acme", "#!/bin/sh\nexit 99\n");
    project.write(
        ".tools/mise",
        &format!(
            "#!/bin/sh\n\
             test \"$1\" = exec || exit 91\n\
             test \"$2\" = github:tylerbutler/trellis@{VERSION} || exit 92\n\
             test \"$3\" = -- || exit 93\n\
             shift 3\n\
             exec \"$@\"\n"
        ),
    );
    for tool in ["acme", "mise"] {
        fs::set_permissions(
            project.0.join(".tools").join(tool),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let executable = project.0.join(".tools/acme's local $build");
    fs::copy(env!("CARGO_BIN_EXE_acme"), &executable).unwrap();
    let output = Command::new(&executable)
        .current_dir(&project.0)
        .arg("sync")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    let recovery = error
        .split('`')
        .find_map(|command| command.strip_suffix(" sync"))
        .unwrap();
    let output = Command::new("/bin/sh")
        .current_dir(&project.0)
        .env("PATH", project.0.join(".tools"))
        .args(["-c", &format!("{recovery} --version")])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("acme {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn sync_runs_only_the_pinned_trellis() {
    let project = Project::new();
    project.write(
        "mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = '1.9.0'\n",
    );
    let trellis = Trellis::default();
    project.sync_with(&both(), false, &trellis).unwrap();
    assert_eq!(
        *trellis.calls.borrow(),
        [
            format!("exec github:tylerbutler/trellis@{VERSION} -- trellis ci generate --check"),
            format!("exec github:tylerbutler/trellis@{VERSION} -- trellis ci generate --check")
        ]
    );
}

#[test]
fn sync_adds_a_trellis_pin_before_generation() {
    let project = Project::new();
    project.write("mise.toml", "[tools]\ngleam = \"1.16.0\"\n");
    project.sync(&both()).unwrap();
    assert!(
        fs::read_to_string(project.0.join("mise.toml"))
            .unwrap()
            .contains(VERSION)
    );
    project.write(
        "mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = \"1.10.0\"\n",
    );
    project.sync(&both()).unwrap();
    assert!(
        fs::read_to_string(project.0.join("mise.toml"))
            .unwrap()
            .contains(VERSION)
    );
}

#[test]
fn missing_trellis_pin_adds_the_installable_name() {
    let project = Project::new();
    fs::remove_file(project.0.join("mise.toml")).unwrap();
    project.sync(&both()).unwrap();
    assert!(
        fs::read_to_string(project.0.join("mise.toml"))
            .unwrap()
            .contains(&format!("\"github:tylerbutler/trellis\" = \"{VERSION}\""))
    );
    assert!(project.check(&both()).unwrap().is_clean());
}

#[test]
fn existing_trellis_pins_keep_their_name_options_and_ownership() {
    for key in ["trellis", "github:tylerbutler/trellis"] {
        let project = Project::new();
        let original = format!("[tools.\"{key}\"]\nversion = '{VERSION}'\nother = 1\n");
        project.write("mise.toml", &original);
        project.sync(&both()).unwrap();
        let managed = fs::read_to_string(project.0.join("mise.toml")).unwrap();
        assert!(managed.contains(&format!("[tools.\"{key}\"]")), "{managed}");
        assert!(managed.contains("other = 1"), "{managed}");
        let record = project.json("factory/managed-files.json");
        let pin = &record["settings"][0];
        assert_eq!(pin["owner"], "toolchain");
        assert_eq!(pin["setting"], "trellis");
        assert_eq!(pin["key"], json!(["tools", key]));
        assert_eq!(pin["last_value"], VERSION);
        project.sync(&both()).unwrap();
        assert_eq!(
            fs::read_to_string(project.0.join("mise.toml")).unwrap(),
            managed
        );
        assert_eq!(project.json("factory/managed-files.json"), record);
        assert!(project.check(&both()).unwrap().is_clean());
    }
}

#[test]
fn trellis_modules_take_no_settings_and_do_not_mix_with_other_tools() {
    let schema = serde_json::to_value(acme::config::factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let schema_accepts = |modules: &str| {
        let document: toml::Value = toml::from_str(&document(modules)).unwrap();
        validator.is_valid(&serde_json::to_value(document).unwrap())
    };
    assert!(schema_accepts(&both()));
    for modules in [
        format!("{INTENT}runs_on = 'ubuntu-24.04'\n"),
        format!("{INTENT}app_id_secret = 'OTHER_APP_ID'\n"),
        format!("{INTENT}[acme.modules.release_intent.trellis]\nrelease_mode = 'hex'\n"),
        format!("{RELEASE}hex_api_key_secret = 'HEX_API_KEY'\n"),
        RELEASE.replace("'trellis'", "'trellis_hex'"),
    ] {
        assert!(
            FactoryConfig::from_toml(&document(&modules)).is_err(),
            "{modules}"
        );
        assert!(!schema_accepts(&modules), "{modules}");
    }
    for modules in [
        format!("{INTENT}{}", RELEASE.replace("'trellis'", "'cargo_dist'")),
        format!("{}{RELEASE}", INTENT.replace("'trellis'", "'changie'")),
    ] {
        let error = FactoryConfig::from_toml(&document(&modules))
            .unwrap_err()
            .to_string();
        assert!(error.contains("trellis"), "{error}");
        let disabled = modules.replacen("enabled = true", "enabled = false", 1);
        FactoryConfig::from_toml(&document(&disabled)).unwrap();
    }
}

#[test]
fn sync_repairs_the_trellis_pin_and_removes_only_its_marker() {
    let project = Project::new();
    let path = project.0.join("mise.toml");
    let original = "[tools.\"github:tylerbutler/trellis\"]\nversion = 'latest' # keep\nother = 1\n";
    project.write("mise.toml", original);
    project.sync(&both()).unwrap();
    let managed = fs::read_to_string(&path).unwrap();
    assert!(managed.contains("# Managed by Acme."), "{managed}");
    assert!(managed.contains(&format!("version = '{VERSION}' # keep")));
    project.write("mise.toml", &managed.replace(VERSION, "latest"));
    assert!(!project.check(&both()).unwrap().is_clean());
    project.sync(&both()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), managed);
    project.sync("").unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        original.replace("latest", VERSION)
    );
}

#[test]
fn switching_from_changie_removes_the_acme_workflows() {
    let project = Project::new();
    project.write(".changie.yaml", "changesDir: .changes\n");
    let changie = INTENT.replace("'trellis'", "'changie'");
    project.sync(&changie).unwrap();
    let workflow = project.0.join(".github/workflows/release-intent.yml");
    assert!(workflow.is_file());
    project.sync(&both()).unwrap();
    assert!(!workflow.exists());
    assert!(project.0.join(PREPARE).is_file());
}

#[test]
fn migrating_from_trellis_hex_removes_the_old_publisher_unless_it_is_in_use() {
    let publisher = ".github/workflows/acme-release.yml";
    let helper = ".github/acme/release.py";
    let project = Project::new();
    let entries: Vec<_> = [helper, publisher]
        .iter()
        .map(|path| {
            project.write(path, "old\n");
            json!({
                "module": "github-release-execution",
                "path": path,
                "sha256": hex::encode(Sha256::digest(b"old\n")),
            })
        })
        .collect();
    let record =
        json!({"format_version": 1, "acme_version": "0.13.0", "entries": entries}).to_string();
    project.write("factory/managed-files.json", &record);
    let caller = ".github/workflows/other.yml";
    project.write(caller, "run: python3 .github/acme/release.py\n");
    let error = project.sync(&both()).unwrap_err();
    assert!(error.contains("other.yml"), "{error}");
    assert!(project.0.join(publisher).exists());
    fs::remove_file(project.0.join(caller)).unwrap();
    project.sync(&both()).unwrap();
    assert!(!project.0.join(publisher).exists());
    assert!(!project.0.join(helper).exists());
}

struct Secrets(&'static [&'static str]);

impl GitHubTransport for Secrets {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        if !endpoint.contains("/actions/secrets") {
            return Err(GitHubError::ApiFailure);
        }
        let secrets: Vec<_> = self.0.iter().map(|name| json!({"name": name})).collect();
        Ok(vec![
            json!({"total_count": secrets.len(), "secrets": secrets}),
        ])
    }
}

#[test]
fn doctor_checks_the_record_and_the_secrets_that_the_workflows_name() {
    let project = Project::new();
    project.sync(&both()).unwrap();
    let github = Secrets(&["RELEASE_APP_ID", "RELEASE_APP_PRIVATE_KEY"]);
    let result = |modules: &str, id: &str| {
        run_doctor_with_compiled_inputs(&config(modules), &project.0, &github, None)
            .checks
            .iter()
            .find(|check| check.id == id)
            .map(|check| check.passed)
    };
    for (id, passed) in [
        ("local.trellis.prerequisites", true),
        ("local.trellis.external-files", true),
        ("github.trellis.secret.RELEASE_APP_ID", true),
        ("github.trellis.secret.RELEASE_APP_PRIVATE_KEY", true),
        ("github.trellis.secret.HEXPM_API_KEY", false),
    ] {
        assert_eq!(result(&both(), id), Some(passed), "{id}");
    }
    project.sync(INTENT).unwrap();
    assert_eq!(
        result(INTENT, "github.trellis.secret.HEXPM_API_KEY"),
        Some(false)
    );
    project.write(PR, "name: edited\n");
    assert_eq!(result(&both(), "local.trellis.external-files"), Some(false));
    let report = run_doctor_with_compiled_inputs(&config(&both()), &project.0, &github, None);
    assert!(
        !report
            .checks
            .iter()
            .any(|check| check.id.contains("cargo-dist") || check.id.starts_with("local.release")),
    );
}

#[derive(Default)]
struct Generator {
    calls: RefCell<Vec<String>>,
    failure: Option<&'static str>,
    partial: bool,
    truncate: bool,
}

impl Generator {
    fn expected(
        root: &Path,
        version: &str,
        generate: bool,
    ) -> std::collections::BTreeMap<String, String> {
        let gleam: toml::Value =
            toml::from_str(&fs::read_to_string(root.join("gleam.toml")).unwrap()).unwrap();
        let selected = gleam["tools"]["trellis"]["ci"]["workflows"]
            .as_array()
            .unwrap();
        let has = |name| selected.iter().any(|value| value.as_str() == Some(name));
        let name = gleam["name"].as_str().unwrap();
        let pin = fs::read_to_string(root.join("mise.toml"))
            .unwrap_or_default()
            .contains("trellis");
        [("pr", PR), ("prepare", PREPARE), ("publish", PUBLISH)]
            .into_iter()
            .filter(|(kind, _)| has(kind) || *kind != "pr" && has("release"))
            .map(|(_, path)| {
                let existing = fs::read_to_string(root.join(path)).unwrap_or_default();
                let action = existing
                    .lines()
                    .find(|line| line.contains("- uses: "))
                    .unwrap_or("  - uses: actions/checkout@original # v1");
                let env = if pin {
                    String::new()
                } else if !generate {
                    existing
                        .lines()
                        .find(|line| line.contains("TRELLIS_VERSION:"))
                        .map_or_else(
                            || format!("  TRELLIS_VERSION: \"{version}\"\n"),
                            |line| format!("{line}\n"),
                        )
                } else {
                    format!("  TRELLIS_VERSION: \"{version}\"\n")
                };
                (
                    path.into(),
                    format!(
                        "# Generated by Trellis {version}\nname: {name}\n{env}steps:\n{action}\n"
                    ),
                )
            })
            .collect()
    }

    fn seed(project: &Project, version: &str) {
        for (path, contents) in Self::expected(&project.0, version, true) {
            project.write(&path, &contents);
        }
    }
}

impl ExternalToolRunner for Generator {
    fn run(&self, root: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
        assert_eq!(executable, "git");
        match arguments {
            ["rev-parse", "--show-toplevel"] => Ok(root.to_str().unwrap().as_bytes().to_vec()),
            ["rev-parse", "--git-path", "info/exclude"] => Ok(b".git/info/exclude\n".to_vec()),
            ["init", "--quiet", "--template=", "--initial-branch=acme"] | ["add", "--all"] => {
                Ok(Vec::new())
            }
            [
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                "*gleam.toml",
            ] if !root.join(".git").exists() => Ok(b"gleam.toml\0".to_vec()),
            ["--literal-pathspecs", "add", "--force", "--", _] => Ok(Vec::new()),
            ["log" | "show" | "ls-files", ..] => {
                let output = std::process::Command::new("git")
                    .current_dir(root)
                    .args(arguments)
                    .output()
                    .unwrap();
                if output.status.success() {
                    Ok(output.stdout)
                } else {
                    Err(String::from_utf8_lossy(&output.stderr).into_owned())
                }
            }
            _ => panic!("unexpected Git command: {arguments:?}"),
        }
    }

    fn run_output(
        &self,
        root: &Path,
        executable: &str,
        arguments: &[&str],
    ) -> Result<ToolOutput, String> {
        assert_eq!(executable, "mise");
        assert_eq!(&arguments[..1], ["exec"]);
        let version = arguments[1]
            .strip_prefix("github:tylerbutler/trellis@")
            .unwrap();
        if arguments.last() == Some(&"--version") {
            assert_eq!(&arguments[2..], ["--", "trellis", "--version"]);
            return Ok(ToolOutput {
                code: Some(0),
                stdout: format!("trellis {version}\n").into_bytes(),
                stderr: Vec::new(),
            });
        }
        assert_eq!(&arguments[2..6], ["--", "trellis", "ci", "generate"]);
        assert!(!arguments.contains(&"--force"));
        self.calls.borrow_mut().push(arguments.join(" "));
        let check = arguments.last() == Some(&"--check");
        let fail = self.failure == Some("preflight")
            || self.failure == Some("generate") && !check
            || self.failure == Some("postflight") && self.calls.borrow().len() > 1;
        if fail && self.truncate {
            fs::write(root.join(PR), "# Generated by Trellis\nname:").unwrap();
            return Err("interrupted during workflow write".into());
        }
        if fail && !self.partial {
            return Ok(ToolOutput {
                code: Some(if self.failure == Some("preflight") {
                    1
                } else {
                    3
                }),
                stdout: Vec::new(),
                stderr: b"mise ERROR download or generator failure".to_vec(),
            });
        }
        let expected = Self::expected(root, version, !check);
        let mut drift = Vec::new();
        for path in [
            PR,
            PREPARE,
            PUBLISH,
            ".github/workflows/trellis-release.yml",
        ] {
            let current = fs::read_to_string(root.join(path)).ok();
            let wanted = expected.get(path);
            if current.as_ref() == wanted {
                continue;
            }
            let problem = match (&current, wanted) {
                (None, Some(_)) => "missing",
                (Some(_), None) => "no longer configured",
                _ => "out of date",
            };
            drift.push(format!("{path}: {problem}\n"));
            if !check {
                assert!(
                    fs::read_to_string(root.join("mise.toml"))
                        .unwrap()
                        .contains(VERSION)
                );
                if current
                    .as_ref()
                    .is_some_and(|text| text.contains("TRELLIS_VERSION: \"9.0.0\""))
                {
                    return Err(
                        "workflow uses trellis 9.0.0; upgrade trellis before regenerating".into(),
                    );
                }
                match wanted {
                    Some(text) => fs::write(root.join(path), text).unwrap(),
                    None => fs::remove_file(root.join(path)).unwrap(),
                }
                if fail {
                    return Err("interrupted after one workflow".into());
                }
            }
        }
        Ok(ToolOutput {
            code: Some(i32::from(check && !drift.is_empty())),
            stdout: drift.concat().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

#[test]
fn one_sync_generates_missing_workflows_and_the_next_is_clean() {
    for pin in [None, Some("1.9.0"), Some("9.0.0")] {
        let project = Project::new();
        for path in [PR, PREPARE, PUBLISH] {
            fs::remove_file(project.0.join(path)).unwrap();
        }
        if let Some(pin) = pin {
            project.write(
                "mise.toml",
                &format!("[tools]\n\"github:tylerbutler/trellis\" = '{pin}'\n"),
            );
        } else {
            fs::remove_file(project.0.join("mise.toml")).unwrap();
        }
        let generator = Generator::default();
        let report = project.sync_with(&both(), false, &generator).unwrap();
        for path in [PR, PREPARE, PUBLISH] {
            assert!(report.creates.contains(&path.into()));
        }
        assert_eq!(generator.calls.borrow().len(), 4);
        assert!(
            generator
                .calls
                .borrow()
                .iter()
                .all(|call| call.contains(&format!("trellis@{VERSION}")))
        );
        assert!(project.json(RECORD).get("pending").is_none());
        assert!(project.check(&both()).unwrap().is_clean());
        generator.calls.borrow_mut().clear();
        assert!(
            project
                .sync_with(&both(), false, &generator)
                .unwrap()
                .is_clean()
        );
        assert_eq!(generator.calls.borrow().len(), 1);
    }
}

#[test]
fn recorded_version_check_allows_an_upgrade_but_not_an_edit() {
    for edited in [false, true] {
        let project = Project::new();
        Generator::seed(&project, "1.9.0");
        project.sync(&both()).unwrap();
        let mut record = project.json(RECORD);
        for tool in record["tools"].as_array_mut().unwrap() {
            tool["version"] = json!("1.9.0");
        }
        project.write(RECORD, &record.to_string());
        if edited {
            let text = fs::read_to_string(project.0.join(PR)).unwrap();
            project.write(PR, &(text + "# manual edit\n"));
        }
        project.write(
            "mise.toml",
            "[tools]\n\"github:tylerbutler/trellis\" = '1.9.0'\n",
        );
        let generator = Generator::default();
        let result = project.sync_with(&both(), false, &generator);
        if edited {
            assert!(result.unwrap_err().contains(PR));
            assert!(
                generator
                    .calls
                    .borrow()
                    .iter()
                    .any(|call| call.contains("trellis@1.9.0"))
            );
            assert_eq!(project.json(RECORD), record);
            assert!(
                fs::read_to_string(project.0.join("mise.toml"))
                    .unwrap()
                    .contains("1.9.0")
            );
        } else {
            result.unwrap();
            assert!(project.check(&both()).unwrap().is_clean());
        }
    }
}

#[test]
fn action_pins_and_tool_pins_survive_settings_changes_without_conflicts() {
    let project = Project::new();
    Generator::seed(&project, VERSION);
    project
        .sync_with(&both(), false, &Generator::default())
        .unwrap();
    for path in [PR, PREPARE, PUBLISH] {
        let text = fs::read_to_string(project.0.join(path))
            .unwrap()
            .replace("@original # v1", "@updated # v2");
        project.write(path, &text);
    }
    assert!(project.check(&both()).unwrap().is_clean());
    project.write(
        "gleam.toml",
        "name = 'changed'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\n",
    );
    project
        .sync_with(&both(), false, &Generator::default())
        .unwrap();
    for path in [PR, PREPARE, PUBLISH] {
        let text = fs::read_to_string(project.0.join(path)).unwrap();
        assert!(text.contains("@updated # v2") && text.contains("name: changed"));
    }
    for version in ["1.9.0", VERSION] {
        let project = Project::new();
        fs::remove_file(project.0.join("mise.toml")).unwrap();
        Generator::seed(&project, VERSION);
        project.sync(&both()).unwrap();
        let text = fs::read_to_string(project.0.join(PR)).unwrap();
        project.write(
            PR,
            &text
                .replace(VERSION, version)
                .replace(&format!("Trellis {version}"), &format!("Trellis {VERSION}")),
        );
        project
            .sync_with(&both(), false, &Generator::default())
            .unwrap();
        assert!(
            !fs::read_to_string(project.0.join(PR))
                .unwrap()
                .contains("TRELLIS_VERSION")
        );
    }
}

#[test]
fn every_trellis_target_is_protected_before_any_sync_write() {
    for path in [
        PR,
        PREPARE,
        PUBLISH,
        ".github/workflows/trellis-release.yml",
    ] {
        let project = Project::new();
        Generator::seed(&project, VERSION);
        project.write(".github/workflows/trellis-release.yml", "# retired\n");
        project.sync(&both()).unwrap();
        project.write(path, "# manual edit\n");
        let before = project.json(RECORD);
        let managed = fs::read(project.0.join("factory/managed-files.json")).unwrap();
        project.write(
            "mise.toml",
            "[tools]\n\"github:tylerbutler/trellis\" = '1.9.0'\n",
        );
        let error = project
            .sync_with(INTENT, false, &Generator::default())
            .unwrap_err();
        assert!(error.contains(path), "{error}");
        assert_eq!(project.json(RECORD), before);
        assert_eq!(
            fs::read(project.0.join("factory/managed-files.json")).unwrap(),
            managed
        );
        assert!(
            fs::read_to_string(project.0.join("mise.toml"))
                .unwrap()
                .contains("1.9.0")
        );
    }
}

#[test]
fn unedited_workflows_no_longer_selected_are_deleted_and_listed() {
    let project = Project::new();
    Generator::seed(&project, VERSION);
    project
        .sync_with(&both(), false, &Generator::default())
        .unwrap();
    project.write(
        "gleam.toml",
        "name = 'demo'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'prepare']\n",
    );
    let report = project
        .sync_with(INTENT, false, &Generator::default())
        .unwrap();
    assert!(report.removals.contains(&PUBLISH.into()));
    assert!(!project.0.join(PUBLISH).exists());
    assert!(project.check(INTENT).unwrap().is_clean());
}

#[test]
fn omitted_unselected_workflow_is_not_accepted_as_validated() {
    struct IgnoredUnselected(Generator);
    impl ExternalToolRunner for IgnoredUnselected {
        fn run(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<Vec<u8>, String> {
            self.0.run(root, executable, arguments)
        }

        fn run_output(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<ToolOutput, String> {
            let mut output = self.0.run_output(root, executable, arguments)?;
            if arguments.last() == Some(&"--check") {
                let stdout = String::from_utf8(output.stdout).unwrap();
                output.stdout = stdout
                    .split_inclusive('\n')
                    .filter(|line| !line.starts_with(PUBLISH))
                    .collect::<String>()
                    .into_bytes();
                if output.stdout.is_empty() {
                    output.code = Some(0);
                }
            }
            Ok(output)
        }
    }

    let project = Project::new();
    Generator::seed(&project, VERSION);
    project
        .sync_with(&both(), false, &Generator::default())
        .unwrap();
    project.write(PUBLISH, "name: edited without generated marker\n");
    project.write(
        "gleam.toml",
        "name = 'demo'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'prepare']\n",
    );
    let record = fs::read(project.0.join(RECORD)).unwrap();
    let managed = fs::read(project.0.join("factory/managed-files.json")).unwrap();
    let error = project
        .sync_with(INTENT, false, &IgnoredUnselected(Generator::default()))
        .unwrap_err();
    assert!(error.contains(PUBLISH), "{error}");
    assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), record);
    assert_eq!(
        fs::read(project.0.join("factory/managed-files.json")).unwrap(),
        managed
    );
}

#[test]
fn failed_generation_and_partial_generation_leave_a_recoverable_pending_record() {
    for first in [false, true] {
        for failure in ["postflight", "generate"] {
            for partial in [false, true] {
                let project = Project::new();
                if first {
                    for path in [PR, PREPARE, PUBLISH] {
                        fs::remove_file(project.0.join(path)).unwrap();
                    }
                } else {
                    Generator::seed(&project, VERSION);
                    project
                        .sync_with(&both(), false, &Generator::default())
                        .unwrap();
                    project.write("gleam.toml", "name = 'changed'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\n");
                }
                let generator = Generator {
                    failure: Some(failure),
                    partial,
                    ..Generator::default()
                };
                assert!(project.sync_with(&both(), false, &generator).is_err());
                assert_eq!(project.json(RECORD)["pending"], true);
                let before = fs::read(project.0.join(RECORD)).unwrap();
                assert!(project.check(&both()).unwrap_err().contains("pending"));
                assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
                project
                    .sync_with(&both(), false, &Generator::default())
                    .unwrap();
                assert!(project.check(&both()).unwrap().is_clean());
            }
        }
    }
}

#[test]
fn interrupted_generation_never_truncates_checkout_workflows() {
    for first in [false, true] {
        let project = Project::new();
        if first {
            for path in [PR, PREPARE, PUBLISH] {
                fs::remove_file(project.0.join(path)).unwrap();
            }
        } else {
            Generator::seed(&project, VERSION);
            project
                .sync_with(&both(), false, &Generator::default())
                .unwrap();
            project.write("gleam.toml", "name = 'changed'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\n");
        }
        let before: Vec<_> = [PR, PREPARE, PUBLISH]
            .map(|path| fs::read(project.0.join(path)).ok())
            .into();
        let generator = Generator {
            failure: Some("generate"),
            truncate: true,
            ..Generator::default()
        };
        let error = project.sync_with(&both(), false, &generator).unwrap_err();
        assert!(
            error.contains("interrupted during workflow write"),
            "{error}"
        );
        for (path, bytes) in [PR, PREPARE, PUBLISH].into_iter().zip(before) {
            assert_eq!(fs::read(project.0.join(path)).ok(), bytes, "{path}");
        }
        assert!(project.check(&both()).unwrap_err().contains("pending"));
        project
            .sync_with(&both(), false, &Generator::default())
            .unwrap();
        assert!(project.check(&both()).unwrap().is_clean());
    }
}

#[test]
fn interrupted_managed_updates_resume_only_exact_planned_bytes() {
    struct BlockManaged {
        generator: Generator,
        path: PathBuf,
        blocked: RefCell<bool>,
    }
    impl ExternalToolRunner for BlockManaged {
        fn run(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<Vec<u8>, String> {
            if arguments == ["rev-parse", "--show-toplevel"] && !*self.blocked.borrow() {
                fs::remove_file(&self.path).unwrap();
                fs::create_dir(&self.path).unwrap();
                *self.blocked.borrow_mut() = true;
            }
            self.generator.run(root, executable, arguments)
        }

        fn run_output(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<ToolOutput, String> {
            self.generator.run_output(root, executable, arguments)
        }
    }

    for edited in [false, true] {
        let project = Project::new();
        let modules = format!("{}[acme.modules.issue_forms]\nenabled = true\n", both());
        Generator::seed(&project, VERSION);
        project
            .sync_with(&modules, false, &Generator::default())
            .unwrap();
        let mut ownership = project.json("factory/managed-files.json");
        let mut paths: Vec<_> = ownership["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap().to_owned())
            .collect();
        paths.sort();
        let first = &paths[0];
        let blocked = &paths[1];
        let wanted = fs::read(project.0.join(first)).unwrap();
        let blocked_bytes = b"previous blocked output\n";
        project.write(first, "previous released output\n");
        fs::write(project.0.join(blocked), blocked_bytes).unwrap();
        for entry in ownership["entries"].as_array_mut().unwrap() {
            if entry["path"] == *first {
                entry["sha256"] = json!(hex::encode(Sha256::digest(b"previous released output\n")));
            } else if entry["path"] == *blocked {
                entry["sha256"] = json!(hex::encode(Sha256::digest(blocked_bytes)));
            }
        }
        project.write("factory/managed-files.json", &ownership.to_string());
        let before = fs::read(project.0.join("factory/managed-files.json")).unwrap();
        let tools = BlockManaged {
            generator: Generator::default(),
            path: project.0.join(blocked),
            blocked: RefCell::new(false),
        };
        let error = project.sync_with(&modules, false, &tools).unwrap_err();
        assert!(
            error.contains("ownership record was not advanced"),
            "{error}"
        );
        assert_eq!(fs::read(project.0.join(first)).unwrap(), wanted);
        assert_eq!(
            fs::read(project.0.join("factory/managed-files.json")).unwrap(),
            before
        );
        assert_eq!(project.json(RECORD)["pending"], true);
        fs::remove_dir(project.0.join(blocked)).unwrap();
        fs::write(project.0.join(blocked), blocked_bytes).unwrap();
        if edited {
            project.write(first, "manual edit after interruption\n");
        }
        let pending = fs::read(project.0.join(RECORD)).unwrap();
        assert!(project.check(&modules).unwrap_err().contains("pending"));
        assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), pending);
        let result = project.sync_with(&modules, false, &Generator::default());
        if edited {
            assert!(result.unwrap_err().contains(first));
            assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), pending);
            assert_eq!(
                fs::read(project.0.join("factory/managed-files.json")).unwrap(),
                before
            );
        } else {
            result.unwrap();
            assert!(project.check(&modules).unwrap().is_clean());
            assert!(project.json(RECORD).get("pending").is_none());
        }
    }
}

#[test]
fn managed_settings_recover_after_an_ownership_record_write_failure() {
    struct BlockRecord(Generator);
    impl ExternalToolRunner for BlockRecord {
        fn run(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<Vec<u8>, String> {
            if arguments == ["rev-parse", "--show-toplevel"] {
                let path = root.join("factory/managed-files.json");
                if path.is_file() {
                    fs::remove_file(&path).unwrap();
                }
                fs::create_dir_all(&path).unwrap();
            }
            self.0.run(root, executable, arguments)
        }
        fn run_output(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<ToolOutput, String> {
            self.0.run_output(root, executable, arguments)
        }
    }
    for first in [false, true] {
        let project = Project::new();
        let modules = format!(
            "{}[[acme.settings]]\nfile = 'other.toml'\nkey = 'enabled'\nmode = 'managed'\nvalue = false\n",
            both()
        );
        project.write("other.toml", "enabled = false\nunmanaged = 'keep'\n");
        Generator::seed(&project, VERSION);
        if !first {
            project
                .sync_with(&modules, false, &Generator::default())
                .unwrap();
        }
        let modules = modules.replace("value = false", "value = true");
        let before = fs::read(project.0.join("factory/managed-files.json")).ok();
        let error = project
            .sync_with(&modules, false, &BlockRecord(Generator::default()))
            .unwrap_err();
        assert!(
            error.contains("ownership record was not advanced"),
            "{error}"
        );
        assert!(
            fs::read_to_string(project.0.join("other.toml"))
                .unwrap()
                .contains("enabled = true")
        );
        assert_eq!(project.json(RECORD)["pending"], true);
        fs::remove_dir(project.0.join("factory/managed-files.json")).unwrap();
        if let Some(bytes) = before {
            fs::write(project.0.join("factory/managed-files.json"), bytes).unwrap();
        }
        project
            .sync_with(&modules, false, &Generator::default())
            .unwrap();
        assert!(project.check(&modules).unwrap().is_clean());
        assert!(
            fs::read_to_string(project.0.join("other.toml"))
                .unwrap()
                .contains("unmanaged = 'keep'")
        );
        assert!(project.json(RECORD).get("managed").is_none());
    }
}

#[test]
fn pending_managed_recovery_rejects_unsafe_paths_and_changed_config() {
    for changed_config in [false, true] {
        let project = Project::new();
        for path in [PR, PREPARE, PUBLISH] {
            fs::remove_file(project.0.join(path)).unwrap();
        }
        let modules = format!("{}[acme.modules.issue_forms]\nenabled = true\n", both());
        let failing = Generator {
            failure: Some("generate"),
            ..Generator::default()
        };
        assert!(project.sync_with(&modules, false, &failing).is_err());
        let mut record = project.json(RECORD);
        let modules = if changed_config {
            modules.replace(
                "issue_forms]\nenabled = true",
                "issue_forms]\nenabled = false",
            )
        } else {
            let changes = record["managed"]["changes"].as_object_mut().unwrap();
            let path = changes.keys().next().unwrap().clone();
            let change = changes.remove(&path).unwrap();
            changes.insert("../outside.toml".into(), change);
            project.write(RECORD, &record.to_string());
            modules
        };
        let before = fs::read(project.0.join(RECORD)).unwrap();
        let error = project.sync_with(&modules, false, &NoTools).unwrap_err();
        assert!(
            error.contains(if changed_config {
                "different config"
            } else {
                "unsafe pending managed path"
            }),
            "{error}"
        );
        assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
    }
}

#[test]
fn tool_errors_and_managed_conflicts_stop_before_the_pending_record() {
    let modules = format!("{}[acme.modules.issue_forms]\nenabled = true\n", both());
    for conflict in [false, true] {
        let project = Project::new();
        Generator::seed(&project, VERSION);
        project
            .sync_with(&modules, false, &Generator::default())
            .unwrap();
        let before = fs::read(project.0.join(RECORD)).unwrap();
        if conflict {
            let record = project.json("factory/managed-files.json");
            let path = record["entries"][0]["path"].as_str().unwrap();
            project.write(path, "modified owned file\n");
        }
        let generator = Generator {
            failure: Some("preflight"),
            ..Generator::default()
        };
        let error = project.sync_with(&modules, false, &generator).unwrap_err();
        assert!(!error.contains("possible manual edit"), "{error}");
        assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
        if conflict {
            assert!(generator.calls.borrow().is_empty());
        } else {
            assert!(error.contains("download"), "{error}");
        }
    }
}

#[test]
fn clean_trellis_does_not_skip_other_managed_repairs() {
    let modules = format!("{}[acme.modules.issue_forms]\nenabled = true\n", both());
    let project = Project::new();
    Generator::seed(&project, VERSION);
    project
        .sync_with(&modules, false, &Generator::default())
        .unwrap();
    let record = project.json("factory/managed-files.json");
    let path = record["entries"][0]["path"].as_str().unwrap();
    fs::remove_file(project.0.join(path)).unwrap();
    let generator = Generator::default();
    project.sync_with(&modules, false, &generator).unwrap();
    assert!(project.0.join(path).is_file());
    assert_eq!(generator.calls.borrow().len(), 2);
    assert!(
        project
            .sync_with(&modules, false, &generator)
            .unwrap()
            .is_clean()
    );
}

#[test]
fn toolchain_disabled_checks_installed_trellis_without_generation() {
    let project = Project::new();
    let mut config = config(&both());
    config.modules.toolchain = acme::config::Module::default();
    let pin = fs::read(project.0.join("mise.toml")).unwrap();
    let trellis = Trellis::default();
    sync_repository_with_tools(&config, &project.0, false, None, &trellis).unwrap();
    assert_eq!(
        *trellis.calls.borrow(),
        ["--version", "ci generate --check"]
    );
    assert_eq!(fs::read(project.0.join("mise.toml")).unwrap(), pin);
    assert!(
        sync_repository_with_tools(&config, &project.0, true, None, &NoTools)
            .unwrap()
            .is_clean()
    );
    let trellis = Trellis {
        drift: true,
        ..Trellis::default()
    };
    assert!(sync_repository_with_tools(&config, &project.0, false, None, &trellis).is_err());
    assert_eq!(fs::read(project.0.join("mise.toml")).unwrap(), pin);
}

#[test]
fn legacy_raw_hashes_remain_valid_until_sync_normalizes_them() {
    let project = Project::new();
    project.sync(&both()).unwrap();
    let mut record = project.json(RECORD);
    for tool in record["tools"].as_array_mut().unwrap() {
        for (path, value) in tool["outputs"].as_object_mut().unwrap() {
            *value = json!(hex::encode(Sha256::digest(
                fs::read(project.0.join(path)).unwrap()
            )));
        }
    }
    project.write(RECORD, &record.to_string());
    assert!(project.check(&both()).unwrap().is_clean());
    project.sync(&both()).unwrap();
    assert!(project.check(&both()).unwrap().is_clean());
}

#[test]
fn legacy_pins_and_settings_require_a_hash_matched_git_baseline() {
    for history in [false, true] {
        for edited in [false, true] {
            let project = Project::new();
            Generator::seed(&project, VERSION);
            project
                .sync_with(&both(), false, &Generator::default())
                .unwrap();
            let mut record = project.json(RECORD);
            for tool in record["tools"].as_array_mut().unwrap() {
                for (path, value) in tool["outputs"].as_object_mut().unwrap() {
                    *value = json!(hex::encode(Sha256::digest(
                        fs::read(project.0.join(path)).unwrap()
                    )));
                }
            }
            project.write(RECORD, &record.to_string());
            if history {
                for arguments in [
                    vec!["init", "--quiet", "--template=", "--initial-branch=main"],
                    vec!["add", "--all"],
                    vec![
                        "-c",
                        "user.name=Test",
                        "-c",
                        "user.email=test@example.invalid",
                        "commit",
                        "--quiet",
                        "-m",
                        "Recorded Trellis baseline",
                    ],
                ] {
                    assert!(
                        std::process::Command::new("git")
                            .current_dir(&project.0)
                            .args(arguments)
                            .status()
                            .unwrap()
                            .success()
                    );
                }
                project.write(PR, "a later unrelated workflow revision\n");
                for arguments in [
                    vec!["add", "--all"],
                    vec![
                        "-c",
                        "user.name=Test",
                        "-c",
                        "user.email=test@example.invalid",
                        "commit",
                        "--quiet",
                        "-m",
                        "Later workflow revision",
                    ],
                ] {
                    assert!(
                        std::process::Command::new("git")
                            .current_dir(&project.0)
                            .args(arguments)
                            .status()
                            .unwrap()
                            .success()
                    );
                }
                Generator::seed(&project, VERSION);
            }
            for path in [PR, PREPARE, PUBLISH] {
                let text = fs::read_to_string(project.0.join(path))
                    .unwrap()
                    .replace("@original # v1", "@updated # v2");
                project.write(path, &text);
            }
            if edited {
                let text = fs::read_to_string(project.0.join(PR)).unwrap();
                project.write(PR, &(text + "# manual edit\n"));
            }
            project.write("gleam.toml", "name = 'changed'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\n");
            let before = fs::read(project.0.join(RECORD)).unwrap();
            let result = project.sync_with(&both(), false, &Generator::default());
            if history && !edited {
                result.unwrap();
                assert!(project.check(&both()).unwrap().is_clean());
                for path in [PR, PREPARE, PUBLISH] {
                    let text = fs::read_to_string(project.0.join(path)).unwrap();
                    assert!(text.contains("@updated # v2") && text.contains("name: changed"));
                }
            } else {
                assert!(result.unwrap_err().contains(PR));
                assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
            }
        }
    }
}

#[test]
fn carriage_returns_cannot_hide_workflow_changes() {
    for ending in ["\r", "\r\n"] {
        let project = Project::new();
        project.sync(&both()).unwrap();
        project.write(PR, &format!("name: Trellis PR{ending}"));
        let error = project.check(&both()).unwrap_err();
        assert!(error.contains("LF line endings"), "{error}");
        let report =
            run_doctor_with_compiled_inputs(&config(&both()), &project.0, &Secrets(&[]), None);
        assert!(
            report
                .checks
                .iter()
                .any(|check| { check.id == "local.trellis.external-files" && !check.passed })
        );
    }
}

#[cfg(unix)]
#[test]
fn hard_linked_workflows_stop_before_writes() {
    let project = Project::new();
    Generator::seed(&project, VERSION);
    let other = project.0.join("other.yml");
    fs::hard_link(project.0.join(PR), &other).unwrap();
    let before = fs::read(&other).unwrap();
    let error = project.sync_with(&both(), false, &NoTools).unwrap_err();
    assert!(error.contains("hard-linked"), "{error}");
    assert_eq!(fs::read(other).unwrap(), before);
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn divergent_action_pins_stop_before_writes() {
    let project = Project::new();
    Generator::seed(&project, VERSION);
    let text = fs::read_to_string(project.0.join(PUBLISH)).unwrap();
    project.write(PUBLISH, &(text + "  - uses: actions/checkout@other # v2\n"));
    let error = project.sync_with(&both(), false, &NoTools).unwrap_err();
    assert!(error.contains("divergent action pins"), "{error}");
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn planned_trellis_selection_is_checked_before_writes() {
    let project = Project::new();
    let modules = format!(
        "{}\n[[acme.settings]]\nfile = 'gleam.toml'\nkey = 'tools.trellis.ci.workflows'\nmode = 'managed'\nvalue = ['pr']\n",
        both()
    );
    let before = fs::read(project.0.join("gleam.toml")).unwrap();
    let error = project.sync_with(&modules, false, &NoTools).unwrap_err();
    assert!(error.contains("does not select"), "{error}");
    assert_eq!(fs::read(project.0.join("gleam.toml")).unwrap(), before);
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn planned_trellis_inputs_are_not_validated_against_old_settings() {
    let project = Project::new();
    let modules = format!(
        "{}\n[[acme.settings]]\nfile = 'gleam.toml'\nkey = 'tools.trellis.ci.base'\nmode = 'managed'\nvalue = 42\n",
        both()
    );
    let before = fs::read(project.0.join("gleam.toml")).unwrap();
    let error = project.sync_with(&modules, false, &NoTools).unwrap_err();
    assert!(
        error.contains("cannot validate planned gleam.toml"),
        "{error}"
    );
    assert_eq!(fs::read(project.0.join("gleam.toml")).unwrap(), before);
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn verify_mismatch_does_not_prevent_trellis_generation() {
    let project = Project::new();
    for path in [PR, PREPARE, PUBLISH] {
        fs::remove_file(project.0.join(path)).unwrap();
    }
    project.write("other.toml", "enabled = true\n");
    let modules = format!(
        "{}\n[[acme.settings]]\nfile = 'other.toml'\nkey = 'enabled'\nmode = 'verify'\nvalue = false\n",
        both()
    );
    let error = project
        .sync_with(&modules, false, &Generator::default())
        .unwrap_err();
    assert!(error.contains("verify mismatch"), "{error}");
    assert!(project.0.join(PR).is_file());
    assert_eq!(project.json(RECORD).get("pending"), None);
    assert!(project.0.join("factory/managed-files.json").is_file());
}

#[cfg(unix)]
#[test]
fn unsafe_trellis_targets_fail_without_running_tools_or_writing_records() {
    use std::os::unix::fs::symlink;
    for path in [
        PR,
        PREPARE,
        PUBLISH,
        ".github/workflows/trellis-release.yml",
    ] {
        let project = Project::new();
        let _ = fs::remove_file(project.0.join(path));
        symlink(project.0.join("gleam.toml"), project.0.join(path)).unwrap();
        let error = project.sync_with(&both(), false, &NoTools).unwrap_err();
        assert!(error.contains("symlink"), "{error}");
        assert!(!project.0.join(RECORD).exists());
        assert!(!project.0.join("factory/managed-files.json").exists());
    }
}

#[test]
fn switching_from_cargo_dist_uses_no_trellis_baseline() {
    let project = Project::new();
    Generator::seed(&project, VERSION);
    project.write(
        RECORD,
        &json!({
            "format_version": 1,
            "tools": [{
                "module": "github-release-execution",
                "tool": "cargo-dist",
                "version": "0.34.0",
                "generation_options": ["generate", "--mode", "ci"],
                "inputs": {"Cargo.toml": "a".repeat(64)},
                "outputs": {".github/workflows/release.yml": "b".repeat(64)}
            }]
        })
        .to_string(),
    );
    project
        .sync_with(&both(), false, &Generator::default())
        .unwrap();
    assert!(project.check(&both()).unwrap().is_clean());
}

#[test]
fn wrong_trellis_on_path_is_not_used_when_mise_cannot_select_the_version() {
    struct WrongVersion;
    impl ExternalToolRunner for WrongVersion {
        fn run(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<Vec<u8>, String> {
            assert_eq!(executable, "git");
            assert_eq!(arguments, ["rev-parse", "--show-toplevel"]);
            Ok(root.to_str().unwrap().as_bytes().to_vec())
        }
        fn run_output(
            &self,
            _: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<ToolOutput, String> {
            assert_eq!(executable, "mise");
            assert_eq!(arguments.last(), Some(&"--version"));
            Ok(ToolOutput {
                code: Some(0),
                stdout: b"trellis 1.9.0\n".to_vec(),
                stderr: Vec::new(),
            })
        }
    }
    let project = Project::new();
    let error = project
        .sync_with(&both(), false, &WrongVersion)
        .unwrap_err();
    assert!(
        error.contains(&format!("requires trellis {VERSION}")),
        "{error}"
    );
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}

#[test]
fn workflows_with_newer_tool_pins_leave_pending_when_trellis_refuses_generation() {
    let project = Project::new();
    fs::remove_file(project.0.join("mise.toml")).unwrap();
    Generator::seed(&project, VERSION);
    project.sync(&both()).unwrap();
    let contents = fs::read_to_string(project.0.join(PR)).unwrap().replace(
        &format!("TRELLIS_VERSION: \"{VERSION}\""),
        "TRELLIS_VERSION: \"9.0.0\"",
    );
    project.write(PR, &contents);
    let error = project
        .sync_with(&both(), false, &Generator::default())
        .unwrap_err();
    assert!(
        error.contains("upgrade trellis") && !error.contains("possible manual edit"),
        "{error}"
    );
    assert_eq!(project.json(RECORD)["pending"], true);
    assert_eq!(fs::read_to_string(project.0.join(PR)).unwrap(), contents);
    assert!(project.check(&both()).unwrap_err().contains("pending"));
}

#[test]
#[ignore = "requires mise and released Trellis 1.11.0"]
#[expect(
    clippy::too_many_lines,
    reason = "This integration test checks one complete Trellis sync lifecycle."
)]
fn real_trellis_generates_and_protects_edits_through_the_acme_cli() {
    use std::process::Command;
    let project = Project::new();
    for path in [PR, PREPARE, PUBLISH] {
        fs::remove_file(project.0.join(path)).unwrap();
    }
    project.write("factory/factory.toml", &document(&both()));
    project.write(
        "mise.toml",
        "[tools]\n\"github:tylerbutler/trellis\" = '1.9.0'\ngleam = '1.16.0'\nerlang = '28.2'\n",
    );
    assert!(
        Command::new("git")
            .current_dir(&project.0)
            .args(["init", "--quiet", "--template=", "--initial-branch=main"])
            .status()
            .unwrap()
            .success()
    );
    project.write(".gitignore", "ignored/\n");
    project.write("ignored/gleam.toml", "name = 'ignored'\nversion = 42\n");
    project.write(".git/info/exclude", "locally-ignored/\n");
    project.write(
        "locally-ignored/gleam.toml",
        "name = 'ignored'\nversion = 42\n",
    );
    assert!(
        Command::new("git")
            .current_dir(&project.0)
            .args([
                "remote",
                "add",
                "origin",
                "https://github.com/owner/demo.git"
            ])
            .status()
            .unwrap()
            .success()
    );
    let sync = |check| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_acme"));
        command
            .current_dir(&project.0)
            .env("MISE_TRUSTED_CONFIG_PATHS", &project.0)
            .arg("sync");
        if check {
            command.arg("--check");
        }
        let output = command.output().unwrap();
        let message = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (output.status.success(), message)
    };
    let (success, message) = sync(false);
    assert!(success, "{message}");
    for path in [PR, PREPARE, PUBLISH] {
        assert!(project.0.join(path).is_file());
    }
    let (success, message) = sync(false);
    assert!(success && message.trim() == "Sync is clean.", "{message}");
    let original = fs::read_to_string(project.0.join(PR)).unwrap();
    let changed = original
        .lines()
        .map(|line| {
            if line.contains("uses: actions/checkout@") {
                let (before, _) = line.split_once('@').unwrap();
                format!("{before}@0123456789012345678901234567890123456789 # updated")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    project.write(PR, &changed);
    assert!(sync(true).0);
    project.write("gleam.toml", "name = 'demo'\nversion = '1.0.0'\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\nruns_on = 'ubuntu-24.04'\n");
    let (success, message) = sync(false);
    assert!(success, "{message}");
    assert!(
        fs::read_to_string(project.0.join(PR))
            .unwrap()
            .contains("0123456789012345678901234567890123456789 # updated")
    );
    project.write(
        "build/package/gleam.toml",
        "name = 'package'\nversion = '1.0.0'\n",
    );
    project.write("gleam.toml", "name = 'demo'\nversion = '1.0.0'\n[tools.trellis]\nmembers = ['build/package']\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\nruns_on = 'ubuntu-22.04'\n");
    let (success, message) = sync(false);
    assert!(success, "{message}");
    assert!(sync(true).0);
    let mut legacy = project.json(RECORD);
    for tool in legacy["tools"].as_array_mut().unwrap() {
        for (path, hash) in tool["outputs"].as_object_mut().unwrap() {
            *hash = json!(hex::encode(Sha256::digest(
                fs::read(project.0.join(path)).unwrap()
            )));
        }
    }
    project.write(RECORD, &legacy.to_string());
    for arguments in [
        vec!["add", "--all"],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "Legacy Trellis snapshot",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(&project.0)
                .args(arguments)
                .status()
                .unwrap()
                .success()
        );
    }
    let changed = fs::read_to_string(project.0.join(PR)).unwrap().replace(
        "0123456789012345678901234567890123456789",
        "1111111111111111111111111111111111111111",
    );
    project.write(PR, &changed);
    project.write("gleam.toml", "name = 'demo'\nversion = '1.0.0'\n[tools.trellis]\nmembers = ['build/package']\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\nruns_on = 'ubuntu-20.04'\n");
    let (success, message) = sync(false);
    assert!(success, "{message}");
    assert!(sync(true).0);
    assert!(
        fs::read_to_string(project.0.join(PR))
            .unwrap()
            .contains("1111111111111111111111111111111111111111")
    );
    let before = fs::read(project.0.join(RECORD)).unwrap();
    project.write(
        PUBLISH,
        &(fs::read_to_string(project.0.join(PUBLISH)).unwrap() + "# manual edit\n"),
    );
    let (success, message) = sync(false);
    assert!(!success && message.contains(PUBLISH), "{message}");
    assert_eq!(fs::read(project.0.join(RECORD)).unwrap(), before);
}

#[test]
#[ignore = "requires mise and released Trellis 1.11.0"]
fn real_trellis_staging_does_not_change_inherited_git_storage() {
    use std::collections::BTreeSet;
    use std::process::Command;
    let objects = |root: &Path| -> BTreeSet<PathBuf> {
        fs::read_dir(root.join(".git/objects"))
            .unwrap()
            .flat_map(|entry| fs::read_dir(entry.unwrap().path()).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect()
    };
    for variable in ["GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY"] {
        let project = Project::new();
        for path in [PR, PREPARE, PUBLISH] {
            fs::remove_file(project.0.join(path)).unwrap();
        }
        project.write("factory/factory.toml", &document(&both()));
        project.write("mise.toml", "[tools]\n\"github:tylerbutler/trellis\" = '1.11.0'\ngleam = '1.16.0'\nerlang = '28.2'\n");
        project.write("notes.txt", "staged project-owned notes\n");
        for arguments in [
            vec!["init", "--quiet", "--template=", "--initial-branch=main"],
            vec!["add", "--", "notes.txt"],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&project.0)
                    .args(arguments)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let index = fs::read(project.0.join(".git/index")).unwrap();
        let before = objects(&project.0);
        let selected = project.0.join(if variable == "GIT_INDEX_FILE" {
            ".git/index"
        } else {
            ".git/objects"
        });
        let output = Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&project.0)
            .env("MISE_TRUSTED_CONFIG_PATHS", &project.0)
            .env(variable, selected)
            .arg("sync")
            .output()
            .unwrap();
        assert_eq!(
            fs::read(project.0.join(".git/index")).unwrap(),
            index,
            "{variable}"
        );
        assert_eq!(objects(&project.0), before, "{variable}");
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
#[ignore = "requires mise and released Trellis 1.11.0"]
fn real_trellis_staging_preserves_effective_package_inventory() {
    use std::process::Command;
    let git = |root: &Path, arguments: &[&str]| {
        let output = Command::new("git")
            .current_dir(root)
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    for selection in ["local-exclude", "gitlink", "configured-glob"] {
        let project = Project::new();
        for path in [PR, PREPARE, PUBLISH] {
            fs::remove_file(project.0.join(path)).unwrap();
        }
        project.write("factory/factory.toml", &document(&both()));
        project.write("mise.toml", "[tools]\n\"github:tylerbutler/trellis\" = '1.11.0'\ngleam = '1.16.0'\nerlang = '28.2'\n");
        git(
            &project.0,
            &["init", "--quiet", "--template=", "--initial-branch=main"],
        );
        match selection {
            "local-exclude" => {
                project.write("excluded/gleam.toml", "name = 'excluded'\nversion = 42\n");
                project.write(".git/local-excludes", "excluded/\n");
                git(
                    &project.0,
                    &[
                        "config",
                        "core.excludesFile",
                        project.0.join(".git/local-excludes").to_str().unwrap(),
                    ],
                );
            }
            "gitlink" => {
                project.write("vendor/dep/gleam.toml", "name = 'excluded'\nversion = 42\n");
                project.write(".gitignore", "!vendor/dep/gleam.toml\n");
                let member = project.0.join("vendor/dep");
                git(
                    &member,
                    &["init", "--quiet", "--template=", "--initial-branch=main"],
                );
                git(&member, &["add", "--all"]);
                git(
                    &member,
                    &[
                        "-c",
                        "user.name=Test",
                        "-c",
                        "user.email=test@example.invalid",
                        "commit",
                        "--quiet",
                        "-m",
                        "Submodule manifest",
                    ],
                );
                git(&project.0, &["add", "--", "vendor/dep"]);
            }
            _ => {
                project.write(
                    "packages/widget/gleam.toml",
                    "name = 'widget'\nversion = '1.0.0'\n",
                );
                project.write(".gitignore", "/packages/*/gleam.toml\n");
                project.write("gleam.toml", "name = 'demo'\nversion = '1.0.0'\n[tools.trellis]\nmembers = ['packages/*']\n[tools.trellis.ci]\nworkflows = ['pr', 'release']\n");
            }
        }
        for _ in 0..2 {
            let output = Command::new(env!("CARGO_BIN_EXE_acme"))
                .current_dir(&project.0)
                .env("MISE_TRUSTED_CONFIG_PATHS", &project.0)
                .arg("sync")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{selection}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        assert!(project.check(&both()).unwrap().is_clean());
    }
}

#[test]
fn generation_cannot_write_in_an_enclosing_repository() {
    struct EnclosingRepository;
    impl ExternalToolRunner for EnclosingRepository {
        fn run(
            &self,
            root: &Path,
            executable: &str,
            arguments: &[&str],
        ) -> Result<Vec<u8>, String> {
            assert_eq!(executable, "git");
            assert_eq!(arguments, ["rev-parse", "--show-toplevel"]);
            Ok(root.parent().unwrap().to_str().unwrap().as_bytes().to_vec())
        }
    }
    let project = Project::new();
    let error = project
        .sync_with(&both(), false, &EnclosingRepository)
        .unwrap_err();
    assert!(error.contains("Git repository root"), "{error}");
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
}
