use std::process::Command;

#[test]
fn help_works_without_repository_config_or_tools() {
    let cases: &[(Option<&str>, &[&str])] = &[
        (
            None,
            &[
                "Commands:",
                "init",
                "render",
                "sync",
                "prepare-release",
                "compile",
                "doctor",
                "--version",
            ],
        ),
        (Some("init"), &["--config PATH", "Example:"]),
        (
            Some("render"),
            &[
                "--output DIR",
                "--config PATH",
                "--compiled-inputs DIR",
                "Example:",
            ],
        ),
        (
            Some("sync"),
            &[
                "--check",
                "--config PATH",
                "--compiled-inputs DIR",
                "Example:",
            ],
        ),
        (
            Some("prepare-release"),
            &["--check", "--config PATH", "Example:"],
        ),
        (
            Some("compile"),
            &["--output DIR", "--config PATH", "Example:"],
        ),
        (
            Some("doctor"),
            &[
                "--fix",
                "--config PATH",
                "--compiled-inputs DIR",
                "Example:",
            ],
        ),
    ];
    for &(command, expected) in cases {
        let root = std::env::temp_dir().join(format!(
            "acme-help-{}-{}",
            command.unwrap_or("top-level"),
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let git = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            !git.status.success(),
            "temporary directory must be outside git"
        );
        let outputs = ["--help", "-h"].map(|alias| {
            let output = Command::new(env!("CARGO_BIN_EXE_acme"))
                .args(command)
                .arg(alias)
                .current_dir(&root)
                .env("PATH", "")
                .output()
                .unwrap();
            (alias, output)
        });
        let files = std::fs::read_dir(&root).unwrap().count();
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(files, 0, "{command:?} help must not write files");
        for (alias, output) in outputs {
            assert!(output.status.success(), "{command:?} {alias}: {output:?}");
            assert!(output.stderr.is_empty(), "{command:?} {alias}: {output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            let usage = command.map_or_else(
                || "Usage: acme".to_owned(),
                |command| format!("Usage: acme {command}"),
            );
            for text in [usage.as_str(), "-h", "--help"]
                .into_iter()
                .chain(expected.iter().copied())
            {
                assert!(
                    help.contains(text),
                    "{command:?} {alias} missing {text:?}: {help}"
                );
            }
        }
    }
}

#[test]
fn help_rejects_trailing_arguments_without_printing() {
    for command in [
        None,
        Some("init"),
        Some("render"),
        Some("sync"),
        Some("prepare-release"),
        Some("compile"),
        Some("doctor"),
    ] {
        for alias in ["--help", "-h"] {
            for trailing in ["extra", "--unknown", "--help"] {
                let output = Command::new(env!("CARGO_BIN_EXE_acme"))
                    .args(command)
                    .args([alias, trailing])
                    .env("PATH", "")
                    .output()
                    .unwrap();
                assert!(!output.status.success(), "{command:?} {alias} {trailing}");
                assert!(output.stdout.is_empty(), "{command:?} {alias} {trailing}");
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("does not accept additional arguments."),
                    "{command:?} {alias} {trailing}: {output:?}"
                );
            }
        }
    }
}

#[test]
fn long_version_works_without_repository_or_config() {
    assert_version_without_repository_or_config("--version");
}

#[test]
fn short_version_works_without_repository_or_config() {
    assert_version_without_repository_or_config("-V");
}

