#[path = "support/shared_config.rs"]
mod shared_config;

use acme::{ConfigError, FactoryConfig, config::factory_schema};
use serde_json::Value;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");

#[test]
fn form_policy_and_retired_label_selection_agree_with_the_schema() {
    let validator = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    for (replacement, valid) in [
        ("blank_issues_enabled = true", true),
        ("blank_issues_enabled = false", true),
        ("blank_issues_enabled = 'false'", false),
        ("blank_issues_enabled = 0", false),
        ("", false),
        ("blank_issues_enabled = false\nunknown = true", false),
    ] {
        let input = FACTORY.replace("blank_issues_enabled = false", replacement);
        assert_eq!(
            FactoryConfig::from_toml(&input).is_ok(),
            valid,
            "{replacement}"
        );
        assert_eq!(
            validator.is_valid(&toml::from_str::<Value>(&input).unwrap()),
            valid,
            "{replacement}"
        );
    }
    let retired = format!("{FACTORY}\n[acme.modules.labels]\nenabled = false\n");
    assert!(FactoryConfig::from_toml(&retired).is_err());
    assert!(!validator.is_valid(&toml::from_str::<Value>(&retired).unwrap()));
}

#[test]
fn project_settings_validate_targets_and_preserve_value_types() {
    let validator = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    let legacy = FactoryConfig::from_toml(FACTORY).unwrap();
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("settings")
            .is_none()
    );
    let claim = r#"[[acme.settings]]
file = "mise.toml"
key = 'tools."npm:@biomejs/biome"'
mode = "managed"
value = { versions = [1, 1.0, true, { label = "stable" }] }"#;
    let input = format!("{FACTORY}\n{claim}");
    let config = FactoryConfig::from_toml(&input).unwrap();
    assert_ne!(legacy, config);
    let serialized = serde_json::to_value(config).unwrap();
    let versions = &serialized["settings"][0]["value"]["versions"];
    assert!(versions[0].is_i64());
    assert!(versions[1].is_f64());
    assert_eq!(versions[3]["label"], "stable");
    for mode in ["managed", "verify"] {
        let input = input.replace("\"managed\"", &format!("\"{mode}\""));
        FactoryConfig::from_toml(&input).unwrap();
        assert!(validator.is_valid(&toml::from_str::<Value>(&input).unwrap()));
    }
    for invalid in [
        claim.replace("managed", "unmanaged"),
        claim.replace("mise.toml", "mise.json"),
        claim.replace("mise.toml", "../mise.toml"),
        claim.replace("mise.toml", "factory/factory.toml"),
        claim.replace("mise.toml", "foo//bar.toml"),
        claim.replace("mise.toml", "sub/.GIT/config.toml"),
        claim.replace("mise.toml", ".git/config.toml"),
        claim.replace("tools.", "tools.."),
        format!("{claim}\nblock = 'extra'"),
        format!("{claim}\nformat = 'toml'"),
        claim.split("value =").next().unwrap().to_owned(),
    ] {
        let input = format!("{FACTORY}\n{invalid}");
        assert!(FactoryConfig::from_toml(&input).is_err(), "{invalid}");
        assert!(
            !validator.is_valid(&toml::from_str::<Value>(&input).unwrap()),
            "{invalid}"
        );
    }
    for unsupported in ["nan", "inf", "-inf", "2026-01-01"] {
        let input = input.replace("1.0, true", &format!("{unsupported}, true"));
        assert!(FactoryConfig::from_toml(&input).is_err());
        assert!(!validator.is_valid(&toml::from_str::<Value>(&input).unwrap()));
    }
}

