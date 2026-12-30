use acme::config::{
    CiModuleConfig, IntakeModuleConfig, IssueManagementConfig, ReleaseIntentModuleConfig,
    ReleaseModuleConfig, ReviewModuleConfig,
};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Value, json};

fn accepts<T: JsonSchema>(input: &Value) -> bool {
    let schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value();
    jsonschema::validator_for(&schema).unwrap().is_valid(input)
}

#[test]
fn module_types_define_their_implementation_variants() {
    let existing = json!({
        "enabled": false, "management": "existing",
        "checks": ["CI"]
    });
    assert!(accepts::<CiModuleConfig>(&existing));
    let mut invalid = existing.clone();
    invalid["implementation"] = json!("rust");
    assert!(!accepts::<CiModuleConfig>(&invalid));
    invalid = existing;
    invalid["project_checks"] = json!([]);
    assert!(!accepts::<CiModuleConfig>(&invalid));
    let generated = json!({
        "enabled": true, "implementation": "rust",
        "steps": [{"name": "Tests", "command": "cargo test --locked"}]
    });
    assert!(accepts::<CiModuleConfig>(&generated));
    let mut invalid = generated;
    invalid["gleam"] = json!({});
    assert!(!accepts::<CiModuleConfig>(&invalid));

    assert!(accepts::<ReleaseModuleConfig>(
        &json!({"enabled": false, "implementation": "cargo_dist"})
    ));
    assert!(!accepts::<ReleaseModuleConfig>(
        &json!({"enabled": true, "implementation": "cargo_dist",
               "cargo_dist": {"release_label": "release"}, "trellis_hex": {}})
    ));
    assert!(accepts::<ReleaseIntentModuleConfig>(&json!({
        "enabled": false, "implementation": "changie"
    })));
}

#[test]
fn module_types_define_field_constraints() {
    let intake = json!({
        "enabled": false,
        "roles": ["admin"],
        "engine": {"provider": "copilot", "inference_token_secret": "INTAKE_TOKEN", "max_ai_credits_per_run": 1000}
    });
    assert!(accepts::<IntakeModuleConfig>(&intake));
    for roles in [json!([]), json!(["unsupported"])] {
        let mut invalid = intake.clone();
        invalid["roles"] = roles;
        assert!(!accepts::<IntakeModuleConfig>(&invalid));
    }

    let mut invalid = intake;
    invalid["engine"]["inference_token_secret"] = json!("GITHUB_TOKEN");
    assert!(!accepts::<IntakeModuleConfig>(&invalid));
    assert!(!accepts::<IssueManagementConfig>(&json!({"enabled": true})));
    assert!(accepts::<IssueManagementConfig>(
        &json!({"enabled": true, "report_issue": 1})
    ));

    let review = json!({
        "enabled": true,
        "triggers": ["pr_opened", "on_demand"],
        "max_findings": 10,
        "timeout_minutes": 10,
        "engine": {"provider": "copilot", "inference_token_secret": "REVIEW_TOKEN", "max_ai_credits_per_run": 5000}
    });
    assert!(accepts::<ReviewModuleConfig>(&review));
    for (field, value) in [
        ("triggers", json!([])),
        ("triggers", json!(["pr_opened", "pr_opened"])),
        ("triggers", json!(["other"])),
        ("max_findings", json!(21)),
        ("timeout_minutes", json!(0)),
    ] {
        let mut invalid = review.clone();
        invalid[field] = value;
        assert!(!accepts::<ReviewModuleConfig>(&invalid));
    }
}

#[test]
fn typed_variants_preserve_v2_fixture_roundtrips() {
    for input in [
        include_str!("fixtures/factory-v2-no-agents.toml"),
        include_str!("fixtures/factory-no-release.toml"),
        include_str!("fixtures/factory-cargo-dist.toml"),
    ] {
        let config = acme::FactoryConfig::from_toml(input).unwrap();
        let document =
            toml::to_string(&std::collections::BTreeMap::from([("acme", &config)])).unwrap();
        assert_eq!(acme::FactoryConfig::from_toml(&document).unwrap(), config);
    }
}

#[test]
fn typed_release_variants_reject_unknown_fields() {
    let config =
        acme::FactoryConfig::from_toml(include_str!("fixtures/factory-cargo-dist.toml")).unwrap();
    let release = serde_json::to_value(config.modules.release.as_ref().unwrap()).unwrap();
    for nested in [false, true] {
        let mut invalid = release.clone();
        if nested {
            invalid["cargo_dist"]["unexpected"] = json!(true);
        } else {
            invalid["unexpected"] = json!(true);
        }
        assert!(!accepts::<ReleaseModuleConfig>(&invalid));
        assert!(serde_json::from_value::<ReleaseModuleConfig>(invalid).is_err());
    }
    let intent = serde_json::to_value(config.modules.release_intent.as_ref().unwrap()).unwrap();
    for nested in [false, true] {
        let mut invalid = intent.clone();
        if nested {
            invalid["changie"]["unexpected"] = json!(true);
        } else {
            invalid["unexpected"] = json!(true);
        }
        assert!(!accepts::<ReleaseIntentModuleConfig>(&invalid));
        assert!(serde_json::from_value::<ReleaseIntentModuleConfig>(invalid).is_err());
    }
}