fn assert_version_without_repository_or_config(alias: &str) {
    let root = std::env::temp_dir().join(format!("acme-version-{alias}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    let git = Command::new("git")
        .args(["-C", root.to_str().unwrap(), "rev-parse", "--show-toplevel"])
        .output()
        .unwrap();
    assert!(
        !git.status.success(),
        "temporary directory must be outside git"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .current_dir(&root)
        .env("PATH", "")
        .arg(alias)
        .output()
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        output.stdout,
        format!("acme {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn version_rejects_trailing_arguments_without_printing() {
    for alias in ["--version", "-V"] {
        for trailing in [
            vec!["extra"],
            vec!["--config", "missing.toml"],
            vec!["--version"],
            vec!["-V"],
            vec!["--help"],
            vec!["-h"],
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_acme"))
                .arg(alias)
                .args(&trailing)
                .output()
                .unwrap();
            assert!(!output.status.success(), "{alias} {trailing:?}");
            assert!(output.stdout.is_empty(), "{alias} {trailing:?}");
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                format!("{alias} does not accept additional arguments.\n"),
                "{alias} {trailing:?}"
            );
        }
    }
}

#[test]
fn existing_command_parsing_errors_are_preserved() {
    for (arguments, message) in [
        (vec![], "acme requires a command."),
        (vec!["unknown"], "acme unknown is not implemented."),
        (
            vec!["unknown", "--help"],
            "acme unknown is not implemented.",
        ),
        (vec!["version"], "acme version is not implemented."),
        (
            vec!["doctor", "--unknown"],
            "unknown doctor argument: --unknown",
        ),
        (
            vec!["doctor", "--unknown", "--help"],
            "unknown doctor argument: --unknown",
        ),
        (
            vec!["render", "--unknown"],
            "unknown render argument: --unknown",
        ),
        (
            vec!["render", "--output", "--help"],
            "--output requires a path.",
        ),
        (
            vec!["compile", "--unknown"],
            "unknown compile argument: --unknown",
        ),
        (
            vec!["sync", "--unknown"],
            "unknown sync argument: --unknown",
        ),
        (
            vec!["sync", "--config", "--help"],
            "--config requires a path.",
        ),
        (
            vec!["init", "--unknown"],
            "unknown init argument: --unknown",
        ),
        (
            vec!["prepare-release", "--unknown", "--help"],
            "unknown prepare-release argument: --unknown",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acme"))
            .args(&arguments)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("{message}\n"),
            "{arguments:?}"
        );
    }
}

#[test]
fn root_only_config_is_rejected_by_every_command_before_effects() {
    let document: toml::Value = toml::from_str(include_str!("../factory/factory.toml")).unwrap();
    let legacy = toml::to_string(&document["acme"]).unwrap();
    assert_config_rejected_before_effects(&legacy, "[acme]");
}

#[test]
fn acme_datetime_strings_and_malformed_foreign_toml_are_rejected_before_command_effects() {
    let canonical = include_str!("fixtures/factory-cargo-dist.toml");
    let datetime = canonical.replace(
        "repository = \"tylerbutler/acme\"",
        "repository = 2026-12-14",
    );
    assert_config_rejected_before_effects(&datetime, "acme.repository");
    let malformed = format!("{canonical}\n[another_tool]\nvalue = [\n");
    assert_config_rejected_before_effects(&malformed, "failed to parse factory TOML");
}

fn assert_config_rejected_before_effects(document: &str, expected: &str) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "acme-rejected-config-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("factory")).unwrap();
    for path in ["factory/factory.toml", "approved.toml"] {
        std::fs::write(root.join(path), document).unwrap();
    }
    for explicit in [false, true] {
        for arguments in [
            vec!["render", "--output", "rendered"],
            vec!["sync"],
            vec!["sync", "--check"],
            vec!["compile", "--output", "compiled"],
            vec!["doctor"],
            vec!["doctor", "--fix"],
            vec!["init"],
        ] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_acme"));
            command.current_dir(&root).env("PATH", "").args(&arguments);
            if explicit {
                command.args(["--config", "approved.toml"]);
            }
            let output = command.output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{arguments:?}");
            assert!(stderr.contains(expected), "{arguments:?}: {stderr}");
            assert!(!root.join("rendered").exists());
            assert!(!root.join("compiled").exists());
            assert!(!root.join("factory/managed-files.json").exists());
            for path in ["factory/factory.toml", "approved.toml"] {
                assert_eq!(std::fs::read_to_string(root.join(path)).unwrap(), document);
            }
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn doctor_compiled_inputs_rejects_missing_and_duplicate_values() {
    for (arguments, message) in [
        (
            vec!["--compiled-inputs"],
            "--compiled-inputs requires a path.",
        ),
        (
            vec!["--compiled-inputs", "--fix"],
            "--compiled-inputs requires a path.",
        ),
        (
            vec!["--compiled-inputs", "one", "--compiled-inputs", "two"],
            "--compiled-inputs must be specified once.",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acme"))
            .arg("doctor")
            .args(arguments)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(message));
    }
}

#[test]
fn init_requires_an_init_compatible_approved_config() {
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .args(["init", "--config", "tests/fixtures/factory-cargo-dist.toml"])
        .output()
        .expect("acme should start");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("agent"));
}

#[test]
fn doctor_validates_config_before_contacting_github() {
    let path =
        std::env::temp_dir().join(format!("acme-invalid-config-{}.toml", std::process::id()));
    std::fs::write(&path, "schema_version = [").expect("write invalid config");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .args(["doctor", "--config"])
        .arg(&path)
        .output()
        .expect("acme should start");
    std::fs::remove_file(path).expect("remove invalid config");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to parse factory TOML"));
    assert!(!stderr.contains("authentication"));
}

#[test]
fn doctor_fix_validates_config_before_contacting_github() {
    let path = std::env::temp_dir().join(format!(
        "acme-invalid-fix-config-{}.toml",
        std::process::id()
    ));
    std::fs::write(&path, "schema_version = [").expect("write invalid config");
    let output = Command::new(env!("CARGO_BIN_EXE_acme"))
        .args(["doctor", "--fix", "--config"])
        .arg(&path)
        .output()
        .expect("acme should start");
    std::fs::remove_file(path).expect("remove invalid config");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("failed to parse factory TOML"));
}
