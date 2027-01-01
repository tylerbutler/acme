use acme::{FactoryConfig, config::factory_schema};
use serde_json::Value;

fn root() -> String {
    format!(
        "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"tylerbutler/acme\"\n[acme.modules]\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn assert_contract(input: &str, valid: bool) -> Option<FactoryConfig> {
    let parsed = FactoryConfig::from_toml(input);
    assert_eq!(parsed.is_ok(), valid, "{parsed:?}\n{input}");
    let raw: toml::Value = toml::from_str(input).unwrap();
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert_eq!(
        validator.is_valid(&serde_json::to_value(raw).unwrap()),
        valid,
        "schema disagrees:\n{input}"
    );
    parsed.ok()
}

#[test]
fn v2_has_only_module_local_settings_and_preserves_foreign_roots() {
    let config = assert_contract(&root(), true).unwrap();
    let shared = format!("[native]\nprivate_key_name = \"unrelated\"\n{}", root());
    assert_eq!(assert_contract(&shared, true).unwrap(), config);
    let normalized = serde_json::to_value(config).unwrap();
    for field in [
        "profile",
        "languages",
        "autonomy",
        "solo",
        "toolchain",
        "budget",
        "risk",
        "bootstrap",
        "native",
    ] {
        assert!(normalized.get(field).is_none(), "{field}");
    }
}

#[test]
fn v2_checks_version_before_owned_fields() {
    for version in [0, 1, 3] {
        let input = format!(
            "[foreign]\nprivate_value = \"hidden\"\n[acme]\nschema_version = {version}\nretired = true\n"
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme.schema_version"), "{error}");
        assert!(error.contains("migration"), "{error}");
        assert!(
            !error.contains("retired") && !error.contains("hidden"),
            "{error}"
        );
        assert_contract(&input, false);
    }
    assert_contract(&root().replace("schema_version = 2\n", ""), false);
    assert_contract(
        &root().replace(
            &format!("version = \"{}\"\n", env!("CARGO_PKG_VERSION")),
            "",
        ),
        false,
    );
    assert_contract(&root().replace(env!("CARGO_PKG_VERSION"), "latest"), false);
}

#[test]
fn agent_failure_is_optional_and_accepts_only_a_required_boolean() {
    let absent = assert_contract(&root(), true).unwrap();
    assert!(absent.modules.agent_failure.is_absent());
    assert!(
        serde_json::to_value(absent).unwrap()["modules"]
            .get("agent_failure")
            .is_none()
    );
    for (fields, valid) in [
        ("enabled = true", true),
        ("enabled = false", true),
        ("", false),
        ("enabled = 'false'", false),
        ("enabled = 1", false),
        ("enabled = true\nengine = {}", false),
        ("enabled = false\nsecret = 'TOKEN'", false),
        ("enabled = true\nworkflow_name = 'custom'", false),
        ("enabled = true\ntarget = 'other/project'", false),
    ] {
        let config = assert_contract(
            &format!("{}\n[acme.modules.agent_failure]\n{fields}\n", root()),
            valid,
        );
        if let Some(mut config) = config {
            assert_eq!(
                config.modules.agent_failure.enabled(),
                fields == "enabled = true"
            );
            config.modules.agent_failure.disable();
            assert_eq!(
                serde_json::to_value(config).unwrap()["modules"]["agent_failure"],
                serde_json::json!({"enabled": false})
            );
        }
    }
}

#[test]
fn v2_rejects_retired_fields_and_modules() {
    for field in [
        "profile = \"cli\"",
        "languages = [\"rust\"]",
        "autonomy = \"L3\"",
        "solo = true",
        "toolchain = {}",
        "budget = {}",
        "risk = {}",
        "bootstrap = {}",
    ] {
        assert_contract(
            &root().replace("[acme.modules]", &format!("{field}\n[acme.modules]")),
            false,
        );
    }
    for module in ["spec", "holdout", "build_local", "ops"] {
        assert_contract(
            &format!("{}\n[acme.modules.{module}]\nenabled = false\n", root()),
            false,
        );
    }
    assert_contract(
        &format!(
            "{}\n[acme.github.issue_forms]\nblank_issues_enabled = false\n",
            root()
        ),
        false,
    );
}

fn agents() -> String {
    format!(
        "{}\n[acme.modules.intake]\nenabled = true\nroles = [\"admin\"]\n\
         [acme.modules.intake.engine]\nprovider = \"copilot\"\ninference_token_secret = \"INTAKE_TOKEN\"\nmax_ai_credits_per_run = 1200\n\
         [acme.modules.build_cloud]\nenabled = true\nassignment_token_secret = \"BUILD_TOKEN\"\nbuilder_model = \"gpt-6.1-sol\"\n\
         [acme.modules.build_cloud.engine]\nprovider = \"copilot\"\ninference_token_secret = \"BUILD_TOKEN\"\nmax_ai_credits_per_run = 5000\n",
        root()
    )
}

#[test]
fn v2_engine_shape_is_shared_but_caps_are_independent() {
    let config = assert_contract(&agents(), true).unwrap();
    let value = serde_json::to_value(config).unwrap();
    assert_eq!(
        value["modules"]["intake"]["engine"]["max_ai_credits_per_run"],
        1200
    );
    assert_eq!(
        value["modules"]["build_cloud"]["engine"]["max_ai_credits_per_run"],
        5000
    );
    assert_eq!(
        value["modules"]["build_cloud"]["builder_model"],
        "gpt-6.1-sol"
    );
    assert_eq!(
        value["modules"]["build_cloud"]["engine"].get("builder_model"),
        None
    );
    for replacement in [
        "max_ai_credits_per_run = 0",
        "max_ai_credits_per_run = 4294967296",
        "",
    ] {
        assert_contract(
            &agents().replace("max_ai_credits_per_run = 1200", replacement),
            false,
        );
    }
    assert_contract(&agents().replace("INTAKE_TOKEN", "invalid secret"), false);
    assert_contract(
        &agents().replace(
            "max_ai_credits_per_run = 1200",
            "max_ai_credits_per_run = 1200\nbuilder_model = \"gpt-6.1-sol\"",
        ),
        false,
    );
    assert_contract(&agents().replace("gpt-6.1-sol", "${{ vars.MODEL }}"), false);
}

#[test]
fn v2_selection_keeps_disabled_configs_local() {
    for module in [
        "toolchain",
        "intake",
        "build_cloud",
        "ci",
        "issue_forms",
        "release_intent",
        "release",
        "merge",
        "review",
    ] {
        assert_contract(
            &format!("{}\n[acme.modules.{module}]\nenabled = false\n", root()),
            true,
        );
    }
    assert_contract(
        &format!(
            "{}\n[acme.modules.toolchain]\nenabled = false\nimplementation = \"mise\"\n",
            root()
        ),
        true,
    );
    assert_contract(
        &format!(
            "{}\n[acme.modules.toolchain]\nenabled = false\nimplementation = \"package_json\"\n",
            root()
        ),
        false,
    );
    assert_contract(
        &agents()
            .replace("enabled = true", "enabled = false")
            .replace("1200", "0"),
        false,
    );
}

#[test]
fn v2_ci_steps_and_declared_checks_have_distinct_shapes() {
    let generated = format!(
        "{}\n[acme.modules.ci]\nenabled = true\nimplementation = \"rust\"\nsteps = [{{name = \"Tests\", command = \"cargo test --locked\"}}]\n\
         [acme.modules.merge]\nenabled = true\nrequired_approvals = 0\nrequire_extra_approval_for_unattributed_changes = false\n",
        root()
    );
    assert_contract(&generated, true);
    for extra in [
        "required_checks = [\"CI\"]",
        "commands = []",
        "step_names = []",
        "checks = [\"CI\"]",
    ] {
        assert_contract(
            &generated.replace(
                "implementation = \"rust\"",
                &format!("implementation = \"rust\"\n{extra}"),
            ),
            false,
        );
    }
    let existing = format!(
        "{}\n[acme.modules.ci]\nenabled = true\nmanagement = \"existing\"\nchecks = [\"ci / Linux\", {{context = \"Build\", integration_id = 42}}]\n",
        root()
    );
    assert_contract(&existing, true);
    assert_contract(&existing.replace("checks =", "required_checks ="), false);
    assert!(FactoryConfig::from_toml(&existing.replace("\"ci / Linux\"", "\"Build\"")).is_err());
    assert_contract(
        &existing.replace(
            "{context = \"Build\", integration_id = 42}",
            "\"ci / Linux\"",
        ),
        false,
    );
    assert_contract(
        &existing.replace(
            "management = \"existing\"",
            "management = \"existing\"\nsteps = []",
        ),
        false,
    );
    assert_contract(
        &generated.replace(
            "required_approvals = 0",
            "required_approvals = 0\nauto_merge = false",
        ),
        false,
    );
}

#[test]
fn v2_native_release_options_are_module_local() {
    let changie = format!(
        "{}\n[acme.modules.release_intent]\nenabled = true\nimplementation = \"changie\"\npr_title_template = \"chore: release acme {{version}}\"\n",
        root()
    );
    assert_contract(&changie, true);
    assert_contract(
        &format!(
            "{changie}\n[acme.modules.release_intent.changie]\nversion_files = [\"Cargo.toml:package.version\"]\n"
        ),
        false,
    );
    assert_contract(&changie.replace("{version}", "{unknown}"), false);
    let trellis = changie.replace(
        "implementation = \"changie\"",
        "implementation = \"trellis\"",
    );
    assert_contract(
        &format!("{trellis}\n[acme.modules.release_intent.trellis]\nrelease_mode = \"hex\"\n"),
        false,
    );
    let cargo_dist = format!(
        "{}\n[acme.modules.release]\nenabled = true\nimplementation = \"cargo_dist\"\n",
        root()
    );
    assert_contract(&cargo_dist, true);
    for extra in [
        "release_label = \"release\"",
        "automatic_handoff_enabled = false",
        "[acme.modules.release.cargo_dist]",
    ] {
        assert_contract(&format!("{cargo_dist}{extra}\n"), false);
    }
}

#[test]
fn v2_forms_chooser_policy_is_optional() {
    let forms = format!("{}\n[acme.modules.issue_forms]\nenabled = true\n", root());
    let value: Value = serde_json::to_value(assert_contract(&forms, true).unwrap()).unwrap();
    assert!(
        value["modules"]["issue_forms"]
            .get("blank_issues_enabled")
            .is_none()
    );
    for enabled in ["true", "false"] {
        assert_contract(&format!("{forms}blank_issues_enabled = {enabled}\n"), true);
    }
}

#[test]
fn v2_library_repairs_fail_before_contacting_github() {
    struct Workspace(std::path::PathBuf);
    impl Drop for Workspace {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    struct NoApi;
    impl acme::GitHubTransport for NoApi {
        fn get(&self, endpoint: &str) -> Result<Vec<Value>, acme::GitHubError> {
            panic!("unsupported library repair contacted GitHub: {endpoint}");
        }
    }
    let workspace = Workspace(
        std::env::temp_dir().join(format!("acme-v2-library-repair-{}", std::process::id())),
    );
    std::fs::create_dir(&workspace.0).unwrap();
    std::fs::create_dir(workspace.0.join("src")).unwrap();
    for (path, contents) in [
        (
            "Cargo.toml",
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.85\"\n",
        ),
        (
            "Cargo.lock",
            "version = 4\n[[package]]\nname = \"fixture\"\nversion = \"0.1.0\"\n",
        ),
        (
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"1.88.0\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
        ),
        ("src/lib.rs", "pub fn value() -> u8 { 1 }\n"),
    ] {
        std::fs::write(workspace.0.join(path), contents).unwrap();
    }
    let config = FactoryConfig::from_toml(&format!(
            "{}\n[acme.modules.ci]\nenabled = true\nimplementation = \"rust\"\nsteps = [{{name = \"Tests\", command = \"cargo test --locked\"}}]\n",
            root()
        )).unwrap();
    let report = acme::run_doctor_fix(&config, &workspace.0, &NoApi, None);
    assert!(!report.is_success());
    assert!(report.to_string().contains("library"), "{report}");
    assert!(!acme::supports_doctor_fix(&config, &workspace.0));
}