#[test]
fn release_intent_uses_module_pins_and_rejects_retired_settings() {
    let validator = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    for (tool, other, fields) in [
        (
            "changie",
            "trellis",
            "version_files = ['Cargo.toml:package.version']",
        ),
        ("trellis", "changie", "release_mode = 'hex'"),
    ] {
        let base = format!(
            "{FACTORY}\n[acme.modules.release_intent]\nenabled = true\nimplementation = '{tool}'\n[acme.modules.release_intent.{tool}]\n{fields}"
        );
        FactoryConfig::from_toml(&base).unwrap();
        assert!(validator.is_valid(&toml::from_str::<Value>(&base).unwrap()));
        let disabled = base.replace(
            "enabled = true\nimplementation = '",
            "enabled = false\nimplementation = '",
        );
        FactoryConfig::from_toml(&disabled).unwrap();
        assert!(validator.is_valid(&toml::from_str::<Value>(&disabled).unwrap()));
        for (setting, valid) in [
            (format!("{tool} = 'v1.2.3-rc.1+build'"), false),
            (String::new(), false),
            (format!("{tool} = 'latest'"), false),
            (format!("{tool} = 123"), false),
            (format!("{tool} = '1.2.3'\n{other} = '1.2.3'"), false),
            (format!("{tool} = '1.2.3'\nunknown = true"), false),
        ] {
            let input = format!("{base}\n[acme.modules.release_intent.settings]\n{setting}");
            assert_eq!(FactoryConfig::from_toml(&input).is_ok(), valid, "{setting}");
            assert_eq!(
                validator.is_valid(&toml::from_str::<Value>(&input).unwrap()),
                valid,
                "{setting}"
            );
        }
    }
}

#[test]
fn bootstrap_metadata_is_optional_but_present_tables_remain_strict() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let original: toml::Value = toml::from_str(FACTORY).unwrap();
    let metadata = original["acme"]["bootstrap"].clone();

    for present in [true, false] {
        let mut document = original.clone();
        if !present {
            document["acme"].as_table_mut().unwrap().remove("bootstrap");
        }
        let input = toml::to_string(&document).unwrap();
        let config = FactoryConfig::from_toml(&input).unwrap();
        assert!(validator.is_valid(&serde_json::to_value(&document).unwrap()));
        assert_eq!(config.bootstrap.is_some(), present);
        let serialized = serde_json::to_value(&config).unwrap();
        if present {
            assert_eq!(
                serialized["bootstrap"],
                serde_json::to_value(&metadata).unwrap()
            );
        } else {
            assert!(serialized.get("bootstrap").is_none());
            assert!(
                toml::from_str::<toml::Value>(&toml::to_string(&config).unwrap())
                    .unwrap()
                    .get("bootstrap")
                    .is_none()
            );
        }
    }

    let mut invalid = vec![toml::Value::Table(toml::Table::new()), false.into()];
    for (field, wrong_type) in [
        ("milestone", false.into()),
        ("golden_source", false.into()),
        ("live_loop_verified", "true".into()),
        ("deferred", "later".into()),
        ("deferred", toml::Value::Array(vec![1.into()])),
    ] {
        let mut partial = metadata.clone();
        partial.as_table_mut().unwrap().remove(field);
        invalid.push(partial);
        let mut wrong = metadata.clone();
        wrong[field] = wrong_type;
        invalid.push(wrong);
    }
    let mut unknown = metadata;
    unknown
        .as_table_mut()
        .unwrap()
        .insert("unknown".into(), true.into());
    invalid.push(unknown);
    for metadata in invalid {
        let mut document = original.clone();
        document["acme"]["bootstrap"] = metadata;
        let input = toml::to_string(&document).unwrap();
        assert!(FactoryConfig::from_toml(&input).is_err(), "{input}");
        assert!(
            !validator.is_valid(&serde_json::to_value(&document).unwrap()),
            "{input}"
        );
    }
}

#[test]
fn issue_management_settings_match_the_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for fields in [
        "enabled = false",
        "enabled = true",
        "enabled = true\nreport_issue = 0",
        "enabled = true\nreport_issue = 2\nschedule = {day=4,hour=24,minute=30}",
        "enabled = true\nreport_issue = 2\n[acme.modules.issue_management.coverage]\n\"../foreign.md\" = 5",
        "enabled = true\nreport_issue = 2\n[acme.modules.issue_management.coverage]\n\"docs/specs/a.md\" = 5",
    ] {
        assert_schema_and_rust_agree(
            &schema,
            &format!("{FACTORY}\n[acme.modules.issue_management]\n{fields}"),
        );
    }
}

