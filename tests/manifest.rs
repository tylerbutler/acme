use acme::{ManifestError, ModuleManifest};

const CI_MANIFEST: &str = include_str!("../modules/ci/module.toml");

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
