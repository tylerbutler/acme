use acme::{ConfigError, FactoryConfig, config::factory_schema};
use serde_json::Value;

const FACTORY: &str = include_str!("../factory/factory.toml");

#[test]
fn release_fields_are_optional_typed_and_deny_unknown_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for settings in [
        "",
        "enabled = false",
        "enabled = true",
        "enabled = true\nimplementation = \"cargo-dist\"",
        "enabled = true\nrelease_label = \"release\"",
        "enabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release: reviewed\"",
        "enabled = false\nimplementation = \"unknown\"",
        "enabled = false\nrelease_label = \"${{ github.token }}\"",
        "enabled = false\nrelease_label = \"\"",
        "enabled = false\nrelease_label = \"trailing \"",
        "enabled = false\nrelease_label = \"line\\nfeed\"",
        "enabled = false\nrelease_label = \"c1\\u0085control\"",
        "enabled = false\nunknown = true",
    ] {
        let input = FACTORY.replace(
            "[acme.modules.release]\nenabled = false",
            &format!("[acme.modules.release]\n{settings}"),
        );
        assert_schema_and_rust_agree(&schema, &input);
    }
    let selected = FACTORY.replace(
        "[acme.modules.release]\nenabled = false",
        "[acme.modules.release]\nenabled = true\nimplementation = \"cargo-dist\"\nrelease_label = \"release\"",
    );
    for (profile, languages) in [
        ("cli", vec!["rust"]),
        ("library", vec!["rust"]),
        ("cli", vec!["rust", "rust"]),
        ("cli", vec!["gleam"]),
        ("cli", vec![]),
    ] {
        let mut input: toml::Value = toml::from_str(&selected).unwrap();
        input["acme"]["profile"] = toml::Value::String(profile.into());
        input["acme"]["languages"] = toml::Value::Array(
            languages
                .into_iter()
                .map(|language| toml::Value::String(language.into()))
                .collect(),
        );
        assert_schema_and_rust_agree(&schema, &toml::to_string(&input).unwrap());
    }
}

fn assert_schema_and_rust_agree(schema: &Value, input: &str) {
    let toml_value: toml::Value = toml::from_str(input).expect("test case should be valid TOML");
    let json_value = serde_json::to_value(toml_value).expect("TOML value should convert to JSON");
    let validator = jsonschema::validator_for(schema).expect("generated schema should be valid");

    assert_eq!(
        FactoryConfig::from_toml(input).is_ok(),
        validator.is_valid(&json_value),
        "Rust and JSON Schema validation should agree"
    );
}

#[test]
fn generated_schema_declares_a_dialect_and_validates_raw_factory_toml() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");
    assert!(schema["$schema"].is_string());

    let toml_value: toml::Value = toml::from_str(FACTORY).expect("fixture should be valid TOML");
    let json_value = serde_json::to_value(toml_value).expect("fixture should convert to JSON");
    let validator = jsonschema::validator_for(&schema).expect("generated schema should be valid");

    assert!(validator.is_valid(&json_value));

    assert!(
        schema["definitions"]["RawFactoryConfig"]["properties"]["coordinator"].is_object(),
        "schema should support optional coordinator settings"
    );
    assert!(
        !schema["definitions"]["RawFactoryConfig"]["required"]
            .as_array()
            .expect("required fields should be an array")
            .iter()
            .any(|field| field == "coordinator"),
        "coordinator settings should remain optional for the existing fixture"
    );
}

#[test]
fn schema_and_rust_reject_the_same_parsed_toml_contract_errors() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");

    let coordinator = FACTORY.replace(
        "[acme.bootstrap]",
        "[acme.coordinator]\nautomatic_dispatch = true\nmax_active_tasks = 2\nmax_assignments_per_reconciliation = 1\nmax_attempts = 3\n\n[acme.bootstrap]",
    );
    assert_schema_and_rust_agree(&schema, &coordinator);

    let unsupported_version = FACTORY.replace("schema_version = 0", "schema_version = 1");
    assert_schema_and_rust_agree(&schema, &unsupported_version);
    assert!(FactoryConfig::from_toml(&unsupported_version).is_err());

    let unknown_nested_field = FACTORY.replace(
        "[acme.modules.review]\nenabled = false",
        "[acme.modules.review]\nenabled = false\nunknown = true",
    );
    assert_schema_and_rust_agree(&schema, &unknown_nested_field);
    assert!(FactoryConfig::from_toml(&unknown_nested_field).is_err());

    let wrong_type = FACTORY.replace("solo = true", "solo = \"true\"");
    assert_schema_and_rust_agree(&schema, &wrong_type);
    assert!(FactoryConfig::from_toml(&wrong_type).is_err());

    let missing_required_field = FACTORY.replace("repository = \"tylerbutler/acme\"\n", "");
    assert_schema_and_rust_agree(&schema, &missing_required_field);
    assert!(FactoryConfig::from_toml(&missing_required_field).is_err());
}

