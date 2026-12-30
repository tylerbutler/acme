use acme::{FactoryConfig, config::factory_schema, render::sync_repository};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
static NEXT_PROJECT: AtomicU64 = AtomicU64::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-json-settings-{}-{}",
            std::process::id(),
            NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn text(&self, relative: &str) -> String {
        fs::read_to_string(self.0.join(relative)).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn factory(settings: &str) -> String {
    let mut document: toml::Value = toml::from_str(FACTORY).unwrap();
    document["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    for module in [
        "toolchain",
        "issue_forms",
        "intake",
        "build_cloud",
        "ci",
        "merge",
        "release",
    ] {
        document["acme"]["modules"][module]["enabled"] = false.into();
    }
    format!("{}\n{settings}", toml::to_string(&document).unwrap())
}

fn claim(file: &str, key: &str, mode: &str, value: &str, format: Option<&str>) -> String {
    let format = format.map_or(String::new(), |format| format!("format = '{format}'\n"));
    format!(
        "[[acme.settings]]\nfile = '{file}'\nkey = '{key}'\nmode = '{mode}'\nvalue = {value}\n{format}"
    )
}

fn sync(config: &str, root: &Path, check: bool) -> Result<acme::render::SyncReport, String> {
    let config = FactoryConfig::from_toml(config).map_err(|error| error.to_string())?;
    sync_repository(&config, root, check).map_err(|error| error.to_string())
}

#[test]
fn manages_multiple_jsonc_claims_and_relinquishes_only_removed_markers() {
    let project = Project::new();
    project.write(
        "config.jsonc",
        "{\n  \"url\": \"https://example.test/a//b\",\n  \"literal\": \"/* not a comment */\",\n  \"settings\": {\n    // Keep this note\n    \"level\": 1 /* Keep this tail */,\n    \"keep\": false\n  }\n}\n",
    );
    let settings = format!(
        "{}\n{}",
        claim("config.jsonc", "settings.level", "managed", "2", None),
        claim("config.jsonc", "settings.keep", "managed", "true", None)
    );
    let config = factory(&settings);

    sync(&config, &project.0, false).unwrap();
    let output = project.text("config.jsonc");
    assert!(output.contains("\"url\": \"https://example.test/a//b\""));
    assert!(output.contains("\"literal\": \"/* not a comment */\""));
    assert!(output.contains("// Keep this note\n    // Managed by Acme."));
    assert!(output.contains("\"level\": 2 /* Keep this tail */"));
    assert_eq!(output.matches("// Managed by Acme.").count(), 2);
    assert!(sync(&config, &project.0, true).unwrap().is_clean());

    let record: Value =
        serde_json::from_slice(&fs::read(project.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert_eq!(record["format_version"], 2);
    assert_eq!(record["settings"].as_array().unwrap().len(), 2);
    assert!(record["settings"][0].get("format").is_none());

    let one_claim = factory(&claim(
        "config.jsonc",
        "settings.keep",
        "managed",
        "true",
        None,
    ));
    sync(&one_claim, &project.0, false).unwrap();
    let output = project.text("config.jsonc");
    assert_eq!(output.matches("// Managed by Acme.").count(), 1);
    assert!(output.contains("\"level\": 2 /* Keep this tail */"));
    assert!(sync(&one_claim, &project.0, true).unwrap().is_clean());

    sync(&factory(""), &project.0, false).unwrap();
    let output = project.text("config.jsonc");
    assert!(!output.contains("// Managed by Acme."));
    assert!(output.contains("\"level\": 2 /* Keep this tail */"));
    assert!(output.contains("\"keep\": true"));
}

#[test]
fn removes_only_exact_orphan_jsonc_markers() {
    let project = Project::new();
    let orphan = "// Managed by Acme. Edit the matching [[acme.settings]] entry in the factory config (default: factory/factory.toml).";
    let source = format!("{{\n  {orphan}\n  \"unmanaged\": 1,\n  \"managed\": 2\n}}\n");
    project.write("config.jsonc", &source);
    let config = factory(&claim("config.jsonc", "managed", "managed", "3", None));
    sync(&config, &project.0, false).unwrap();
    let output = project.text("config.jsonc");
    assert_eq!(output.matches("// Managed by Acme.").count(), 1);
    assert!(output.contains("\"unmanaged\": 1"));
    assert!(output.contains("\"managed\": 3"));
}

#[test]
fn strict_json_claims_have_no_markers_and_jsonc_override_can_be_removed() {
    let project = Project::new();
    project.write(
        "settings.json",
        "{\n  \"nested\": {\n    \"value\": 3\n  }\n}\n",
    );
    let jsonc_config = factory(&claim(
        "settings.json",
        "nested.value",
        "managed",
        "3",
        Some("jsonc"),
    ));
    sync(&jsonc_config, &project.0, false).unwrap();
    assert!(
        project
            .text("settings.json")
            .contains("// Managed by Acme.")
    );
    let record_path = project.0.join("factory/managed-files.json");
    let record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 2);
    assert!(record["settings"][0].get("format").is_none());
    let verify_jsonc = factory(&claim(
        "settings.json",
        "nested.value",
        "verify",
        "3",
        Some("jsonc"),
    ));
    sync(&verify_jsonc, &project.0, false).unwrap();
    assert!(
        !project
            .text("settings.json")
            .contains("// Managed by Acme.")
    );
    let relinquished: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(relinquished["format_version"], 1);
    assert!(relinquished.get("settings").is_none());

    sync(&jsonc_config, &project.0, false).unwrap();
    assert!(
        project
            .text("settings.json")
            .contains("// Managed by Acme.")
    );

    let strict = factory(&claim(
        "settings.json",
        "nested.value",
        "managed",
        "3",
        None,
    ));
    sync(&strict, &project.0, false).unwrap();
    let output = project.text("settings.json");
    assert!(!output.contains("// Managed by Acme."));
    assert!(serde_json::from_str::<Value>(&output).is_ok());
    let record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 2);
    assert!(record["settings"][0].get("format").is_none());
    assert!(sync(&strict, &project.0, true).unwrap().is_clean());

    let verify = factory(&claim("settings.json", "nested.value", "verify", "3", None));
    sync(&verify, &project.0, false).unwrap();
    assert!(serde_json::from_str::<Value>(&project.text("settings.json")).is_ok());
    let record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
}

#[test]
fn relinquishes_jsonc_override_using_only_the_exact_recorded_target_marker() {
    let project = Project::new();
    project.write(
        "settings.json",
        "{\n  // Preserve this project comment\n  \"value\": 4\n}\n",
    );
    let jsonc = factory(&claim(
        "settings.json",
        "value",
        "managed",
        "4",
        Some("jsonc"),
    ));
    sync(&jsonc, &project.0, false).unwrap();
    let record_path = project.0.join("factory/managed-files.json");
    let record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert!(record["settings"][0].get("format").is_none());

    sync(&factory(""), &project.0, false).unwrap();
    let output = project.text("settings.json");
    assert!(!output.contains("// Managed by Acme."));
    assert!(output.contains("// Preserve this project comment"));
    assert!(output.contains("\"value\": 4"));
    let record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
}

#[test]
fn relinquishes_legacy_jsonc_records_with_missing_or_orphan_markers_safely() {
    let jsonc = factory(&claim(
        "settings.json",
        "value",
        "managed",
        "4",
        Some("jsonc"),
    ));

    let missing_marker = Project::new();
    missing_marker.write(
        "settings.json",
        "{\n  // Preserve this project comment\n  \"value\": 4\n}\n",
    );
    sync(&jsonc, &missing_marker.0, false).unwrap();
    let managed = missing_marker.text("settings.json");
    let marker_line = managed
        .lines()
        .find(|line| line.contains("// Managed by Acme."))
        .unwrap();
    missing_marker.write(
        "settings.json",
        &managed.replace(&format!("{marker_line}\n"), ""),
    );
    let before = missing_marker.text("settings.json");
    sync(&factory(""), &missing_marker.0, false).unwrap();
    assert_eq!(missing_marker.text("settings.json"), before);
    let record: Value = serde_json::from_slice(
        &fs::read(missing_marker.0.join("factory/managed-files.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());

    let changed_target = Project::new();
    changed_target.write(
        "settings.json",
        "{\n  // Preserve this project comment\n  \"value\": 4\n}\n",
    );
    sync(&jsonc, &changed_target.0, false).unwrap();
    let managed = changed_target.text("settings.json");
    changed_target.write(
        "settings.json",
        &managed.replace("\"value\": 4", "\"value\": 5"),
    );
    let before = changed_target.text("settings.json");
    sync(&factory(""), &changed_target.0, false).unwrap();
    let output = changed_target.text("settings.json");
    assert_ne!(output, before);
    assert!(!output.contains("// Managed by Acme."));
    assert!(output.contains("// Preserve this project comment"));
    assert!(output.contains("\"value\": 5"));
    let record: Value = serde_json::from_slice(
        &fs::read(changed_target.0.join("factory/managed-files.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());

    let deleted_target = Project::new();
    deleted_target.write(
        "settings.json",
        "{\n  // Preserve this project comment\n  \"value\": 4\n}\n",
    );
    sync(&jsonc, &deleted_target.0, false).unwrap();
    let managed = deleted_target.text("settings.json");
    let target_line = managed
        .lines()
        .find(|line| line.contains("\"value\": 4"))
        .unwrap();
    deleted_target.write(
        "settings.json",
        &managed.replace(&format!("{target_line}\n"), ""),
    );
    let before = deleted_target.text("settings.json");
    sync(&factory(""), &deleted_target.0, false).unwrap();
    let output = deleted_target.text("settings.json");
    assert_ne!(output, before);
    assert!(!output.contains("// Managed by Acme."));
    assert!(output.contains("// Preserve this project comment"));
    assert!(output.contains("{\n"));
    assert!(output.contains("}\n"));
    let record: Value = serde_json::from_slice(
        &fs::read(deleted_target.0.join("factory/managed-files.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(record["format_version"], 1);
    assert!(record.get("settings").is_none());
}

#[test]
fn verify_jsonc_is_read_only_in_sync_and_doctor() {
    struct EmptyGitHub;
    impl acme::GitHubTransport for EmptyGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, acme::GitHubError> {
            Ok(Vec::new())
        }
    }

    let project = Project::new();
    let original = "{\n  // Project note\n  \"value\": 4\n}\n";
    project.write("settings.jsonc", original);
    let verified = factory(&claim("settings.jsonc", "value", "verify", "4", None));
    sync(&verified, &project.0, false).unwrap();
    assert_eq!(project.text("settings.jsonc"), original);
    let config = FactoryConfig::from_toml(&verified).unwrap();
    let doctor = acme::run_doctor(&config, &project.0, &EmptyGitHub);
    assert!(
        doctor
            .checks
            .iter()
            .any(|check| check.id == "local.settings" && check.passed),
        "{doctor}"
    );

    let mismatch = factory(&claim("settings.jsonc", "value", "verify", "5", None));
    assert!(
        sync(&mismatch, &project.0, false)
            .unwrap_err()
            .contains("verify mismatch")
    );
    assert_eq!(project.text("settings.jsonc"), original);
}

#[test]
fn init_applies_json_settings_from_the_approved_config() {
    let project = Project::new();
    project.write(
        "factory/factory.toml",
        &factory(&claim(
            "settings.json",
            "nested.value",
            "managed",
            "2",
            None,
        )),
    );
    project.write(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\n",
    );
    project.write(
        "Cargo.lock",
        "version = 4\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    project.write("src/main.rs", "fn main() {}\n");
    project.write(
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.88\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
    );
    project.write("settings.json", "{\n  \"nested\": {\"value\": 1}\n}\n");

    acme::render::init_repository(&project.0, Path::new("factory/factory.toml")).unwrap();
    let output: Value = serde_json::from_str(&project.text("settings.json")).unwrap();
    assert_eq!(output["nested"]["value"], 2);
    assert!(
        sync(
            &factory(&claim(
                "settings.json",
                "nested.value",
                "managed",
                "2",
                None
            )),
            &project.0,
            true,
        )
        .unwrap()
        .is_clean()
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_json_settings_without_changing_the_target() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    let original = "{\"value\": 1}\n";
    project.write("real.json", original);
    symlink(project.0.join("real.json"), project.0.join("settings.json")).unwrap();
    let config = factory(&claim("settings.json", "value", "managed", "2", None));
    assert!(sync(&config, &project.0, false).is_err());
    assert_eq!(project.text("real.json"), original);
    assert!(
        fs::symlink_metadata(project.0.join("settings.json"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn rejects_mixed_formats_and_duplicate_json_keys_before_writing() {
    let mixed = factory(&format!(
        "{}\n{}",
        claim("same.json", "first", "managed", "1", None),
        claim("same.json", "second", "managed", "2", Some("jsonc"))
    ));
    assert!(
        FactoryConfig::from_toml(&mixed)
            .unwrap_err()
            .to_string()
            .contains("mix file formats")
    );

    for (name, body, format) in [
        (
            "strict.json",
            "{\"first\":1,\"outer\":{\"duplicate\":1,\"duplicate\":2}}",
            None,
        ),
        (
            "comments.jsonc",
            "{\n  // comments are valid here\n  \"outer\": {\"duplicate\":1,\"duplicate\":2}\n}",
            None,
        ),
    ] {
        let project = Project::new();
        project.write(name, body);
        let config = factory(&claim(name, "outer.duplicate", "managed", "3", format));
        assert!(sync(&config, &project.0, false).is_err());
        assert_eq!(project.text(name), body);
        assert!(!project.0.join("factory/managed-files.json").exists());
    }
}

#[test]
fn strict_json_rejects_comments_but_accepts_comment_tokens_inside_strings() {
    let project = Project::new();
    let text = "{\"url\":\"https://example.test/a//b\",\"literal\":\"/* text */\",\"value\":1}";
    project.write("config.json", text);
    let config = factory(&claim("config.json", "value", "managed", "2", None));
    sync(&config, &project.0, false).unwrap();
    let output = project.text("config.json");
    assert!(output.contains("https://example.test/a//b"));
    assert!(output.contains("/* text */"));
    assert!(serde_json::from_str::<Value>(&output).is_ok());

    project.write("config.json", "{\"value\":1 // no comments\n}");
    assert!(sync(&config, &project.0, false).is_err());
}

#[test]
fn manages_json_arrays_and_objects_without_touching_sibling_bytes() {
    let project = Project::new();
    let original = "{\n  \"owned\": {\"old\": true},\n  \"keep\": [1, 2] /* retain */\n}\n";
    project.write("config.jsonc", original);
    let config = factory(&claim(
        "config.jsonc",
        "owned",
        "managed",
        "{ fresh = [1, 2.5, true] }",
        None,
    ));
    sync(&config, &project.0, false).unwrap();
    let output = project.text("config.jsonc");
    assert!(output.contains("\"fresh\":[1,2.5,true]"));
    assert!(output.contains("\"keep\": [1, 2] /* retain */"));
    assert!(!output.contains("\"old\""));
    assert!(sync(&config, &project.0, true).unwrap().is_clean());
}

#[test]
fn refuses_jsonc_markers_on_shared_lines_without_changing_the_file() {
    let project = Project::new();
    let original = "{\"first\":1,\"second\":2}";
    project.write("config.json", original);
    let config = factory(&claim(
        "config.json",
        "second",
        "managed",
        "3",
        Some("jsonc"),
    ));
    assert!(sync(&config, &project.0, false).is_err());
    assert_eq!(project.text("config.json"), original);
}

#[test]
fn strict_format_transition_refuses_unrelated_jsonc_comments_without_writes() {
    let project = Project::new();
    project.write(
        "config.json",
        "{\n  // Project-owned note\n  \"value\": 1\n}\n",
    );
    let jsonc = factory(&claim(
        "config.json",
        "value",
        "managed",
        "1",
        Some("jsonc"),
    ));
    sync(&jsonc, &project.0, false).unwrap();
    let before = project.text("config.json");
    let strict = factory(&claim("config.json", "value", "managed", "1", None));
    assert!(sync(&strict, &project.0, false).is_err());
    assert_eq!(project.text("config.json"), before);
}

#[test]
fn schema_and_parser_accept_only_supported_json_setting_formats() {
    let schema = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    for (file, format, valid) in [
        ("config.json", "", true),
        ("config.json", "\nformat = 'jsonc'", true),
        ("config.jsonc", "", true),
        ("config.toml", "", true),
        (".json", "", true),
        (".toml", "", true),
        ("dotted..jsonc", "", true),
        ("../config.json", "", false),
        (".git/config.json", "", false),
        ("factory/factory.toml", "", false),
        ("factory/managed-files.json", "", false),
        ("sub//config.json", "", false),
        ("config.json", "\nformat = 'toml'", false),
        ("config.toml", "\nformat = 'jsonc'", false),
        ("factory/managed-files.json", "", false),
    ] {
        let config = factory(&claim(
            file,
            "tool.value",
            "managed",
            "1",
            if format.is_empty() {
                None
            } else {
                Some("jsonc")
            },
        ));
        let config = if format.contains("'toml'") {
            config.replace("format = 'jsonc'", "format = 'toml'")
        } else {
            config
        };
        let parsed = FactoryConfig::from_toml(&config);
        assert_eq!(
            parsed.is_ok(),
            valid,
            "{file} {format}\n{config}\n{parsed:?}"
        );
        let raw: toml::Value = toml::from_str(&config).unwrap();
        let instance = serde_json::to_value(raw).unwrap();
        assert_eq!(schema.is_valid(&instance), valid, "{file} {format}");
    }
}
