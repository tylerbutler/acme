#[path = "support/shared_config.rs"]
mod shared_config;

use acme::{ConfigError, FactoryConfig};
use std::fmt::Write;

const FACTORY: &str = include_str!("fixtures/factory-cargo-dist.toml");
const EXISTING: &str = include_str!("fixtures/factory-v2-no-agents.toml");

#[test]
fn spec_issues_preserves_outside_tools_presence_when_enabled_or_disabled() {
    for enabled in [true, false] {
        for declaration in [
            "",
            "outside_tools = []",
            "outside_tools = ['Trellis', 'gh-aw']",
        ] {
            let input = format!(
                "{FACTORY}\n[acme.modules.spec_issues]\nenabled = {enabled}\n{declaration}"
            );
            let mut config = FactoryConfig::from_toml(&input).unwrap();
            let serialized = serde_json::to_value(&config).unwrap();
            let settings = &serialized["modules"]["spec_issues"];
            assert_eq!(settings["enabled"], enabled);
            let expected = match declaration {
                "" => None,
                "outside_tools = []" => Some(serde_json::json!([])),
                _ => Some(serde_json::json!(["Trellis", "gh-aw"])),
            };
            assert_eq!(settings.get("outside_tools"), expected.as_ref());
            config.modules.spec_issues.disable();
            let disabled = serde_json::to_value(&config).unwrap();
            assert_eq!(disabled["modules"]["spec_issues"]["enabled"], false);
            assert_eq!(
                disabled["modules"]["spec_issues"].get("outside_tools"),
                expected.as_ref()
            );
            assert_eq!(
                config.modules.spec_issues.as_ref().is_some(),
                expected.is_some()
            );
        }
    }
}

#[test]
fn spec_issues_rejects_duplicate_outside_tools_ignoring_case_even_when_disabled() {
    for enabled in [true, false] {
        for names in [
            "['Trellis', 'Trellis']",
            "['Trellis', 'trellis']",
            "['gh-aw', 'GH-AW']",
            "['GitHub Actions', 'GitHub actions']",
        ] {
            let input = format!(
                "{FACTORY}\n[acme.modules.spec_issues]\nenabled = {enabled}\noutside_tools = {names}"
            );
            let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
            assert!(error.contains("unique ignoring case"), "{error}");
        }
    }
}

#[test]
fn retired_release_intent_settings_explain_the_migration() {
    let mut document: toml::Value = toml::from_str(FACTORY).unwrap();
    document["acme"]["modules"]["release_intent"]
        .as_table_mut()
        .unwrap()
        .insert(
            "settings".into(),
            toml::Value::try_from(serde_json::json!({"changie": "1.27.0"})).unwrap(),
        );
    let input = toml::to_string(&document).unwrap();
    let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
    for guidance in ["remove", "implementation", "acme sync --check"] {
        assert!(error.contains(guidance), "{error}");
    }
}

#[test]
fn loads_factory_fixture_and_selected_modules() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/factory-cargo-dist.toml"
    );
    let config = FactoryConfig::load(path).expect("fixture should load");

    assert_eq!(config.schema_version, 2);
    assert_eq!(config.repository, "tylerbutler/acme");
    assert!(!config.coordinator.automatic_dispatch);
    assert_eq!(config.coordinator.max_active_tasks, 0);
    assert_eq!(
        config
            .modules
            .intake
            .as_ref()
            .unwrap()
            .engine
            .inference_token_secret,
        "GH_PAT"
    );
    assert!(config.modules.release.enabled());
    assert!(config.modules.release_intent.as_ref().unwrap().enabled);
}

