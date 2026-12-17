use acme::FactoryConfig;
use acme::render::{build_render_plan, render_to_directory_with_compiled_inputs};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("../factory/factory.toml");
static NEXT: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-portability-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn base_document() -> toml::Value {
    let mut doc: toml::Value = toml::from_str(FACTORY).unwrap();
    doc["acme"]["toolchain"]["acme"]["bootstrap"] = false.into();
    doc["acme"]["toolchain"]["acme"]["target_version"] = env!("CARGO_PKG_VERSION").into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    doc["acme"]["modules"]["build_cloud"]["enabled"] = false.into();
    doc["acme"]["modules"]["spec"]["needs"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["merge"]["needs"] = Vec::<String>::new().into();
    doc
}

fn insert_key(table: &mut toml::Value, key: &str, value: impl Into<toml::Value>) {
    table
        .as_table_mut()
        .expect("expected TOML table")
        .insert(key.to_owned(), value.into());
}

#[test]
fn slice_a_independent_labels_and_issue_forms_without_intake_or_cargo_inputs() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam"].into();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "existing");
    doc["acme"]["modules"]["ci"]["commands"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    insert_key(
        &mut doc["acme"]["modules"],
        "labels",
        toml::Value::Table(
            [("enabled".to_owned(), toml::Value::Boolean(true))]
                .into_iter()
                .collect(),
        ),
    );
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_forms",
        toml::Value::Table(
            [("enabled".to_owned(), toml::Value::Boolean(true))]
                .into_iter()
                .collect(),
        ),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    assert!(config.modules.labels_enabled());
    assert!(config.modules.issue_forms_enabled());

    let plan = build_render_plan(&config).unwrap();
    let paths: Vec<_> = plan.outputs.iter().map(|o| o.path).collect();
    assert!(paths.contains(&".github/labels.yml"), "{paths:?}");
    assert!(
        paths.contains(&".github/ISSUE_TEMPLATE/bug.yml"),
        "{paths:?}"
    );
    assert!(!paths.contains(&".github/workflows/ci.yml"), "{paths:?}");

    // Review Focus 1: render succeeds in an empty repo root with no Cargo.toml or gleam.toml.
    let empty_repo = TempDir::new("empty-repo");
    let dest = TempDir::new("dest");
    render_to_directory_with_compiled_inputs(&config, &empty_repo.0, &dest.0, None).unwrap();
    assert!(dest.0.join(".github/labels.yml").is_file());
    assert!(dest.0.join(".github/ISSUE_TEMPLATE/bug.yml").is_file());
}

#[test]
fn slice_a_rejects_disabling_labels_or_issue_forms_when_intake_enabled() {
    for module in ["labels", "issue_forms"] {
        let mut doc = base_document();
        doc["acme"]["modules"]["intake"]["enabled"] = true.into();
        insert_key(
            &mut doc["acme"]["modules"],
            module,
            toml::Value::Table(
                [("enabled".to_owned(), toml::Value::Boolean(false))]
                    .into_iter()
                    .collect(),
            ),
        );
        let error = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap())
            .expect_err("intake requires labels and issue_forms")
            .to_string();
        assert!(error.contains(module) || error.contains("intake"), "{error}");
    }
}

#[test]
fn slice_a_accepts_multi_language_gleam_and_rust_metadata() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam", "rust"].into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "existing");
    doc["acme"]["modules"]["ci"]["commands"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let plan = build_render_plan(&config).unwrap();
    assert!(plan.modules.iter().any(|m| m.name == "ruleset"));
}
