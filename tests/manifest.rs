use acme::{ManifestError, ModuleManifest};

const CI_MANIFEST: &str = include_str!("../modules/ci/module.toml");

#[test]
fn map_metadata_is_optional_and_requires_three_single_line_descriptions() {
    let base = "name = 'sample'\nneeds = []\nprovides = []\ngate = 'example'\n";
    let fields = "input = 'Issue'\noutput = 'Triage'\ntrigger = 'Opened'";
    let original = ModuleManifest::from_toml(base).unwrap();
    let described = ModuleManifest::from_toml(&format!("{base}[map]\n{fields}")).unwrap();
    assert_eq!(original.needs, described.needs);
    assert_eq!(original.provides, described.provides);
    assert_eq!(original.gate, described.gate);
    assert!(
        ModuleManifest::from_toml(&format!("{base}map = ['Issue', 'Triage', 'Opened']")).is_err()
    );

    for invalid in [
        fields.replace("'Issue'", "'  '"),
        fields.replace("'Triage'", "\"one\\ntwo\""),
        fields.replace("'Opened'", "false"),
        fields.replace("trigger = 'Opened'", ""),
        format!("{fields}\nextra = 'unknown'"),
    ] {
        assert!(ModuleManifest::from_toml(&format!("{base}[map]\n{invalid}")).is_err());
    }
}

#[test]
fn consuming_agent_manifests_require_an_exact_compiler_pin() {
    let config =
        acme::FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
    let mut intake =
        ModuleManifest::from_toml(include_str!("../modules/intake/module.toml")).unwrap();
    intake.dependencies.remove("gh-aw");
    let error = acme::manifest::resolve_dependencies(&config, [&intake]).unwrap_err();
    assert!(
        error.contains("intake") && error.contains("gh-aw"),
        "{error}"
    );
    intake
        .dependencies
        .insert("gh-aw".into(), semver::Version::new(1, 4, 8));
    let resolved = acme::manifest::resolve_dependencies(&config, [&intake]).unwrap();
    assert_eq!(resolved["gh-aw"].to_string(), "1.4.8");
}

#[test]
fn enabled_agent_manifests_share_the_actionlint_dependency() {
    let config =
        acme::FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
    for source in [
        include_str!("../modules/intake/module.toml"),
        include_str!("../modules/build-cloud/module.toml"),
        include_str!("../modules/issue-management/module.toml"),
    ] {
        let manifest = ModuleManifest::from_toml(source).unwrap();
        assert_eq!(
            manifest.dependencies["actionlint"].to_string(),
            "1.7.12",
            "{}",
            manifest.name
        );
    }

    let modules = acme::render::configured_modules(&config).unwrap();
    let resolved = acme::manifest::resolve_dependencies(&config, modules.iter()).unwrap();
    assert_eq!(resolved["actionlint"].to_string(), "1.7.12");
}

#[test]
fn accepts_only_full_exact_tool_requirements() {
    for requirement in ["=1.2.3", "=1.2.3-rc.1+build.02"] {
        ModuleManifest::from_toml(&format!(
            "{CI_MANIFEST}\n[dependencies]\nexample = {requirement:?}\n"
        ))
        .expect("full exact requirement");
    }
    for requirement in [
        "",
        "1.2.3",
        "=1.2",
        "=v1.2.3",
        "= 1.2.3",
        " =1.2.3",
        "=1.2.3 ",
        "=1.2.3-01",
        "*",
        "^1.2.3",
        ">=1.2.3",
        "=1.2.3, <2.0.0",
    ] {
        let error = ModuleManifest::from_toml(&format!(
            "{CI_MANIFEST}\n[dependencies]\nexample = {requirement:?}\n"
        ))
        .expect_err("invalid requirement");
        let message = error.to_string();
        assert!(
            message.contains("ci") && message.contains("example"),
            "{message}"
        );
        assert!(message.contains("=X.Y.Z"), "{message}");
    }
}

#[test]
fn rejects_empty_tool_names_and_invalid_dependency_tables() {
    for declaration in [
        "\"\" = \"=1.2.3\"",
        "\" \" = \"=1.2.3\"",
        "tool = 123",
        "tool = \"=1.2.3\"\ntool = \"=1.2.3\"",
    ] {
        assert!(
            ModuleManifest::from_toml(&format!("{CI_MANIFEST}\n[dependencies]\n{declaration}\n"))
                .is_err()
        );
    }
}