#[test]
fn loads_explicit_coordinator_limits_without_changing_the_fixture_default() {
    let configured = format!(
        "{FACTORY}\n[acme.coordinator]\nautomatic_dispatch = true\nmax_active_tasks = 2\nmax_assignments_per_reconciliation = 1\nmax_attempts = 3\n"
    );
    let config = FactoryConfig::from_toml(&configured).expect("coordinator config should load");

    assert!(config.coordinator.automatic_dispatch);
    assert_eq!(config.coordinator.max_active_tasks, 2);
    assert_eq!(config.coordinator.max_assignments_per_reconciliation, 1);
    assert_eq!(config.coordinator.max_attempts, 3);
}

#[test]
fn next_build_defaults_its_limit_and_rejects_nonpositive_values() {
    let enabled = format!("{FACTORY}\n[acme.modules.next_build]\nenabled = true\n");
    let config = FactoryConfig::from_toml(&enabled).expect("next_build should load");
    assert_eq!(
        config
            .modules
            .next_build
            .as_ref()
            .unwrap()
            .max_active_builds,
        3
    );

    for limit in [0, -1] {
        let invalid = format!(
            "{FACTORY}\n[acme.modules.next_build]\nenabled = true\nmax_active_builds = {limit}\n"
        );
        let error = FactoryConfig::from_toml(&invalid)
            .expect_err("next_build must reject a nonpositive limit")
            .to_string();
        assert!(error.contains("max_active_builds"), "{error}");
    }
}

#[test]
fn configurable_github_settings_are_typed_and_keep_explicit_presence() {
    let input = shared_config::with_settings(
        EXISTING,
        r#"[acme.github.repository]
allow_auto_merge = true
has_wiki = false
has_projects = false
delete_branch_on_merge = true
allow_merge_commit = false
allow_squash_merge = true
allow_rebase_merge = false

[acme.modules.ci]
checks = [{ context = "CI", integration_id = 15368 }]

[acme.github.ruleset]
name = "protected-main"
required_linear_history = true
required_review_thread_resolution = false
bypass_actors = [{ actor_type = "Integration", actor_id = 123, bypass_mode = "pull_request" }]
"#,
    );
    let parsed = FactoryConfig::from_toml(&input).expect("approved GitHub settings should load");
    let serialized = serde_json::to_value(parsed).unwrap();
    assert_eq!(
        serialized["github"],
        serde_json::json!({
            "repository": {
                "allow_auto_merge": true,
                "has_wiki": false,
                "has_projects": false,
                "delete_branch_on_merge": true,
                "allow_merge_commit": false,
                "allow_squash_merge": true,
                "allow_rebase_merge": false
            },
            "ruleset": {
                "name": "protected-main",
                "required_linear_history": true,
                "required_review_thread_resolution": false,
                "bypass_actors": [
                    {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
                ]
            }
        })
    );
    let without_github = FACTORY.replace("[acme.github]\n\n", "").replace(
        "[acme.github.issue_forms]\nblank_issues_enabled = false\n",
        "",
    );
    assert!(
        serde_json::to_value(FactoryConfig::from_toml(&without_github).unwrap())
            .unwrap()
            .get("github")
            .is_none(),
        "omitting the new tables must not change normalized legacy config"
    );
    let explicitly_empty = format!("{without_github}\n[acme.github]\n");
    assert_eq!(
        serde_json::to_value(FactoryConfig::from_toml(&explicitly_empty).unwrap()).unwrap()["github"],
        serde_json::json!({}),
        "an explicitly empty table must still participate in normalized config binding"
    );
}

#[test]
fn configurable_github_settings_reject_invalid_names_lists_and_actor_values() {
    for settings in [
        r"[acme.modules.ci]
checks = []

[acme.github.ruleset]
",
        r#"[acme.modules.ci]
checks = [{ context = "CI" }, { context = "CI", integration_id = 12 }]

[acme.github.ruleset]
"#,
        r#"[acme.modules.ci]
checks = [{ context = "CI", integration_id = 0 }]

[acme.github.ruleset]
"#,
        r#"[acme.modules.ci]
checks = [{ context = "CI", integration_id = -1 }]

[acme.github.ruleset]
"#,
        r#"[acme.github.ruleset]
bypass_actors = [
  { actor_type = "Team", actor_id = 4, bypass_mode = "always" },
  { actor_type = "Team", actor_id = 4, bypass_mode = "pull_request" }
]"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "User", actor_id = 1, bypass_mode = "always" }]"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "Team", actor_id = 1, bypass_mode = "sometimes" }]"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "Team", actor_id = 0, bypass_mode = "always" }]"#,
        r#"[acme.github.ruleset]
bypass_actors = [{ actor_type = "Team", actor_id = -1, bypass_mode = "always" }]"#,
        r#"[acme.github.ruleset]
name = " protected-main""#,
        r#"[acme.modules.ci]
checks = [{ context = "CI " }]

[acme.github.ruleset]
"#,
        r#"[acme.github.repository]
has_wiki = "false""#,
        r"[acme.github.ruleset]
unknown = true",
        r"[acme.github.repository]
unknown = true",
    ] {
        let input = shared_config::with_settings(EXISTING, settings);
        assert!(
            FactoryConfig::from_toml(&input).is_err(),
            "invalid GitHub config was accepted: {settings}"
        );
    }

    let wrong_order = format!(
        "{}\n[acme.github.ruleset]\nrequired_status_checks = [{{ context = \"external/check\" }}, {{ context = \"CI\" }}]\n",
        EXISTING.replace(r#"checks = ["CI"]"#, r#"checks = ["CI", "external/check"]"#,)
    );
    assert!(
        FactoryConfig::from_toml(&wrong_order).is_err(),
        "reordered required_status_checks must be rejected"
    );
}