#[test]
fn malformed_toml_remains_a_toml_parser_error() {
    let input = "schema_version = [";

    assert!(matches!(
        FactoryConfig::from_toml(input),
        Err(ConfigError::Parse(_))
    ));
    assert!(toml::from_str::<toml::Value>(input).is_err());
}

#[test]
fn ci_step_names_are_required_strings_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
    raw["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .remove("step_names");
    let missing = toml::to_string(&raw).unwrap();
    assert_schema_and_rust_agree(&schema, &missing);
    assert!(FactoryConfig::from_toml(&missing).is_err());

    raw["acme"]["modules"]["ci"].as_table_mut().unwrap().insert(
        "step_names".to_owned(),
        toml::Value::Array(vec![toml::Value::Integer(1)]),
    );
    let wrong_type = toml::to_string(&raw).unwrap();
    assert_schema_and_rust_agree(&schema, &wrong_type);
    assert!(FactoryConfig::from_toml(&wrong_type).is_err());
}

#[test]
fn ci_management_is_optional_and_typed_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for (mode, valid) in [
        (toml::Value::String("generated".into()), true),
        (toml::Value::String("existing".into()), true),
        (toml::Value::String("external".into()), false),
        (toml::Value::Boolean(false), false),
    ] {
        let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
        raw["acme"]["modules"]["ci"]
            .as_table_mut()
            .unwrap()
            .insert("management".into(), mode);
        let input = toml::to_string(&raw).unwrap();
        assert_schema_and_rust_agree(&schema, &input);
        assert_eq!(FactoryConfig::from_toml(&input).is_ok(), valid);
    }
    let explicit = FACTORY.replace(
        "[acme.modules.ci]",
        "[acme.modules.ci]\nmanagement = \"generated\"",
    );
    assert_eq!(
        FactoryConfig::from_toml(FACTORY).unwrap(),
        FactoryConfig::from_toml(&explicit).unwrap()
    );
}

#[test]
fn optional_agent_models_are_safe_identifiers_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for engine in ["intake", "build_cloud"] {
        for field in ["controller_model", "detection_model"] {
            for (model, valid) in [
                ("auto", true),
                ("gpt-6.1-sol", true),
                ("Claude_Sonnet-4.5", true),
                ("", false),
                (" ", false),
                (" model", false),
                ("model ", false),
                ("model\npermissions: write-all", false),
                ("model\n", false),
                ("${{ secrets.GH_PAT }}", false),
                ("model: value", false),
                ("../model", false),
                ("*alias", false),
                ("é", false),
                ("model\u{7f}", false),
            ] {
                let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
                raw["acme"]["engines"][engine]
                    .as_table_mut()
                    .unwrap()
                    .insert(field.to_owned(), toml::Value::String(model.to_owned()));
                let input = toml::to_string(&raw).unwrap();
                assert_schema_and_rust_agree(&schema, &input);
                assert_eq!(
                    FactoryConfig::from_toml(&input).is_ok(),
                    valid,
                    "{engine}.{field}: {model:?}"
                );
            }
        }
    }
}