#[test]
fn release_fields_are_optional_typed_and_deny_unknown_in_rust_and_schema() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    for settings in [
        "",
        "enabled = false",
        "enabled = true",
        "enabled = true\nimplementation = \"cargo_dist\"",
        "enabled = true\nrelease_label = \"release\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"existing\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"existing\"\nbinary = \"demo\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"existing\"\ninclude = [\"LICENSE\"]",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = []",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\"]",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\", \"LICENSE\"]",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"../outside\"]",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\".hidden\"]",
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release: reviewed\"\ndist_config = \"generated\"\nbinary = \"bad name\"\ninclude = [\"LICENSE\"]",
        "enabled = false\ndist_config = \"generated\"\nbinary = \"demo\"\ninclude = [\"LICENSE\"]",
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
        "[acme.modules.release]\nenabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\nrelease_label = \"release\"",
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
    let with_bypass = selected.replace(
        "[acme.bootstrap]",
        "[acme.github.ruleset]\nbypass_actors = [{ actor_type = \"Team\", actor_id = 1, bypass_mode = \"always\" }]\n\n[acme.bootstrap]",
    );
    assert_schema_and_rust_agree(&schema, &with_bypass);
    assert!(FactoryConfig::from_toml(&with_bypass).is_err());
    let with_empty_bypass = selected.replace(
        "[acme.bootstrap]",
        "[acme.github.ruleset]\nbypass_actors = []\n\n[acme.bootstrap]",
    );
    assert_schema_and_rust_agree(&schema, &with_empty_bypass);
    assert!(FactoryConfig::from_toml(&with_empty_bypass).is_ok());
}

fn assert_schema_and_rust_agree(schema: &Value, input: &str) {
    let toml_value: toml::Value = toml::from_str(input).expect("test case should be valid TOML");
    let json_value = serde_json::to_value(toml_value).expect("TOML value should convert to JSON");
    let validator = jsonschema::validator_for(schema).expect("generated schema should be valid");

    assert_eq!(
        FactoryConfig::from_toml(input).is_ok(),
        validator.is_valid(&json_value),
        "Rust and JSON Schema validation should agree for:\n{input}"
    );
}

#[test]
fn generated_schema_declares_a_dialect_and_validates_raw_factory_toml() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");
    assert!(schema["$schema"].is_string());

    let toml_value: toml::Value = toml::from_str(include_str!("fixtures/factory-cargo-dist.toml"))
        .expect("fixture should be valid TOML");
    let json_value = serde_json::to_value(toml_value).expect("fixture should convert to JSON");
    let validator = jsonschema::validator_for(&schema).expect("generated schema should be valid");

    assert!(validator.is_valid(&json_value));

    assert!(
        schema["properties"]["acme"]["properties"]["coordinator"].is_object(),
        "schema should support optional coordinator settings"
    );
    assert!(
        !schema["properties"]["acme"]["required"]
            .as_array()
            .expect("required fields should be an array")
            .iter()
            .any(|field| field == "coordinator"),
        "coordinator settings should remain optional for the existing fixture"
    );
}

