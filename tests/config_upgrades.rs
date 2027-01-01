use acme::FactoryConfig;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/native_project.rs"]
mod native_project;
#[path = "support/shared_config.rs"]
mod shared_config;
#[path = "support/upgrade_fixture.rs"]
mod upgrade_fixture;

struct Workspace(PathBuf);

impl Workspace {
    fn new(input: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-config-upgrade-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        native_project::rust_cli(&root);
        fs::create_dir(root.join("factory")).unwrap();
        fs::write(root.join("factory/factory.toml"), input).unwrap();
        Self(root)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-programs"))
            .args(args)
            .output()
            .unwrap()
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(root, &path, files);
                } else {
                    files.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(&path).unwrap(),
                    );
                }
            }
        }
        let mut files = BTreeMap::new();
        visit(&self.0, &self.0, &mut files);
        files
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

fn historical(pin: &str) -> String {
    shared_config::with_foreign(&upgrade_fixture::historical(pin))
}

#[test]
fn each_historical_release_upgrades_and_second_sync_is_clean() {
    for version in ["0.14.0", "0.15.0", "0.16.0", "0.17.0"] {
        let input = historical(version);
        let workspace = Workspace::new(&input);
        let output = workspace.run(&["sync"]);
        succeeds(&output);
        let text = fs::read_to_string(workspace.0.join("factory/factory.toml")).unwrap();
        let config = FactoryConfig::from_toml(&text).unwrap();
        assert_eq!(config.version, env!("CARGO_PKG_VERSION"));
        let mut expected = input;
        if version != env!("CARGO_PKG_VERSION") {
            expected = expected
                .replace(
                    &format!("version = \"{version}\""),
                    &format!("version = \"{}\"", env!("CARGO_PKG_VERSION")),
                )
                .replace("'ubuntu-22.04'", "\"ubuntu-24.04\"")
                .replace(
                    "[acme.modules.issue_management.coverage]\n'docs/specs/0001-example.md' = 12\n",
                    "",
                );
            if version != "0.17.0" {
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(stdout.contains("Copy the notices into the PR description"));
                assert!(stdout.contains("ACME_ISSUE_*"));
            }
        }
        assert_eq!(text, expected);
        let before = workspace.snapshot();
        succeeds(&workspace.run(&["sync"]));
        succeeds(&workspace.run(&["sync", "--check"]));
        assert_eq!(workspace.snapshot(), before);
    }
}

#[test]
fn check_reports_the_same_upgrade_and_never_touches_outputs() {
    let workspace = Workspace::new(&historical("0.14.0"));
    let before = workspace.snapshot();
    let check = workspace.run(&["sync", "--check"]);
    assert!(!check.status.success());
    assert_eq!(workspace.snapshot(), before);
    let sync = workspace.run(&["sync"]);
    succeeds(&sync);
    assert!(sync.stdout.starts_with(&check.stdout));
}

#[test]
fn explicit_config_is_the_only_config_that_is_upgraded() {
    let workspace = Workspace::new(&historical("0.14.0"));
    let source = workspace.0.join("factory/factory.toml");
    let input = fs::read(&source).unwrap();
    let alternate = workspace.0.join("approved.toml");
    fs::rename(&source, &alternate).unwrap();
    succeeds(&workspace.run(&["sync", "--config", "approved.toml"]));
    assert!(!source.exists());
    assert_ne!(fs::read(alternate).unwrap(), input);
}

#[test]
fn malformed_invalid_unsupported_and_future_configs_write_nothing() {
    for input in [
        historical("0.14.0").replace("repository =", "invalid ="),
        historical("0.14.0").replace("schema_version = 2", "schema_version = 1"),
        historical("0.14.0").replace("\"0.14.0\"", "\"0.13.0\""),
        historical("0.14.0").replace("\"0.14.0\"", "\"99.0.0\""),
        "malformed = [".to_owned(),
    ] {
        let workspace = Workspace::new(&input);
        let before = workspace.snapshot();
        for args in [&["sync"][..], &["sync", "--check"][..]] {
            assert!(!workspace.run(args).status.success());
            assert_eq!(workspace.snapshot(), before);
        }
        let workspace = Workspace::new(&historical("0.14.0").replace("\"0.14.0\"", "\"0.13.0\""));
        let output = workspace.run(&["sync"]);
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("docs/adoption.md#manual-migration")
        );
    }
}

#[test]
fn non_sync_commands_suggest_sync_without_changing_the_config() {
    let workspace = Workspace::new(&historical("0.14.0"));
    let before = workspace.snapshot();
    for args in [
        &["render", "--output", "rendered"][..],
        &["compile", "--output", "compiled"][..],
        &["doctor"][..],
    ] {
        let output = workspace.run(args);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("acme sync"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(workspace.snapshot(), before);
    }
    let valid_old = Workspace::new(&historical("0.16.0"));
    let output = valid_old.run(&["render", "--output", "rendered"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains(&format!("use {:?}", env!("CARGO_PKG_VERSION"))),
        "{error}"
    );
    assert!(error.contains("run `acme sync`"), "{error}");
}

#[test]
fn upgraded_config_stays_when_agent_inputs_need_to_be_recompiled() {
    let input = historical("0.14.0").replace(
        "[acme.modules.issue_management]\nenabled = false",
        "[acme.modules.issue_management]\nenabled = true",
    );
    let workspace = Workspace::new(&input);
    let mut before = workspace.snapshot();
    let output = workspace.run(&["sync"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("compiled"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut after = workspace.snapshot();
    let config = Path::new("factory/factory.toml");
    let old = before.remove(config).unwrap();
    let new = after.remove(config).unwrap();
    assert_ne!(old, new);
    assert_eq!(before, after);
    assert_eq!(
        FactoryConfig::from_toml(std::str::from_utf8(&new).unwrap())
            .unwrap()
            .version,
        env!("CARGO_PKG_VERSION")
    );
}

#[cfg(unix)]
#[test]
fn symlinks_and_special_config_files_are_rejected_without_writes() {
    use std::os::unix::fs::symlink;
    let workspace = Workspace::new(&historical("0.14.0"));
    let output = workspace.run(&["sync", "--config", "/"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("regular file"));
    let path = workspace.0.join("factory/factory.toml");
    let actual = workspace.0.join("actual.toml");
    fs::rename(&path, &actual).unwrap();
    symlink(&actual, &path).unwrap();
    let before = workspace.snapshot();
    let output = workspace.run(&["sync"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));
    assert_eq!(workspace.snapshot(), before);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let before = workspace.snapshot();
    assert!(!workspace.run(&["sync"]).status.success());
    assert_eq!(workspace.snapshot(), before);
    fs::remove_dir(&path).unwrap();
    std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap();
    let output = workspace.run(&["sync"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a regular file"));
}
