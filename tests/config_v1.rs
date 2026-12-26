use acme::{FactoryConfig, config::factory_schema};

const NO_AGENTS: &str = include_str!("fixtures/factory-v1-no-agents.toml");
const BUDGET: &str = r#"
[acme.budget]
enforce_monthly = false
enforce_ai_credits = true
max_ai_credits_per_run = 5000
reason = "Approved limit per main agent run"
"#;
const INTAKE: &str = r#"
[acme.modules.intake]
enabled = true
staged = true
workflow_enabled = false
roles = ["admin"]

[acme.modules.intake.engine]
provider = "copilot"
inference_token_secret = "INTAKE_INFERENCE"
"#;
const BUILD: &str = r#"
[acme.modules.spec]
enabled = true

[acme.modules.build_cloud]
enabled = true
staged = true
workflow_enabled = false
assignment_enabled = false
assignment_token_secret = "BUILDER_ASSIGNMENT"
token_configured = false
token_verified = false
max_repositories = 1
max_pull_requests = 1
target_minutes = 59

[acme.modules.build_cloud.engine]
provider = "copilot"
inference_token_secret = "BUILD_INFERENCE"
builder_model = "gpt-6.1-sol"
"#;

fn no_agents() -> String {
    let mut config: toml::Value = toml::from_str(NO_AGENTS).unwrap();
    config["acme"]["toolchain"]["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    toml::to_string(&config).unwrap()
}

fn accepts(input: &str) {
    FactoryConfig::from_toml(input).unwrap();
    let raw: toml::Value = toml::from_str(input).unwrap();
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let raw = serde_json::to_value(raw).unwrap();
    let errors: Vec<_> = validator.iter_errors(&raw).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn accepts_exact_selected_modules_without_global_agent_stubs() {
    for additions in [
        String::new(),
        "[acme.modules.intake]\nenabled = false\n".into(),
        format!("{BUDGET}{INTAKE}"),
        format!("{BUDGET}{BUILD}"),
        format!("{BUDGET}{INTAKE}{BUILD}"),
    ] {
        accepts(&format!("{NO_AGENTS}\n{additions}"));
    }
}

#[test]
fn version_is_checked_before_fields_and_foreign_data_stays_private() {
    for fields in ["", "engines = 'legacy'\nmodules = 42\n"] {
        let input =
            format!("engines = 'private-foreign-marker'\n[acme]\nschema_version = 0\n{fields}");
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme.schema_version"), "{error}");
        assert!(error.contains("migration"), "{error}");
        assert!(!error.contains("private-foreign-marker"), "{error}");
    }
}

#[test]
fn retained_disabled_configuration_is_preserved_but_supplies_no_capabilities() {
    let input = format!("{}{INTAKE}", no_agents())
        .replace("enabled = true\nstaged", "enabled = false\nstaged");
    accepts(&input);
    let config = FactoryConfig::from_toml(&input).unwrap();
    let serialized = serde_json::to_value(&config).unwrap();
    assert_eq!(
        serialized["modules"]["intake"]["engine"]["inference_token_secret"],
        "INTAKE_INFERENCE"
    );
    let plan = acme::render::build_render_plan(&config).unwrap();
    assert!(!plan.tool_versions.contains_key("gh-aw"));
    assert!(!plan.external_stages.iter().any(|m| m.name == "intake"));
}

#[test]
fn rejects_partial_disabled_and_enabled_agent_inputs() {
    for additions in [
        "[acme.modules.intake]\n",
        "[acme.modules.intake]\nenabled = false\nstaged = true\n",
        INTAKE,
        "[acme.modules.review]\nenabled = true\n",
        "[acme.modules.spec]\nenabled = true\ngate = 'custom'\n",
    ] {
        let input = format!("{NO_AGENTS}\n{additions}");
        assert!(FactoryConfig::from_toml(&input).is_err(), "{input}");
        let raw: toml::Value = toml::from_str(&input).unwrap();
        let schema = serde_json::to_value(factory_schema()).unwrap();
        assert!(
            !jsonschema::validator_for(&schema)
                .unwrap()
                .is_valid(&serde_json::to_value(raw).unwrap())
        );
    }
}

#[test]
fn programmatic_settings_fail_before_planning_or_github_reads() {
    struct NoGitHub;
    impl acme::GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<serde_json::Value>, acme::GitHubError> {
            panic!("invalid local settings must not query GitHub")
        }
    }
    let mut config = FactoryConfig::from_toml(NO_AGENTS).unwrap();
    config.toolchain.acme.version = env!("CARGO_PKG_VERSION").into();
    config
        .modules
        .ci
        .as_mut()
        .unwrap()
        .commands_mut()
        .push("cargo test".into());
    assert!(acme::render::build_render_plan(&config).is_err());
    let report = acme::run_doctor(&config, std::path::Path::new("."), &NoGitHub);
    assert_eq!(report.checks.len(), 1);
    assert_eq!(report.checks[0].id, "local.config");
    assert!(!report.is_success());
}

#[test]
fn existing_variants_reject_explicit_empty_generated_options() {
    for input in [
        NO_AGENTS.replace(
            "[acme.modules.ci]",
            "[acme.modules.ci]\nproject_checks = []",
        ),
        format!(
            "{NO_AGENTS}\n[acme.modules.release]\nenabled = false\nimplementation = 'rust_coordinated'\n[acme.modules.release.rust_coordinated]\ncrates_io = false\ncargo_dist = 'existing'\ninclude = []"
        ),
    ] {
        assert!(FactoryConfig::from_toml(&input).is_err(), "{input}");
        let raw: toml::Value = toml::from_str(&input).unwrap();
        assert!(
            !jsonschema::validator_for(&factory_schema().to_value())
                .unwrap()
                .is_valid(&serde_json::to_value(raw).unwrap())
        );
    }
}

#[test]
fn no_agent_commands_need_no_compiler_or_inference_credentials() {
    use std::fs;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let no_agents = no_agents();
    for additions in [
        String::new(),
        "[acme.modules.intake]\nenabled = false\n".into(),
        INTAKE.replace("enabled = true", "enabled = false"),
    ] {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-v1-commands-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join(".github/workflows")).unwrap();
        for (path, contents) in [
            (
                "Cargo.toml",
                "[package]\nname='demo'\nversion='1.0.0'\nedition='2024'\nrust-version='1.88'\n",
            ),
            (
                "Cargo.lock",
                "version=4\n[[package]]\nname='demo'\nversion='1.0.0'\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
            ("rust-toolchain.toml", "[toolchain]\nchannel='1.88'\n"),
            (".github/workflows/ci.yml", "# Human-owned CI\n"),
            (
                ".changie.yaml",
                "changesDir: .changes\nunreleasedDir: unreleased\n",
            ),
            ("mise.toml", "[tools]\nchangie='1.27.0'\n"),
        ] {
            fs::write(root.join(path), contents).unwrap();
        }
        let source = format!(
            "{no_agents}\n{additions}\n[acme.modules.release_intent]\nenabled=true\nimplementation='changie'\n[acme.modules.release_intent.changie]\nversion_files=['Cargo.toml:package.version']\n"
        );
        fs::write(root.join("approved.toml"), &source).unwrap();
        for arguments in [
            vec!["init", "--config", "approved.toml"],
            vec!["render", "--output", "rendered"],
            vec!["sync"],
            vec!["sync", "--check"],
        ] {
            let result = Command::new(env!("CARGO_BIN_EXE_acme"))
                .current_dir(&root)
                .env("PATH", "")
                .args(&arguments)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{arguments:?}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        assert_eq!(
            fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap(),
            "# Human-owned CI\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("factory/factory.toml")).unwrap(),
            source
        );
        assert!(!root.join(".github/workflows/intake.md").exists());
        assert!(!root.join(".github/workflows/build-cloud.lock.yml").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn schema_rejects_null_owned_option_tables() {
    let raw: toml::Value =
        toml::from_str(include_str!("fixtures/factory-cargo-dist.toml")).unwrap();
    let original = serde_json::to_value(raw).unwrap();
    let validator = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    for (module, field) in [
        ("ci", "rust"),
        ("release_intent", "changie"),
        ("review", "engine"),
    ] {
        let mut candidate = original.clone();
        candidate["acme"]["modules"][module][field] = serde_json::Value::Null;
        assert!(!validator.is_valid(&candidate), "{module}.{field}");
    }
}

#[test]
fn coordinated_release_requires_a_target_even_when_retained_disabled() {
    for enabled in [false, true] {
        let prefix = format!(
            "{NO_AGENTS}\n[acme.modules.release]\nenabled = {enabled}\n\
                 implementation = 'rust_coordinated'\n\
                 [acme.modules.release.rust_coordinated]\ncrates_io = false\n"
        );
        let error = FactoryConfig::from_toml(&prefix).unwrap_err().to_string();
        assert!(
            error.contains("at least one of crates_io or cargo_dist"),
            "{error}"
        );
        let raw: toml::Value = toml::from_str(&prefix).unwrap();
        assert!(
            !jsonschema::validator_for(&factory_schema().to_value())
                .unwrap()
                .is_valid(&serde_json::to_value(raw).unwrap()),
            "{prefix}"
        );
        accepts(&format!("{prefix}cargo_dist = 'existing'\n"));
    }
}