#[test]
fn github_settings_are_optional_but_their_optional_values_are_not_nullable() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");
    let validator = jsonschema::validator_for(&schema).expect("generated schema should be valid");
    let mut document = serde_json::to_value(toml::from_str::<toml::Value>(FACTORY).unwrap())
        .expect("factory should convert to JSON");

    document["acme"]["github"] = serde_json::json!({});
    assert!(validator.is_valid(&document), "empty github table is valid");

    for (path, value) in [
        ("/acme/github", serde_json::Value::Null),
        ("/acme/github/repository", serde_json::Value::Null),
        ("/acme/github/ruleset", serde_json::Value::Null),
        (
            "/acme/github/repository/has_projects",
            serde_json::Value::Null,
        ),
        ("/acme/github/ruleset/target_ref", serde_json::Value::Null),
        (
            "/acme/github/ruleset/dismiss_stale_reviews_on_push",
            serde_json::Value::Null,
        ),
        (
            "/acme/github/ruleset/required_status_checks",
            serde_json::Value::Null,
        ),
        (
            "/acme/github/ruleset/required_status_checks",
            serde_json::json!([{"context": "CI", "integration_id": null}]),
        ),
        (
            "/acme/github/ruleset/bypass_actors",
            serde_json::json!([{"actor_type": "Team", "actor_id": null, "bypass_mode": "always"}]),
        ),
    ] {
        let mut candidate = document.clone();
        let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
        let parent = parts[..parts.len() - 1]
            .iter()
            .fold(&mut candidate, |value, key| &mut value[*key]);
        parent[parts[parts.len() - 1]] = value;
        assert!(
            !validator.is_valid(&candidate),
            "schema accepted null or malformed optional value at {path}: {candidate}"
        );
    }

    let omitted = serde_json::to_value(toml::from_str::<toml::Value>(FACTORY).unwrap()).unwrap();
    assert!(validator.is_valid(&omitted), "omitted github is valid");
}

#[test]
fn schema_and_rust_reject_the_same_parsed_toml_contract_errors() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");

    let coordinator = FACTORY.replace(
        "[acme.bootstrap]",
        "[acme.coordinator]\nautomatic_dispatch = true\nmax_active_tasks = 2\nmax_assignments_per_reconciliation = 1\nmax_attempts = 3\n\n[acme.bootstrap]",
    );
    assert_schema_and_rust_agree(&schema, &coordinator);

    let unsupported_version = FACTORY.replace("schema_version = 1", "schema_version = 0");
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
fn github_schema_constrains_local_values_and_rust_checks_relationships() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");
    for settings in [
        r#"[acme.github.ruleset]
target_ref = "refs/heads/main"
dismiss_stale_reviews_on_push = true"#,
        r#"[acme.github.ruleset]
target_ref = "~DEFAULT_BRANCH"
dismiss_stale_reviews_on_push = false"#,
    ] {
        let input = shared_config::with_settings(FACTORY, settings);
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_ok(), "{settings}");
    }

    for settings in [
        r#"[acme.github.ruleset]
name = " main""#,
        r#"[acme.github.ruleset]
target_ref = "refs/heads/master""#,
        r#"[acme.github.ruleset]
target_ref = "~ALL""#,
        r#"[acme.github.ruleset]
target_ref = " refs/heads/main""#,
        r#"[acme.github.ruleset]
dismiss_stale_reviews_on_push = "false""#,
        r#"[acme.modules.ci]
required_checks = [{ context = "CI " }]

[acme.github.ruleset]
"#,
        r"[acme.modules.ci]
required_checks = []

[acme.github.ruleset]
",
        r#"[acme.modules.ci]
required_checks = [{ context = "CI", integration_id = 0 }]

[acme.github.ruleset]
"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "User", actor_id = 1, bypass_mode = "always" }]"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "Team", actor_id = 1, bypass_mode = "on_merge" }]"#,
    ] {
        let input = shared_config::with_settings(FACTORY, settings);
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_err(), "{settings}");
    }

    {
        let settings = r#"[acme.github.ruleset]
bypass_actors = [
  { actor_type = "Team", actor_id = 1, bypass_mode = "always" },
  { actor_type = "Team", actor_id = 1, bypass_mode = "pull_request" }
]"#;
        let input = shared_config::with_settings(FACTORY, settings);
        let raw: toml::Value = toml::from_str(&input).expect("relationship case is valid TOML");
        let json = serde_json::to_value(raw).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(
            validator.is_valid(&json),
            "JSON Schema cannot express this cross-field/duplicate constraint"
        );
        assert!(
            FactoryConfig::from_toml(&input).is_err(),
            "Rust must enforce cross-field/duplicate constraint: {settings}"
        );
    }
}