#[test]
fn reports_malformed_toml() {
    let error =
        FactoryConfig::from_toml("schema_version = [").expect_err("malformed TOML should fail");

    assert!(error.to_string().contains("failed to parse factory TOML"));
}

#[test]
fn rejects_unsupported_schema_versions() {
    let input = FACTORY.replace("schema_version = 2", "schema_version = 3");
    let error = FactoryConfig::from_toml(&input).expect_err("unknown version should fail");

    assert!(error.to_string().contains("acme.schema_version 3"));
}

#[test]
fn rejects_unknown_fields_at_acme_root_and_nested_levels() {
    let root_unknown = FACTORY.replace("[acme]", "[acme]\nunknown = true");
    assert!(FactoryConfig::from_toml(&root_unknown).is_err());

    let nested_unknown = FACTORY.replace(
        "[acme.modules.issue_forms]\nenabled = true",
        "[acme.modules.issue_forms]\nenabled = true\nunknown = true",
    );
    assert!(FactoryConfig::from_toml(&nested_unknown).is_err());
}

#[test]
fn rejects_wrong_types_and_missing_required_fields() {
    let wrong_type = FACTORY.replace("repository = \"tylerbutler/acme\"", "repository = true");
    assert!(FactoryConfig::from_toml(&wrong_type).is_err());

    let missing_field = FACTORY.replace("repository = \"tylerbutler/acme\"\n", "");
    assert!(FactoryConfig::from_toml(&missing_field).is_err());
}

#[test]
fn ignores_all_foreign_values_and_preserves_normalized_serialization() {
    let foreign = r#"
schema_version = "foreign-version"
repository = "FOREIGN_SECRET"
modules = [1, "anything"]
toolchain = 2026-12-14T12:34:56Z
Acme = false
date = 2026-12-14
time = 12:34:56
[other]
unknown = { nested = [false, 42] }
[[other.items]]
name = "FOREIGN_SECRET"
"#;
    let input = format!("{foreign}\n{FACTORY}");
    let expected = FactoryConfig::from_toml(FACTORY).unwrap();
    let actual = FactoryConfig::from_toml(&input).unwrap();
    assert_eq!(actual, expected);
    let serialized = serde_json::to_value(actual).unwrap();
    assert!(serialized.get("acme").is_none());
    assert!(serialized.get("other").is_none());
    assert_eq!(serialized["repository"], "tylerbutler/acme");
}

