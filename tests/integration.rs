use std::process::Command;

#[test]
fn root_only_config_is_rejected_by_every_command_before_effects() {
    let document: toml::Value = toml::from_str(include_str!("../factory/factory.toml")).unwrap();
    let legacy = toml::to_string(&document["acme"]).unwrap();
    assert_config_rejected_before_effects(&legacy, "[acme]");
}

#[test]
fn acme_datetime_strings_and_malformed_foreign_toml_are_rejected_before_command_effects() {
    let canonical = include_str!("../factory/factory.toml");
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
        .arg("init")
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