#[test]
fn github_string_schema_matches_rust_unicode_edges_and_limits_integer_ids() {
    let schema = serde_json::to_value(factory_schema()).expect("schema should serialize");
    for (name, valid) in [
        ("main\u{00a0}", false),
        ("\u{3000}main", false),
        ("main\u{0085}suffix", false),
        ("main\nsuffix", false),
        ("\u{feff}main", true),
        ("main\u{feff}", true),
        ("main\u{2028}suffix", true),
    ] {
        let name = toml::Value::String(name.to_owned());
        let input = FACTORY.replace(
            "[acme.bootstrap]",
            &format!("[acme.github.ruleset]\nname = {name}\n\n[acme.bootstrap]"),
        );
        assert_schema_and_rust_agree(&schema, &input);
        assert_eq!(FactoryConfig::from_toml(&input).is_ok(), valid, "{name}");
    }

    let maximum = shared_config::with_settings(
        FACTORY,
        &format!(
            "[acme.modules.ci]\nrequired_checks = [{{ context = \"CI\", integration_id = {} }}]\n[acme.github.ruleset]\nbypass_actors = [{{ actor_type = \"Integration\", actor_id = {}, bypass_mode = \"pull_request\" }}]",
            i64::MAX,
            i64::MAX
        ),
    );
    assert_schema_and_rust_agree(&schema, &maximum);
    assert!(FactoryConfig::from_toml(&maximum).is_ok());

    let zero_actor_id = FACTORY.replace(
        "[acme.bootstrap]",
        "[acme.github.ruleset]\nbypass_actors = [{ actor_type = \"Integration\", actor_id = 0, bypass_mode = \"pull_request\" }]\n\n[acme.bootstrap]",
    );
    assert_schema_and_rust_agree(&schema, &zero_actor_id);
    assert!(FactoryConfig::from_toml(&zero_actor_id).is_err());

    let validator = jsonschema::validator_for(&schema).unwrap();
    let mut overflow_integration_id =
        serde_json::to_value(toml::from_str::<toml::Value>(FACTORY).unwrap()).unwrap();
    overflow_integration_id["acme"]["modules"]["ci"]["required_checks"] = serde_json::json!([
        {
            "context": "CI",
            "integration_id": 9_223_372_036_854_775_808u64
        }
    ]);
    assert!(
        !validator.is_valid(&overflow_integration_id),
        "schema must reject integration_id values larger than i64::MAX"
    );

    let mut overflow_actor_id =
        serde_json::to_value(toml::from_str::<toml::Value>(FACTORY).unwrap()).unwrap();
    overflow_actor_id["acme"]["github"]["ruleset"]["bypass_actors"] = serde_json::json!([
        {
            "actor_type": "Integration",
            "actor_id": 9_223_372_036_854_775_808u64,
            "bypass_mode": "pull_request"
        }
    ]);
    assert!(
        !validator.is_valid(&overflow_actor_id),
        "schema must reject actor_id values larger than i64::MAX"
    );

    let mut null_github =
        serde_json::to_value(toml::from_str::<toml::Value>(FACTORY).unwrap()).unwrap();
    null_github["acme"]["github"] = serde_json::Value::Null;
    assert!(
        !validator.is_valid(&null_github),
        "schema must reject null acme.github"
    );
}

