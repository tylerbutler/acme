use acme::FactoryConfig;
use acme::config::ReleaseModuleConfig;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");

fn document(enabled: bool, settings: &str) -> String {
    FACTORY.replace(
        "[acme.modules.release]\nenabled = false",
        &format!(
            "[acme.modules.release]\nenabled = {enabled}\nimplementation = \"trellis\"\n[acme.modules.release.trellis]\n{settings}"
        ),
    )
}

fn schema_accepts(settings: &Value) -> bool {
    let schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<ReleaseModuleConfig>()
        .to_value();
    jsonschema::validator_for(&schema)
        .unwrap()
        .is_valid(&json!({
            "enabled": false,
            "implementation": "trellis",
            "trellis": settings
        }))
}

#[test]
fn canonical_settings_use_native_lifecycles_without_a_mode_field() {
    for (settings, value) in [
        ("", json!({})),
        ("sbom_package = \"demo\"", json!({"sbom_package": "demo"})),
    ] {
        FactoryConfig::from_toml(&document(false, settings)).unwrap();
        assert!(schema_accepts(&value));
    }
    for mode in ["git_only", "hex", "mixed", "unknown"] {
        let value = json!({"release_mode": mode});
        let settings = format!("release_mode = \"{mode}\"");
        let error = FactoryConfig::from_toml(&document(false, &settings))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("release_mode") && error.contains("native"),
            "{error}"
        );
        assert!(!schema_accepts(&value));
    }
}

#[test]
fn canonical_fields_reject_unsafe_and_unselected_integration_settings() {
    for (field, value) in [
        ("sbom_package", json!("")),
        ("sbom_package", json!("Demo")),
        ("sbom_package", json!("${{ secrets.KEY }}")),
        ("sbom_package", json!("demo\nother")),
        ("require_sbom_attestation", json!(true)),
        ("workspace", json!(true)),
    ] {
        let mut settings = json!({});
        settings[field] = value;
        let text = toml::to_string(&settings).unwrap();
        assert!(
            FactoryConfig::from_toml(&document(false, &text)).is_err(),
            "{field}"
        );
        assert!(!schema_accepts(&settings), "{field}");
    }
}

#[test]
fn canonical_removed_native_overrides_have_specific_guidance() {
    for (field, value) in [
        ("base_branch", json!("main")),
        ("release_branch", json!("release/pending")),
        ("runs_on", json!("ubuntu-24.04")),
        ("hex_api_key_secret", json!("HEX_KEY")),
        ("publication_token_secret", json!("PUBLISH_TOKEN")),
        ("adopt_legacy_tags", json!(false)),
        (
            "qualification_workflow",
            json!("./.github/workflows/qualify.yml"),
        ),
        ("lockfile_refresh", json!(true)),
        ("app_id_secret", json!("RELEASE_APP_ID")),
        ("app_private_key_secret", json!("RELEASE_APP_PRIVATE_KEY")),
    ] {
        let settings = json!({field: value});
        let text = toml::to_string(&settings).unwrap();
        let error = FactoryConfig::from_toml(&document(false, &text))
            .unwrap_err()
            .to_string();
        assert!(error.contains(field), "{field}: {error}");
        assert!(
            error.contains("native") || error.contains("fixed") || error.contains("unsupported"),
            "{field}: {error}"
        );
        assert!(!schema_accepts(&settings), "{field}");
    }
}

#[test]
fn canonical_legacy_fields_have_migration_guidance() {
    let error = FactoryConfig::from_toml(&document(false, "require_sbom_attestation = true"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("require_sbom_attestation"), "{error}");
    assert!(error.contains("sbom_package"), "{error}");
    for (field, value) in [
        ("release_mode", "\"git_only\""),
        ("require_sbom_attestation", "true"),
        ("trellis_hex", "{}"),
    ] {
        let input = document(false, "").replace(
            "[acme.modules.release.trellis]",
            &format!("{field} = {value}\n[acme.modules.release.trellis]"),
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains(field), "{error}");
        if field == "release_mode" {
            assert!(error.contains("native"), "{error}");
        }
        assert!(
            error.contains("move") || error.contains("replace"),
            "{error}"
        );
    }
}

#[test]
fn native_pipeline_rejects_duplicate_intent_but_preserves_standalone_intent() {
    let input = format!(
        "{}\n[acme.modules.release_intent]\nenabled = true\nimplementation = \"trellis\"\n[acme.modules.release_intent.trellis]\nrelease_mode = \"git_only\"\n",
        document(true, "")
    );
    for mode in ["git_only", "hex", "mixed"] {
        let input = input.replace(
            "release_mode = \"git_only\"",
            &format!("release_mode = \"{mode}\""),
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(
            error.contains("release_intent") && error.contains("native"),
            "{error}"
        );
        FactoryConfig::from_toml(&input.replacen(
            "enabled = true\nimplementation = \"trellis\"",
            "enabled = false\nimplementation = \"trellis\"",
            1,
        ))
        .unwrap();
        let disabled_intent = input.replace(
            "[acme.modules.release_intent]\nenabled = true",
            "[acme.modules.release_intent]\nenabled = false",
        );
        FactoryConfig::from_toml(&disabled_intent).unwrap();
    }
}

#[test]
fn disabled_canonical_definition_has_no_execution_inventory() {
    let input = format!(
        "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"owner/demo\"\n[acme.modules.release]\nenabled = false\nimplementation = \"trellis\"\n[acme.modules.release.trellis]\n",
        env!("CARGO_PKG_VERSION")
    );
    let config = FactoryConfig::from_toml(&input).unwrap();
    let plan = acme::render::build_render_plan(&config).unwrap();
    assert!(plan.outputs.is_empty());
    assert!(plan.tool_versions.is_empty());
    assert!(plan.modules.is_empty());
}

#[test]
fn canonical_commands_refuse_unqualified_execution_without_side_effects() {
    struct NoGitHub;
    impl acme::GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, acme::GitHubError> {
            panic!("canonical execution must stop before GitHub requests")
        }
    }

    let root = std::env::temp_dir().join(format!("acme-trellis-commands-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let input = format!(
        "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"owner/demo\"\n[acme.modules.release]\nenabled = true\nimplementation = \"trellis\"\n[acme.modules.release.trellis]\n",
        env!("CARGO_PKG_VERSION")
    );
    std::fs::write(root.join("approved.toml"), &input).unwrap();
    let config = FactoryConfig::from_toml(&input).unwrap();
    let errors = [
        acme::render::render_to_directory_with_compiled_inputs(
            &config,
            &root,
            &root.join("rendered"),
            None,
        )
        .unwrap_err()
        .to_string(),
        acme::render::init_repository(&root, std::path::Path::new("approved.toml"))
            .unwrap_err()
            .to_string(),
        acme::render::sync_repository(&config, &root, false)
            .unwrap_err()
            .to_string(),
        acme::render::sync_repository(&config, &root, true)
            .unwrap_err()
            .to_string(),
        acme::render::configured_modules(&config)
            .unwrap_err()
            .to_string(),
        acme::run_doctor(&config, &root, &NoGitHub).to_string(),
    ];
    for error in errors {
        assert!(error.contains("task B"), "{error}");
    }
    assert!(!acme::run_doctor_fix(&config, &root, &NoGitHub, None).is_success());
    assert_eq!(
        std::fs::read_to_string(root.join("approved.toml")).unwrap(),
        input
    );
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_file(root.join("approved.toml")).unwrap();
    std::fs::remove_dir(&root).unwrap();
}