#[test]
fn non_string_requirements_identify_the_module_tool_and_required_syntax() {
    let error =
        ModuleManifest::from_toml(&format!("{CI_MANIFEST}\n[dependencies]\nexample = 123\n"))
            .unwrap_err()
            .to_string();
    for detail in ["ci", "example", "=X.Y.Z"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn dependency_resolution_coalesces_equal_requests_and_reports_all_conflicts() {
    let manifest = |name: &str, version: &str| {
        ModuleManifest::from_toml(&format!(
            "name={name:?}\nneeds=[]\nprovides=[]\ngate='test'\n[dependencies]\ntool={version:?}"
        ))
        .unwrap()
    };
    let config =
        acme::FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
    let a = manifest("a", "=1.2.3+one");
    let b = manifest("b", "=1.2.3+one");
    let c = manifest("c", "=1.2.3+two");
    let resolved = acme::manifest::resolve_dependencies(&config, [&a, &b]).unwrap();
    assert_eq!(resolved["tool"].to_string(), "1.2.3+one");
    assert_eq!(
        acme::manifest::resolve_dependencies(&config, [&b]).unwrap(),
        resolved
    );
    let first = acme::manifest::resolve_dependencies(&config, [&a, &b, &c]).unwrap_err();
    let reversed = acme::manifest::resolve_dependencies(&config, [&c, &b, &a]).unwrap_err();
    assert_eq!(first, reversed);
    for text in ["tool", "a", "b", "c", "=1.2.3+one", "=1.2.3+two"] {
        assert!(first.contains(text), "{first}");
    }
}

#[test]
fn implementation_selection_ignores_alternatives_and_requires_the_selected_declaration() {
    let mut config =
        acme::FactoryConfig::from_toml(include_str!("fixtures/factory-cargo-dist.toml")).unwrap();
    let intent =
        ModuleManifest::from_toml(include_str!("../modules/release-intent/module.toml")).unwrap();
    let release = ModuleManifest::from_toml(include_str!(
        "../modules/github-release-execution/module.toml"
    ))
    .unwrap();
    let resolved = acme::manifest::resolve_dependencies(&config, [&intent, &release]).unwrap();
    assert_eq!(resolved.len(), 3);
    assert_eq!(resolved["changie"].to_string(), "1.27.0");
    assert_eq!(
        resolved["github:tylerbutler/acme"].to_string(),
        config.version
    );
    assert!(!resolved.contains_key("trellis"));
    config.modules.release_intent.as_mut().unwrap().settings =
        acme::config::ReleaseIntentSettings::Trellis {};
    config.modules.release.as_mut().unwrap().settings =
        acme::config::ReleaseSettings::RustCoordinated {
            rust_coordinated: serde_json::from_value(serde_json::json!({})).unwrap(),
        };
    let resolved = acme::manifest::resolve_dependencies(&config, [&intent, &release]).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved["trellis"].to_string(), "1.11.0");
    let mut missing = intent;
    missing.dependencies.remove("trellis");
    let error = acme::manifest::resolve_dependencies(&config, [&missing]).unwrap_err();
    assert!(
        error.contains("release_intent") && error.contains("trellis"),
        "{error}"
    );
}

#[test]
fn loads_ci_manifest_fixture() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/modules/ci/module.toml");
    let manifest = ModuleManifest::load(path).expect("CI manifest should load");

    assert_eq!(manifest.name, "ci");
    assert!(manifest.needs.is_empty());
    assert_eq!(manifest.provides, ["ci"]);
    assert_eq!(manifest.gate, "required-status-check");
}

#[test]
fn allows_empty_capability_lists() {
    let manifest = ModuleManifest::from_toml(
        r#"
name = "example"
needs = []
provides = []
gate = "example-gate"
"#,
    )
    .expect("empty capability lists should be valid");

    assert!(manifest.needs.is_empty());
    assert!(manifest.provides.is_empty());
}

#[test]
fn rejects_malformed_unknown_and_wrongly_typed_manifests() {
    for input in [
        "name = [",
        r#"
name = "example"
needs = []
provides = []
gate = "example-gate"
unknown = true
"#,
        r#"
name = "example"
needs = "none"
provides = []
gate = "example-gate"
"#,
    ] {
        assert!(
            matches!(
                ModuleManifest::from_toml(input),
                Err(ManifestError::Parse(_))
            ),
            "manifest should fail parsing: {input}"
        );
    }
}