#[test]
fn requires_an_exact_object_namespace_without_root_fallback() {
    let legacy = FACTORY.replace("[acme]\n", "").replace("[acme.", "[");
    for input in [
        String::new(),
        legacy.clone(),
        FACTORY.replace("[acme", "[Acme"),
    ] {
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("[acme]"), "{error}");
        assert!(error.contains("move"), "{error}");
    }
    for input in [
        "acme = false",
        "acme = 1",
        "acme = 'FOREIGN_SECRET'",
        "acme = []",
        "[[acme]]",
    ] {
        let error = FactoryConfig::from_toml(input).unwrap_err().to_string();
        assert!(error.contains("acme"), "{error}");
        assert!(error.contains("table"), "{error}");
        assert!(!error.contains("FOREIGN_SECRET"), "{error}");
    }
    for input in [
        "[acme]".to_owned(),
        "[acme.modules.ci]\nenabled = true".to_owned(),
        format!("{legacy}\n[acme]\nschema_version = 1"),
    ] {
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme"), "{error}");
        assert!(
            error.contains("missing field") || error.contains("acme.schema_version"),
            "{error}"
        );
    }
}

#[test]
fn accepts_inline_tables_and_dotted_keys() {
    let parsed: toml::Value = toml::from_str(FACTORY).unwrap();
    let inline = format!("acme = {}", parsed["acme"]);
    assert_eq!(
        FactoryConfig::from_toml(&inline).unwrap(),
        FactoryConfig::from_toml(FACTORY).unwrap()
    );
    let mut dotted = String::new();
    for (key, value) in parsed["acme"].as_table().unwrap() {
        writeln!(dotted, "acme.{key} = {value}").unwrap();
    }
    assert_eq!(
        FactoryConfig::from_toml(&dotted).unwrap(),
        FactoryConfig::from_toml(FACTORY).unwrap()
    );
}