#[test]
fn github_name_schema_matches_rust_for_every_unicode_whitespace_and_control_character() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for codepoint in 0..=0x10_ffff {
        let Some(character) = char::from_u32(codepoint) else {
            continue;
        };
        if !character.is_whitespace() && !character.is_control() {
            continue;
        }
        for (name, valid) in [
            (format!("{character}name"), false),
            (format!("name{character}"), false),
            (format!("na{character}me"), !character.is_control()),
        ] {
            let input = FACTORY.replace(
                "[acme.bootstrap]",
                &format!(
                    "[acme.github.ruleset]\nname = {}\n\n[acme.bootstrap]",
                    toml::Value::String(name.clone())
                ),
            );
            let config_valid = FactoryConfig::from_toml(&input).is_ok();
            let raw: toml::Value = toml::from_str(&input).unwrap();
            let schema_valid = validator.is_valid(&serde_json::to_value(raw).unwrap());
            assert_eq!(config_valid, valid, "Rust behavior for {name:?}");
            assert_eq!(
                schema_valid, valid,
                "schema behavior for {name:?} (U+{codepoint:04X})"
            );
        }
    }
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
        if mode.as_str() == Some("existing") {
            let ci = raw["acme"]["modules"]["ci"].as_table_mut().unwrap();
            ci.remove("implementation");
            ci.insert("commands".into(), Vec::<String>::new().into());
            ci.insert("step_names".into(), Vec::<String>::new().into());
        }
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
fn schema_accepts_open_gleam_profile_strings_and_strict_nested_fields() {
    let schema = serde_json::to_value(factory_schema()).unwrap();
    let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
    raw["acme"]["profile"] = "library".into();
    raw["acme"]["languages"] = toml::Value::Array(vec!["gleam".into()]);
    let ci = raw["acme"]["modules"]["ci"].as_table_mut().unwrap();
    ci.remove("implementation");
    ci.insert("commands".into(), Vec::<String>::new().into());
    ci.insert("step_names".into(), Vec::<String>::new().into());
    raw["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .insert("management".into(), "existing".into());
    let input = toml::to_string(&raw).unwrap();
    assert_schema_and_rust_agree(&schema, &input);
    assert!(FactoryConfig::from_toml(&input).is_ok());
    raw["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .insert("unknown".into(), true.into());
    let input = toml::to_string(&raw).unwrap();
    assert_schema_and_rust_agree(&schema, &input);
    assert!(FactoryConfig::from_toml(&input).is_err());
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
                raw["acme"]["modules"][engine]["engine"]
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
    assert!(
        config
            .modules
            .intake
            .as_ref()
            .unwrap()
            .engine
            .controller_model
            .is_none()
    );
    assert!(
        config
            .modules
            .intake
            .as_ref()
            .unwrap()
            .engine
            .detection_model
            .is_none()
    );
    assert!(
        config
            .modules
            .build_cloud
            .as_ref()
            .unwrap()
            .engine
            .controller_model
            .is_none()
    );
    assert!(
        config
            .modules
            .build_cloud
            .as_ref()
            .unwrap()
            .engine
            .detection_model
            .is_none()
    );
    assert_eq!(
        config
            .modules
            .build_cloud
            .as_ref()
            .unwrap()
            .engine
            .builder_model
            .as_str(),
        "gpt-6.1-sol"
    );
    for engine in ["intake", "build_cloud"] {
        for field in ["controller_model", "detection_model"] {
            for value in [
                toml::Value::Integer(1),
                toml::Value::Boolean(true),
                toml::Value::Array(Vec::new()),
                toml::Value::String("a".repeat(129)),
            ] {
                let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
                raw["acme"]["modules"][engine]["engine"]
                    .as_table_mut()
                    .unwrap()
                    .insert(field.to_owned(), value);
                let input = toml::to_string(&raw).unwrap();
                assert_schema_and_rust_agree(&schema, &input);
                assert!(FactoryConfig::from_toml(&input).is_err());
            }
            let mut raw: toml::Value = toml::from_str(FACTORY).unwrap();
            raw["acme"]["modules"][engine]["engine"]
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
    for version in ["-1", "'0'", "0", "false"] {
        let input = format!(
            "schema_version = 1\n{}",
            FACTORY.replace("schema_version = 1", &format!("schema_version = {version}"))
        );
        assert_schema_and_rust_agree(&schema, &input);
        assert!(FactoryConfig::from_toml(&input).is_err());
    }

    for input in [
        format!(
            "schema_version = 1\n{}",
            FACTORY.replace("schema_version = 1\n", "")
        ),
        FACTORY.replace("[acme]", "[acme]\nunknown = true"),
        FACTORY.replace("[acme.modules.ci]", "[acme.modules.ci]\nenabeld = true"),
        format!("{FACTORY}\n[acme.modules.unknown]\nenabled = false"),
        format!("{FACTORY}\n[acme.modules.ops.extra]\nvalue = true"),
        format!(
            "{legacy}\n[acme]\nschema_version = 1",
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