#[test]
fn rejects_missing_fields() {
    let error = ModuleManifest::from_toml(
        r#"
name = "example"
needs = []
provides = []
"#,
    )
    .expect_err("missing gate should fail");

    assert!(matches!(error, ManifestError::Parse(_)));
}

#[test]
fn rejects_empty_names_gates_and_capability_entries() {
    for (input, field) in [
        (
            r#"
name = ""
needs = []
provides = []
gate = "example-gate"
"#,
            "name",
        ),
        (
            r#"
name = "example"
needs = []
provides = []
gate = " "
"#,
            "gate",
        ),
        (
            r#"
name = "example"
needs = [""]
provides = []
gate = "example-gate"
"#,
            "needs",
        ),
        (
            r#"
name = "example"
needs = []
provides = [" "]
gate = "example-gate"
"#,
            "provides",
        ),
    ] {
        let error = ModuleManifest::from_toml(input).expect_err("empty values should fail");

        assert!(matches!(error, ManifestError::EmptyValue(actual) if actual == field));
    }
}

#[test]
fn ci_fixture_is_metadata_only() {
    let manifest = ModuleManifest::from_toml(CI_MANIFEST).expect("CI manifest should parse");

    assert_eq!(manifest.name, "ci");
    assert_eq!(manifest.provides, ["ci"]);
}

#[test]
fn accepts_module_owned_label_definitions() {
    let input = r#"
name = "example"
needs = []
provides = []
gate = "example-gate"

[[labels]]
name = "needs-spec"
color = "D4C5F9"
description = "Needs an explicit spec and acceptance scenarios"
"#;
    let result = ModuleManifest::from_toml(input);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn rejects_invalid_label_definitions_with_module_context() {
    for fields in [
        "name = ''\ncolor = 'abcdef'\ndescription = 'A label'",
        "name = ' bug'\ncolor = 'abcdef'\ndescription = 'A label'",
        "name = 'bug'\ncolor = '#abcdef'\ndescription = 'A label'",
        "name = 'bug'\ncolor = '12345g'\ndescription = 'A label'",
        "name = 'bug'\ncolor = 'abcdef'\ndescription = ''",
        "name = 'bug'\ncolor = 'abcdef'\ndescription = \"one\\ntwo\"",
        "name = 'bug'\ncolor = 'abcdef'\ndescription = 'A label'\nunknown = true",
    ] {
        let input = format!(
            "name = 'example'\nneeds = []\nprovides = []\ngate = 'example-gate'\n[[labels]]\n{fields}\n"
        );
        assert!(ModuleManifest::from_toml(&input).is_err(), "{fields}");
    }
}

fn labeled_module(module: &str, name: &str, color: &str) -> ModuleManifest {
    ModuleManifest::from_toml(&format!(
        "name = '{module}'\nneeds = []\nprovides = []\ngate = 'example'\n\
         [[labels]]\nname = '{name}'\ncolor = '{color}'\ndescription = 'A shared label'\n"
    ))
    .unwrap()
}

#[test]
fn shared_labels_coalesce_in_stable_order() {
    let alpha = labeled_module("alpha", "shared", "abcdef");
    let beta = labeled_module("beta", "shared", "abcdef");
    let gamma = labeled_module("gamma", "another", "123456");
    let labels = acme::labels::compose([&alpha, &beta, &gamma]).unwrap();
    assert_eq!(
        labels
            .iter()
            .map(|label| label.name.as_str())
            .collect::<Vec<_>>(),
        ["another", "shared"]
    );
    assert_eq!(
        labels,
        acme::labels::compose([&gamma, &beta, &alpha]).unwrap()
    );
    assert_eq!(
        acme::labels::compose([&alpha, &beta]).unwrap(),
        acme::labels::compose([&beta]).unwrap()
    );
}

#[test]
fn label_conflicts_name_both_modules_regardless_of_order() {
    let alpha = labeled_module("alpha", "shared", "abcdef");
    for beta in [
        labeled_module("beta", "shared", "123456"),
        labeled_module("beta", "Shared", "abcdef"),
    ] {
        let error = acme::labels::compose([&alpha, &beta]).unwrap_err();
        assert!(error.contains("alpha") && error.contains("beta"), "{error}");
        assert_eq!(error, acme::labels::compose([&beta, &alpha]).unwrap_err());
    }
}
