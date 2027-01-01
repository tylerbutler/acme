use acme::external::ExternalToolRunner;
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
    fn run(&self, _: &Path, executable: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
        assert_eq!(executable, "trellis");
        self.calls.borrow_mut().push(arguments.join(" "));
        match arguments {
            ["--version"] => Ok(format!("trellis {VERSION} (v{VERSION})\n").into_bytes()),
            ["ci", "generate", "--check"] if self.drift => Err("out of date".into()),
            ["ci", "generate", "--check"] => Ok(Vec::new()),
            _ => panic!("unexpected external command: {arguments:?}"),
        }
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
            json!([["release_intent", [PR, PREPARE]]]),
        ),
        (
            RELEASE.to_owned(),
            json!([["github-release-execution", [PUBLISH]]]),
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
    assert!(error.contains("out of date"), "{error}");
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
    struct Old;
    impl ExternalToolRunner for Old {
        fn run(&self, _: &Path, _: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
            assert_eq!(arguments, ["--version"]);
            Ok(b"trellis 1.11.01\n".to_vec())
        }
    }
    let project = Project::new();
    let error = project.sync_with(&both(), false, &Old).unwrap_err();
    assert!(
        error.contains(&format!("requires trellis {VERSION}")),
        "{error}"
    );
    let trellis = Trellis::default();
    project.sync_with(&both(), false, &trellis).unwrap();
    assert_eq!(
        *trellis.calls.borrow(),
        ["--version", "ci generate --check"]
    );
}

#[test]
fn sync_requires_a_trellis_pin_before_generation() {
    // Trellis adds an install step when mise does not pin it.
    // Acme must not add the first pin after the generator check.
    let project = Project::new();
    project.write("mise.toml", "[tools]\ngleam = \"1.16.0\"\n");
    let error = project
        .sync_with(&both(), false, &Trellis::default())
        .unwrap_err();
    assert!(error.contains("pin") && error.contains(VERSION), "{error}");
    assert!(!project.0.join(RECORD).exists());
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
fn missing_trellis_pin_previews_the_installable_name_without_writes() {
    let project = Project::new();
    fs::remove_file(project.0.join("mise.toml")).unwrap();
    let error = project.sync(&both()).unwrap_err();
    assert!(
        error
            .contains("new claim: toolchain mise.toml:[\"tools\", \"github:tylerbutler/trellis\"]"),
        "{error}"
    );
    assert!(
        error.contains(&format!("pin github:tylerbutler/trellis {VERSION}")),
        "{error}"
    );
    assert!(!project.0.join("mise.toml").exists());
    assert!(!project.0.join(RECORD).exists());
    assert!(!project.0.join("factory/managed-files.json").exists());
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
    assert_eq!(result(INTENT, "github.trellis.secret.HEXPM_API_KEY"), None);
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