#[test]
fn optional_models_preserve_omission_types_and_length_limits() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let config = FactoryConfig::from_toml(FACTORY).unwrap();
    assert!(config.engines.intake.controller_model.is_none());
    assert!(config.engines.intake.detection_model.is_none());
    assert!(config.engines.build_cloud.controller_model.is_none());
    assert!(config.engines.build_cloud.detection_model.is_none());
    assert_eq!(config.engines.build_cloud.model, "gpt-6.1-sol");
    for engine in ["intake", "build_cloud"] {
        for field in ["controller_model", "detection_model"] {
            for value in [
                toml::Value::Integer(1),
                toml::Value::Boolean(true),
                toml::Value::Array(Vec::new()),
                toml::Value::String("a".repeat(129)),
            ] {
                let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
                raw["acme"]["engines"][engine]
                    .as_table_mut()
                    .unwrap()
                    .insert(field.to_owned(), value);
                let input = toml::to_string(&raw).unwrap();
                assert_schema_and_rust_agree(&schema, &input);
                assert!(FactoryConfig::from_toml(&input).is_err());
            }
            let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
            raw["acme"]["engines"][engine]
                .as_table_mut()
                .unwrap()
                .insert(field.to_owned(), toml::Value::String("a".repeat(128)));
            let input = toml::to_string(&raw).unwrap();
            assert_schema_and_rust_agree(&schema, &input);
            assert!(FactoryConfig::from_toml(&input).is_ok());
        }
    }
}

#[test]
fn whole_document_schema_requires_acme_and_allows_any_foreign_values() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert_eq!(schema["required"], serde_json::json!(["acme"]));
    for input in [
        "",
        "[acme]",
        "acme = false",
        "acme = []",
        "[[acme]]",
        "[acme.modules.ci]\nenabled = true",
    ] {
        assert_schema_and_rust_agree(&schema, input);
        let raw: toml::Value = toml::from_str(input).unwrap();
        assert!(!validator.is_valid(&serde_json::to_value(raw).unwrap()));
    }
    let legacy = FACTORY.replace("[acme]\n", "").replace("[acme.", "[");
    assert_schema_and_rust_agree(&schema, &legacy);
    assert!(FactoryConfig::from_toml(&legacy).is_err());
    let foreign = format!(
        "schema_version = 'foreign'\nrepository = false\nmodules = [1, 2]\ntoolchain = 2026-12-14T12:34:56Z\ndate = 2026-12-14\ntime = 12:34:56\nAcme = 3\n[other]\nunknown = {{ nested = true }}\n[[other.items]]\nvalue = 'foreign'\n{FACTORY}"
    );
    assert_schema_and_rust_agree(&schema, &foreign);
    assert!(FactoryConfig::from_toml(&foreign).is_ok());
}

#[test]
fn schema_and_rust_reject_acme_version_and_nested_contract_errors() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for version in ["-1", "'0'", "1", "false"] {
        let input = format!(
            "schema_version = 0\n{}",
            FACTORY.replace("schema_version = 0", &format!("schema_version = {version}"))
        );
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_err());
    }

    for input in [
        format!(
            "schema_version = 0\n{}",
            FACTORY.replace("schema_version = 0\n", "")
        ),
        FACTORY.replace("[acme]", "[acme]\nunknown = true"),
        FACTORY.replace("[acme.modules.ci]", "[acme.modules.ci]\nenabeld = true"),
        format!("{FACTORY}\n[acme.modules.unknown]\nenabled = false"),
        format!("{FACTORY}\n[acme.modules.ops.extra]\nvalue = true"),
        format!(
            "{legacy}\n[acme]\nschema_version = 0",
            legacy = FACTORY.replace("[acme]\n", "").replace("[acme.", "[")
        ),
    ] {
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_err());
    }
}

#[test]
fn acme_string_fields_reject_toml_datetime_types_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for datetime in ["2026-12-14", "12:34:56", "2026-12-14T12:34:56Z"] {
        let input = FACTORY.replace(
            "repository = \"tylerbutler/acme\"",
            &format!("repository = {datetime}"),
        );
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_err());
    }
}

#[test]
fn foreign_private_serde_keys_are_unconstrained_in_the_document_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let raw: toml::Value = toml::from_str(FACTORY).unwrap();
    let mut document = serde_json::to_value(raw).unwrap();
    document["other"] = serde_json::json!({ "$__toml_private_datetime": "anything" });
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&document));

    let input = format!("other = {{ \"$__toml_private_datetime\" = 'anything' }}\n{FACTORY}");
    assert!(FactoryConfig::from_toml(&input).is_ok());
}