#[test]
fn rejects_unknown_fields_at_each_acme_depth_with_document_paths() {
    for (header, field, path) in [
        ("[acme]", "repositroy = true", "acme"),
        ("[acme.modules.ci]", "enabeld = true", "acme.modules.ci"),
        (
            "[acme.modules.build_cloud.engine]",
            "extra = true",
            "acme.modules.build_cloud.engine",
        ),
        (
            "[acme.modules.toolchain]",
            "extra = true",
            "acme.modules.toolchain",
        ),
        (
            "[acme.modules.issue_forms]",
            "extra = true",
            "acme.modules.issue_forms",
        ),
    ] {
        let input = format!(
            "foreign = 'FOREIGN_SECRET'\n{}",
            FACTORY.replace(header, &format!("{header}\n{field}"))
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        if let Some(parent) = path.strip_suffix(".engine") {
            assert!(
                error.contains(parent) && error.contains("in `engine`"),
                "{error}"
            );
        } else {
            assert!(error.contains(path), "{error}");
        }
        assert!(error.contains("unknown field"), "{error}");
        assert!(!error.contains("FOREIGN_SECRET"), "{error}");
    }
    let unknown_module = format!("{FACTORY}\n[acme.modules.unknown]\nenabled = false");
    assert!(FactoryConfig::from_toml(&unknown_module).is_err());
}

#[test]
fn foreign_versions_cannot_supply_or_override_the_acme_version() {
    for version in [None, Some("-1"), Some("'0'"), Some("0")] {
        let nested =
            version.map_or_else(String::new, |value| format!("schema_version = {value}\n"));
        let input = format!(
            "schema_version = 1\n{}",
            FACTORY.replace("schema_version = 2\n", &nested)
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme"), "{error}");
    }
}

#[test]
fn malformed_foreign_toml_never_exposes_source_or_values() {
    for foreign in [
        "foreign = 'FOREIGN_SECRET'\nforeign = 'OTHER_SECRET'",
        "[other]\nvalue = 'FOREIGN_SECRET'\nvalue = 1",
        "[other]\n[other]\nsecret = 'FOREIGN_SECRET'",
        "[other]\nvalue = \"FOREIGN_SECRET",
        "FOREIGN_SECRET = [",
    ] {
        let input = format!("{foreign}\n{FACTORY}");
        let error = FactoryConfig::from_toml(&input).unwrap_err();
        assert!(matches!(error, ConfigError::Parse(_)));
        let mut current: Option<&dyn std::error::Error> = Some(&error);
        while let Some(error) = current {
            let diagnostic = format!("{error} {error:?}");
            assert!(!diagnostic.contains("FOREIGN_SECRET"), "{diagnostic}");
            assert!(!diagnostic.contains("OTHER_SECRET"), "{diagnostic}");
            current = error.source();
        }
    }
}

#[test]
fn foreign_tables_do_not_interpret_private_serde_keys() {
    let input = format!("other = {{ \"$__toml_private_datetime\" = 'anything' }}\n{FACTORY}");
    assert_eq!(
        FactoryConfig::from_toml(&input).unwrap(),
        FactoryConfig::from_toml(FACTORY).unwrap()
    );
}

#[test]
fn foreign_numbers_are_not_limited_by_serde_representations() {
    let expected = FactoryConfig::from_toml(FACTORY).unwrap();
    for foreign in [
        "FOREIGN_SECRET = 1e9999",
        "FOREIGN_SECRET = 99999999999999999999999999999999999999999999999999",
        "FOREIGN_SECRET = { nested = [1e9999, -1e9999] }",
    ] {
        let input = format!("{foreign}\n{FACTORY}");
        assert_eq!(FactoryConfig::from_toml(&input).unwrap(), expected);
    }
}

#[test]
fn acme_string_fields_do_not_accept_toml_dates_or_times() {
    for datetime in ["2026-12-14", "12:34:56", "2026-12-14T12:34:56Z"] {
        let input = FACTORY.replace(
            "repository = \"tylerbutler/acme\"",
            &format!("repository = {datetime}"),
        );
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme.repository"), "{error}");
    }
}

#[test]
fn ruleset_target_ref_and_dismiss_stale_reviews_defaults_and_validation() {
    let default_config = FactoryConfig::from_toml(FACTORY).unwrap();
    assert!(default_config.github.as_ref().unwrap().ruleset.is_none());

    let configured_input = format!(
        "{FACTORY}\n[acme.github.ruleset]\ntarget_ref = \"~DEFAULT_BRANCH\"\ndismiss_stale_reviews_on_push = false\n"
    );
    let configured = FactoryConfig::from_toml(&configured_input).unwrap();
    let ruleset = configured.github.unwrap().ruleset.unwrap();
    assert_eq!(
        ruleset.target_ref,
        Some(acme::config::RulesetTargetRef::DefaultBranch)
    );
    assert_eq!(ruleset.dismiss_stale_reviews_on_push, Some(false));

    let empty_ruleset_input = format!("{FACTORY}\n[acme.github.ruleset]\n");
    let empty_ruleset = FactoryConfig::from_toml(&empty_ruleset_input).unwrap();
    let serialized = serde_json::to_value(&empty_ruleset).unwrap();
    let ruleset_obj = serialized["github"]["ruleset"].as_object().unwrap();
    assert!(!ruleset_obj.contains_key("target_ref"));
    assert!(!ruleset_obj.contains_key("dismiss_stale_reviews_on_push"));

    for invalid in [
        "target_ref = \"refs/heads/develop\"",
        "target_ref = \"~ALL\"",
        "target_ref = \"\"",
        "dismiss_stale_reviews_on_push = \"false\"",
    ] {
        let input = format!("{FACTORY}\n[acme.github.ruleset]\n{invalid}\n");
        let error = FactoryConfig::from_toml(&input).unwrap_err().to_string();
        assert!(error.contains("acme.github.ruleset"), "{invalid}: {error}");
    }
}
