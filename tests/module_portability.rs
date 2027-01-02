use acme::FactoryConfig;
use acme::render::{
    build_agent_source_plan, build_render_plan, render_to_directory_with_compiled_inputs,
    sync_repository_with_compiled_inputs,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/compiled_fixture.rs"]
mod compiled_fixture;
#[path = "support/config_document.rs"]
mod config_document;
#[path = "support/native_project.rs"]
mod native_project;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");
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
    doc["acme"].as_table_mut().unwrap().remove("github");
    doc["acme"]["modules"]
        .as_table_mut()
        .unwrap()
        .remove("issue_forms");
    doc["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    doc["acme"]["modules"]["build_cloud"]["enabled"] = false.into();
    doc
}

fn insert_key(table: &mut toml::Value, key: &str, value: impl Into<toml::Value>) {
    table
        .as_table_mut()
        .expect("expected TOML table")
        .insert(key.to_owned(), value.into());
}

#[test]
fn retired_labels_selection_requires_explicit_migration() {
    let mut doc = base_document();
    insert_key(
        &mut doc["acme"]["modules"],
        "labels",
        toml::from_str::<toml::Value>("enabled = true").unwrap(),
    );
    let error = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("labels") && error.contains("remove"),
        "{error}"
    );
}

#[test]
fn forms_render_without_intake_or_implicit_chooser_policy() {
    let mut doc = base_document();
    for module in ["ci", "merge"] {
        doc["acme"]["modules"][module]["enabled"] = false.into();
    }
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_forms",
        toml::from_str::<toml::Value>("enabled = true").unwrap(),
    );
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let root = TempDir::new("forms-only-root");
    let dest = TempDir::new("forms-only-output");
    render_to_directory_with_compiled_inputs(&config, &root.0, &dest.0, None).unwrap();
    assert!(dest.0.join(".github/ISSUE_TEMPLATE/tracking.yml").is_file());
    assert!(!dest.0.join(".github/ISSUE_TEMPLATE/config.yml").exists());
    let form = fs::read_to_string(dest.0.join(".github/ISSUE_TEMPLATE/spec-request.yml")).unwrap();
    assert!(form.contains("labels: [task, documentation]\n"));
    assert!(form.contains("value: \"Task type: spec-authoring\"\n"));
    let labels: serde_json::Value =
        serde_json::from_slice(&fs::read(dest.0.join(".github/labels.yml")).unwrap()).unwrap();
    assert_eq!(
        labels
            .as_array()
            .unwrap()
            .iter()
            .map(|label| label["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "bug",
            "documentation",
            "idea",
            "needs-spec",
            "task",
            "tracking"
        ]
    );
}

#[test]
fn chooser_policy_belongs_to_enabled_issue_forms() {
    for blank_issues_enabled in [false, true] {
        let mut doc = base_document();
        for module in ["ci", "merge"] {
            doc["acme"]["modules"][module]["enabled"] = false.into();
        }
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_forms",
            toml::from_str::<toml::Value>(&format!(
                "enabled = true\nblank_issues_enabled = {blank_issues_enabled}"
            ))
            .unwrap(),
        );
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let root = TempDir::new("chooser-only-root");
        let dest = TempDir::new("chooser-only-output");
        render_to_directory_with_compiled_inputs(&config, &root.0, &dest.0, None).unwrap();
        assert_eq!(
            fs::read_to_string(dest.0.join(".github/ISSUE_TEMPLATE/config.yml")).unwrap(),
            format!("blank_issues_enabled: {blank_issues_enabled}\n")
        );
        assert!(dest.0.join(".github/ISSUE_TEMPLATE/bug.yml").exists());
        assert!(dest.0.join(".github/labels.yml").exists());
    }
}

#[test]
fn intake_sources_do_not_require_forms() {
    let mut doc = base_document();
    for module in ["ci", "merge"] {
        doc["acme"]["modules"][module]["enabled"] = false.into();
    }
    doc["acme"]["modules"]["intake"]["enabled"] = true.into();
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_forms",
        toml::from_str::<toml::Value>("enabled = false").unwrap(),
    );
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let root = TempDir::new("intake-without-forms");
    fs::write(root.0.join("AGENTS.md"), "Human-authored instructions.\n").unwrap();
    let plan = acme::render::build_agent_source_plan(&config, &root.0).unwrap();
    assert!(
        plan.outputs
            .iter()
            .any(|output| output.path == ".github/workflows/intake.md")
    );
    let rendered = build_render_plan(&config).unwrap();
    assert!(
        rendered
            .outputs
            .iter()
            .all(|output| !output.path.starts_with(".github/ISSUE_TEMPLATE/"))
    );
}

#[test]
fn retired_release_label_override_is_rejected() {
    let input = include_str!("fixtures/factory-cargo-dist.toml").replace(
        "implementation = \"cargo_dist\"",
        "implementation = \"cargo_dist\"\nrelease_label = \"bug\"",
    );
    assert!(FactoryConfig::from_toml(&input).is_err());
}

#[test]
fn spec_issues_is_opt_in_and_owns_only_its_files() {
    use acme::render::sync_repository;

    let mut doc: toml::Value =
        toml::from_str(include_str!("fixtures/factory-spec-issues-only.toml")).unwrap();
    doc["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    doc["acme"]["modules"]
        .as_table_mut()
        .unwrap()
        .remove("spec_issues");
    let parse =
        |doc: &toml::Value| FactoryConfig::from_toml(&toml::to_string(doc).unwrap()).unwrap();
    let set = |doc: &mut toml::Value, enabled: bool| {
        insert_key(
            &mut doc["acme"]["modules"],
            "spec_issues",
            toml::Value::Table(std::iter::once(("enabled".to_owned(), enabled.into())).collect()),
        );
    };
    let omitted = parse(&doc);
    set(&mut doc, false);
    assert_eq!(
        build_render_plan(&omitted).unwrap(),
        build_render_plan(&parse(&doc)).unwrap()
    );

    for repository in ["example/first", "other/second"] {
        doc["acme"]["repository"] = repository.into();
        set(&mut doc, true);
        let config = parse(&doc);
        let plan = build_render_plan(&config).unwrap();
        let paths = plan
            .outputs
            .iter()
            .map(|output| output.path)
            .collect::<Vec<_>>();
        assert_eq!(
            paths,
            [
                ".github/acme/spec-issues.py",
                ".github/labels.yml",
                ".github/workflows/acme-spec-issues.yml",
            ]
        );
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_forms",
            toml::from_str::<toml::Value>("enabled = true").unwrap(),
        );
        let combined = build_render_plan(&parse(&doc)).unwrap();
        for output in &plan.outputs {
            if output.path != ".github/labels.yml" {
                assert!(combined.outputs.contains(output));
            }
        }
        doc["acme"]["modules"]
            .as_table_mut()
            .unwrap()
            .remove("issue_forms");

        let root = TempDir::new("spec-issues");
        sync_repository(&config, &root.0, false).unwrap();
        assert!(sync_repository(&config, &root.0, true).unwrap().is_clean());
        let workflow = root.0.join(".github/workflows/acme-spec-issues.yml");
        let helper = root.0.join(".github/acme/spec-issues.py");
        let yaml = fs::read_to_string(&workflow).unwrap();
        insta::assert_snapshot!(
            format!("spec_issues_{}", repository.replace('/', "_")),
            yaml
        );
        assert!(yaml.contains(&format!("ACME_REPOSITORY: '{repository}'")));
        assert!(yaml.contains(&format!("github.repository == '{repository}'")));
        assert!(!yaml.contains("@@") && !yaml.contains("tylerbutler"));
        let labels: serde_json::Value =
            serde_json::from_slice(&fs::read(root.0.join(".github/labels.yml")).unwrap()).unwrap();
        assert_eq!(
            labels
                .as_array()
                .unwrap()
                .iter()
                .map(|label| label["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["documentation", "needs-spec", "task"]
        );
        assert!(yaml.contains("--comment-on-skip false"));

        let approved = fs::read(&helper).unwrap();
        fs::write(&helper, "edited").unwrap();
        assert!(sync_repository(&config, &root.0, false).is_err());
        assert_eq!(fs::read_to_string(&helper).unwrap(), "edited");
        fs::write(&helper, approved).unwrap();

        fs::write(root.0.join(".github/acme/unrelated"), "keep").unwrap();
        set(&mut doc, false);
        sync_repository(&parse(&doc), &root.0, false).unwrap();
        assert!(!workflow.exists() && !helper.exists());
        assert!(!root.0.join(".github/labels.yml").exists());
        assert!(root.0.join(".github/acme/unrelated").exists());
    }
}

#[test]
fn authoring_modules_render_matching_documentation_labels_alone_and_together() {
    let mut documentation = None;
    for (forms, specs) in [(true, false), (false, true), (true, true)] {
        let mut doc = base_document();
        for module in ["ci", "merge"] {
            doc["acme"]["modules"][module]["enabled"] = false.into();
        }
        for (module, enabled) in [("issue_forms", forms), ("spec_issues", specs)] {
            insert_key(
                &mut doc["acme"]["modules"],
                module,
                toml::from_str::<toml::Value>(&format!("enabled = {enabled}")).unwrap(),
            );
        }
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let root = TempDir::new("authoring-root");
        let dest = TempDir::new("authoring-output");
        render_to_directory_with_compiled_inputs(&config, &root.0, &dest.0, None).unwrap();
        let labels: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dest.0.join(".github/labels.yml")).unwrap()).unwrap();
        let matches = labels
            .iter()
            .filter(|label| label["name"] == "documentation")
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1);
        if let Some(expected) = &documentation {
            assert_eq!(matches[0], expected);
        } else {
            documentation = Some(matches[0].clone());
        }
        if forms {
            let form =
                fs::read_to_string(dest.0.join(".github/ISSUE_TEMPLATE/spec-request.yml")).unwrap();
            assert!(form.contains("labels: [task, documentation]\n"));
            assert!(form.contains("value: \"Task type: spec-authoring\"\n"));
        }
    }
}

#[test]
fn spec_issues_renders_enabled_skip_comments() {
    let input = include_str!("fixtures/factory-spec-issues-only.toml")
        .replace("enabled = true", "enabled = true\ncomment_on_skip = true");
    let mut config = FactoryConfig::from_toml(&input).unwrap();
    config.version = env!("CARGO_PKG_VERSION").parse().unwrap();
    let root = TempDir::new("spec-issues-comments");
    acme::render::sync_repository(&config, &root.0, false).unwrap();
    assert!(
        fs::read_to_string(root.0.join(".github/workflows/acme-spec-issues.yml"))
            .unwrap()
            .contains("--comment-on-skip true")
    );
}

#[test]
fn next_build_is_opt_in_and_rejects_missing_dependencies() {
    let (base, enabled_doc) = next_build_documents();
    let parse =
        |doc: &toml::Value| FactoryConfig::from_toml(&toml::to_string(doc).unwrap()).unwrap();

    let omitted = parse(&base);
    let mut disabled_doc = base;
    insert_key(
        &mut disabled_doc["acme"]["modules"],
        "next_build",
        toml::from_str::<toml::Value>("enabled = false").unwrap(),
    );
    let disabled = parse(&disabled_doc);
    assert_eq!(
        build_render_plan(&omitted).unwrap(),
        build_render_plan(&disabled).unwrap()
    );

    let invalid_dependencies = {
        let mut doc = enabled_doc.clone();
        doc["acme"]["modules"]["spec_issues"]["enabled"] = false.into();
        build_render_plan(&parse(&doc)).unwrap_err().to_string()
    };
    assert!(
        invalid_dependencies.contains("spec-issues"),
        "{invalid_dependencies}"
    );
    let invalid = parse(&{
        let mut doc = enabled_doc;
        doc["acme"]["modules"]["spec_issues"]["enabled"] = false.into();
        doc
    });
    let root = TempDir::new("next-build-invalid-root");
    native_project::rust_cli(&root.0);
    fs::write(root.0.join("AGENTS.md"), "Project instructions.\n").unwrap();
    fs::write(
        root.0.join("commit-types.json"),
        include_str!("../commit-types.json"),
    )
    .unwrap();
    let destination = root.0.join("render-output");
    assert!(
        render_to_directory_with_compiled_inputs(&invalid, &root.0, &destination, None).is_err()
    );
    assert!(!destination.exists());
}

#[test]
fn next_build_composes_and_owns_only_its_files() {
    let (base, enabled_doc) = next_build_documents();
    for repository in ["example/first", "other/second"] {
        assert_next_build_repository(repository, &base, &enabled_doc);
    }
}

fn next_build_documents() -> (toml::Value, toml::Value) {
    let mut base = base_document();
    for module in ["merge", "toolchain"] {
        base["acme"]["modules"][module]["enabled"] = false.into();
    }
    base["acme"]["modules"]["build_cloud"]["enabled"] = true.into();
    insert_key(
        &mut base["acme"]["modules"],
        "spec_issues",
        toml::from_str::<toml::Value>("enabled = true").unwrap(),
    );
    let mut enabled_doc = base.clone();
    insert_key(
        &mut enabled_doc["acme"]["modules"],
        "next_build",
        toml::from_str::<toml::Value>("enabled = true\nmax_active_builds = 2").unwrap(),
    );
    (base, enabled_doc)
}

fn assert_next_build_repository(repository: &str, base: &toml::Value, enabled_doc: &toml::Value) {
    let parse =
        |doc: &toml::Value| FactoryConfig::from_toml(&toml::to_string(doc).unwrap()).unwrap();
    let mut enabled_doc = enabled_doc.clone();
    enabled_doc["acme"]["repository"] = repository.into();
    let enabled = parse(&enabled_doc);
    let plan = build_render_plan(&enabled).unwrap();
    let next_outputs = plan
        .outputs
        .iter()
        .filter(|output| output.module == "next_build")
        .map(|output| output.path)
        .collect::<Vec<_>>();
    assert_eq!(
        next_outputs,
        [
            ".github/acme/next-build.py",
            ".github/workflows/acme-next-build.yml"
        ]
    );

    let root = TempDir::new("next-build-root");
    native_project::rust_cli(&root.0);
    fs::write(root.0.join("AGENTS.md"), "Project instructions.\n").unwrap();
    fs::write(
        root.0.join("commit-types.json"),
        include_str!("../commit-types.json"),
    )
    .unwrap();
    let fixture = compiled_fixture::ReviewFixture::new();
    fs::write(
        root.0.join("approved.toml"),
        toml::to_string(&enabled_doc).unwrap(),
    )
    .unwrap();
    let review = fixture
        .refresh(&root.0, std::path::Path::new("approved.toml"))
        .unwrap();
    sync_repository_with_compiled_inputs(&enabled, &root.0, false, Some(&review)).unwrap();
    let enabled_files = snapshot_rendered_repository(&root.0);
    let workflow =
        String::from_utf8(enabled_files[".github/workflows/acme-next-build.yml"].clone()).unwrap();
    assert!(!workflow.contains("max_active_builds"));
    assert!(workflow.contains("MAX_ACTIVE_BUILDS: 2"), "{workflow}");
    assert!(
        workflow.contains("BUILDER_MODEL: \"gpt-6.1-sol\""),
        "{workflow}"
    );
    assert!(
        workflow.contains("ASSIGNMENT_TOKEN: ${{ secrets.GH_PAT }}"),
        "{workflow}"
    );
    assert_eq!(workflow.matches("secrets.GH_PAT").count(), 1);
    let script_step = workflow
        .split("      - name: Evaluate and start authorized builds")
        .nth(1)
        .unwrap()
        .split("\n      - ")
        .next()
        .unwrap();
    assert!(
        script_step.contains("ASSIGNMENT_TOKEN: ${{ secrets.GH_PAT }}"),
        "assignment secret must only reach the script step: {workflow}"
    );

    let mut disabled_doc = base.clone();
    disabled_doc["acme"]["repository"] = repository.into();
    insert_key(
        &mut disabled_doc["acme"]["modules"],
        "next_build",
        toml::from_str::<toml::Value>("enabled = false").unwrap(),
    );
    let disabled = parse(&disabled_doc);
    fs::write(
        root.0.join("approved.toml"),
        toml::to_string(&disabled_doc).unwrap(),
    )
    .unwrap();
    let review = fixture
        .refresh(&root.0, std::path::Path::new("approved.toml"))
        .unwrap();
    sync_repository_with_compiled_inputs(&disabled, &root.0, false, Some(&review)).unwrap();
    let disabled_files = snapshot_rendered_repository(&root.0);
    for (path, contents) in &disabled_files {
        assert_eq!(enabled_files.get(path), Some(contents), "{path}");
    }
    assert_eq!(
        enabled_files
            .keys()
            .filter(|path| !disabled_files.contains_key(*path))
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            ".github/acme/next-build.py",
            ".github/workflows/acme-next-build.yml"
        ]
    );
}

fn snapshot_rendered_repository(root: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    let mut result = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                if !matches!(
                    relative.as_str(),
                    "factory/managed-files.json"
                        | "approved.toml"
                        | "AGENTS.md"
                        | "commit-types.json"
                        | "Cargo.toml"
                        | "Cargo.lock"
                        | "rust-toolchain.toml"
                        | "src/main.rs"
                ) {
                    result.insert(relative, fs::read(path).unwrap());
                }
            }
        }
    }
    result
}

#[test]
fn issue_management_is_opt_in_and_scoped_to_each_repository() {
    let mut doc = base_document();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    let parse =
        |doc: &toml::Value| FactoryConfig::from_toml(&toml::to_string(doc).unwrap()).unwrap();
    let omitted = parse(&doc);
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_management",
        toml::from_str::<toml::Value>("enabled = false").unwrap(),
    );
    let disabled = parse(&doc);
    assert!(
        serde_json::to_value(&omitted).unwrap()["modules"]
            .get("issue_management")
            .is_none()
    );
    assert_eq!(
        serde_json::to_value(&disabled).unwrap()["modules"]["issue_management"]["enabled"],
        false
    );
    assert_eq!(
        build_render_plan(&omitted).unwrap(),
        build_render_plan(&disabled).unwrap()
    );

    for (repository, report) in [("example/first", 42), ("other/second", 12)] {
        doc["acme"]["repository"] = repository.into();
        doc["acme"]["modules"]["issue_management"] = toml::from_str(&format!(
            "enabled = true\nreport_issue = {report}\nschedule = {{ day = 2, hour = 6, minute = 15 }}\n"
        )).unwrap();
        let config = parse(&doc);
        let root = TempDir::new("issue-management");
        let fixture = compiled_fixture::ReviewFixture::new();
        let review = issue_review(&fixture, &doc, &root);
        sync_repository_with_compiled_inputs(&config, &root.0, false, Some(&review)).unwrap();
        assert!(
            sync_repository_with_compiled_inputs(&config, &root.0, true, Some(&review))
                .unwrap()
                .is_clean()
        );
        let tools = root.0.join(".github/acme");
        let workflow = root.0.join(".github/workflows/issue-management.md");
        let lock = root.0.join(".github/workflows/issue-management.lock.yml");
        let source = fs::read_to_string(&workflow).unwrap();
        assert!(source.contains("  schedule:\n    - cron: '15 6 * * 2'\n"));
        assert!(source.contains(&format!("if: github.repository == '{repository}' && ")));
        assert!(!source.contains("tylerbutler/acme") && !source.contains("example/repository"));
        assert!(lock.is_file());
        let local = serde_json::from_slice::<serde_json::Value>(
            &fs::read(tools.join("issue_management/settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(local["repository"], repository);
        assert_eq!(local["report_issue"], report);
        assert!(local.get("coverage").is_none());
        fs::write(tools.join("unrelated"), "keep").unwrap();
        doc["acme"]["modules"]["issue_management"]["enabled"] = false.into();
        sync_repository_with_compiled_inputs(&parse(&doc), &root.0, false, None).unwrap();
        assert!(!workflow.exists() && !lock.exists());
        assert!(!tools.join("issue_management/executor.py").exists());
        assert!(tools.join("unrelated").exists());
        assert!(!root.0.join(".github/labels.yml").exists());
    }
}

fn issue_document(fields: &str) -> toml::Value {
    let mut doc = base_document();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_management",
        toml::from_str::<toml::Value>(&format!("enabled = true\nreport_issue = 42\n{fields}"))
            .unwrap(),
    );
    doc
}

fn issue_review(
    fixture: &compiled_fixture::ReviewFixture,
    doc: &toml::Value,
    root: &TempDir,
) -> PathBuf {
    fs::write(root.0.join("AGENTS.md"), "Project instructions.\n").unwrap();
    fs::write(root.0.join("approved.toml"), toml::to_string(doc).unwrap()).unwrap();
    fixture
        .refresh(&root.0, std::path::Path::new("approved.toml"))
        .unwrap()
}

/// Return the rendered gh-aw source of the workflow.
fn issue_source(fields: &str) -> String {
    let config =
        FactoryConfig::from_toml(&toml::to_string(&issue_document(fields)).unwrap()).unwrap();
    let root = TempDir::new("issue-management-source");
    fs::write(root.0.join("AGENTS.md"), "Project instructions.\n").unwrap();
    let plan = build_agent_source_plan(&config, &root.0).unwrap();
    let output = plan
        .outputs
        .into_iter()
        .find(|output| output.path == ".github/workflows/issue-management.md")
        .unwrap();
    String::from_utf8(output.contents).unwrap()
}

#[test]
fn issue_management_needs_reviewed_compiled_inputs() {
    let doc = issue_document("");
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let root = TempDir::new("issue-management-uncompiled");
    fs::write(root.0.join("AGENTS.md"), "Project instructions.\n").unwrap();
    let error = sync_repository_with_compiled_inputs(&config, &root.0, false, None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("compile"), "{error}");
    assert!(!root.0.join(".github").exists());
}

#[test]
fn issue_management_removes_only_an_unmodified_previous_workflow() {
    const PREVIOUS: &str = ".github/workflows/issue-management.yml";
    const RECORD: &str = "factory/managed-files.json";
    for modified in [false, true] {
        let doc = issue_document("");
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let root = TempDir::new("issue-management-upgrade");
        let fixture = compiled_fixture::ReviewFixture::new();
        let review = issue_review(&fixture, &doc, &root);
        sync_repository_with_compiled_inputs(&config, &root.0, false, Some(&review)).unwrap();

        // Restore the record and the file that an earlier version installed.
        fs::write(root.0.join(PREVIOUS), "name: previous\n").unwrap();
        let mut record: serde_json::Value =
            serde_json::from_slice(&fs::read(root.0.join(RECORD)).unwrap()).unwrap();
        let entries = record["entries"].as_array_mut().unwrap();
        entries.push(serde_json::json!({
            "module": "issue-management",
            "path": PREVIOUS,
            "sha256": "24b17cfa1650ecfdc25df67101cb61f9c82e6df602cab0c6979e13837fbf7043",
        }));
        entries.sort_by_key(|entry| {
            (
                entry["module"].as_str().unwrap().to_owned(),
                entry["path"].as_str().unwrap().to_owned(),
            )
        });
        fs::write(
            root.0.join(RECORD),
            format!("{}\n", serde_json::to_string_pretty(&record).unwrap()),
        )
        .unwrap();
        if modified {
            fs::write(root.0.join(PREVIOUS), "name: edited by a person\n").unwrap();
        }

        let result = sync_repository_with_compiled_inputs(&config, &root.0, false, Some(&review));
        assert_eq!(result.is_err(), modified, "{result:?}");
        assert_eq!(root.0.join(PREVIOUS).exists(), modified);
    }
}

#[test]
fn issue_management_needs_no_repository_variables() {
    for (schedule, has_cron) in [
        ("", false),
        ("schedule = { day = 2, hour = 6, minute = 15 }\n", true),
    ] {
        let source = issue_source(schedule);
        assert!(!source.contains("vars."), "{source}");
        assert_eq!(source.contains("cron:"), has_cron, "{source}");
        // A manual run writes only if the caller selects apply. A scheduled run writes.
        assert!(
            source.contains("  APPLY: ${{ inputs.apply || github.event_name == 'schedule' }}\n")
        );
        assert!(source.contains(
            "    needs: [capture, agent, detection, check]\n    if: inputs.apply || github.event_name == 'schedule'\n"
        ));
    }
}

#[test]
fn issue_management_lock_gives_issue_writes_only_to_apply_and_activation() {
    let lock: serde_json::Value = serde_yaml_ng::from_str(include_str!(
        "fixtures/source-v2/.github/workflows/issue-management.lock.yml"
    ))
    .unwrap();
    assert_eq!(lock["permissions"], serde_json::json!({}));
    let jobs = lock["jobs"].as_object().unwrap();
    let writers = jobs
        .iter()
        .filter(|(_, job)| {
            job["permissions"].is_string() || job["permissions"]["issues"] == "write"
        })
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(writers, ["activation", "apply"]);
    assert_eq!(
        jobs["agent"]["permissions"],
        serde_json::json!({"contents": "read"})
    );

    // The activation job runs before the model. It has no step that writes to an issue.
    assert_eq!(jobs["activation"]["needs"], "pre_activation");
    let activation = jobs["activation"].to_string();
    for writer in [
        "add_reaction",
        "add_workflow_run_comment",
        "create_issue",
        "createComment",
        "issues.create",
    ] {
        assert!(!activation.contains(writer), "{writer}");
    }

    // A preview does not start the apply job. The other jobs must succeed first.
    let condition = jobs["apply"]["if"].as_str().unwrap();
    assert!(condition.contains("(inputs.apply || github.event_name == 'schedule')"));
    for job in ["check", "apply"] {
        let condition = jobs[job]["if"].as_str().unwrap();
        assert!(!condition.contains("always()") && !condition.contains("cancelled()"));
        assert!(condition.contains("needs.detection.outputs.detection_success == 'true'"));
    }
    let needs = |job: &str| {
        jobs[job]["needs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|need| need.as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(needs("check"), ["agent", "capture", "detection"]);
    assert_eq!(needs("apply"), ["agent", "capture", "check", "detection"]);
    for (name, job) in jobs {
        assert_eq!(
            job.to_string().contains("ACME_ISSUE_JOURNAL_KEY"),
            name == "apply",
            "{name}"
        );
    }

    // These limits keep other tools, networks and models from the agent.
    let agent = jobs["agent"].to_string();
    assert!(agent.contains("--available-tools=view,grep,glob,safeoutputs"));
    assert!(agent.contains("--exclude-env COPILOT_GITHUB_TOKEN"));
    assert!(
        agent.contains(r#"modelFallback\\\":{\\\"enabled\\\":false}"#),
        "{agent}"
    );
    assert!(agent.contains(r#"GH_AW_MAX_AI_CREDITS=\"5000\""#));
    assert!(
        jobs["detection"]
            .to_string()
            .contains(r#"MAX_AI_CREDITS=\"400\""#)
    );
}

#[test]
fn issue_management_coverage_table_must_be_deleted() {
    let mut doc = base_document();
    for (enabled, coverage) in [
        (true, "\n\"docs/specs/demo.md\" = 43"),
        (true, ""),
        (false, ""),
    ] {
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_management",
            toml::from_str::<toml::Value>(&format!(
                "enabled = {enabled}\nreport_issue = 42\n[coverage]{coverage}"
            ))
            .unwrap(),
        );
        let error = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("[acme.modules.issue_management.coverage]")
                && error.contains("delete that table"),
            "{error}"
        );
    }
}

#[test]
fn issue_management_gives_the_selected_secret_only_to_the_engine() {
    let default = issue_source("");
    let shared = issue_source("inference_token_secret = \"GH_PAT\"");
    for (source, secret) in [(&default, "ACME_ISSUE_COPILOT_TOKEN"), (&shared, "GH_PAT")] {
        let secrets = source
            .lines()
            .filter(|line| line.contains("secrets."))
            .map(str::trim)
            .collect::<Vec<_>>();
        assert_eq!(
            secrets,
            [
                format!("COPILOT_GITHUB_TOKEN: ${{{{ secrets.{secret} }}}}").as_str(),
                "ACME_ISSUE_JOURNAL_KEY: ${{ secrets.ACME_ISSUE_JOURNAL_KEY }}",
            ]
        );
    }
    assert_eq!(
        shared,
        default.replace("secrets.ACME_ISSUE_COPILOT_TOKEN", "secrets.GH_PAT")
    );
}

#[test]
fn issue_management_rejects_the_signing_key_as_the_inference_secret() {
    let mut doc = base_document();
    for secret in ["ACME_ISSUE_JOURNAL_KEY", "acme_issue_journal_key"] {
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_management",
            toml::from_str::<toml::Value>(&format!(
                "enabled = true\nreport_issue = 42\ninference_token_secret = \"{secret}\""
            ))
            .unwrap(),
        );
        let error = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("acme.modules.issue_management.inference_token_secret")
                && error.contains("signing key"),
            "{error}"
        );
    }
}

#[test]
fn issue_management_rejects_unsafe_bindings_and_missing_providers() {
    let mut doc = base_document();
    let parse = |doc: &toml::Value| FactoryConfig::from_toml(&toml::to_string(doc).unwrap());
    for fields in [
        "",
        "report_issue = 0",
        "report_issue = 1\nschedule = {day=7,hour=0,minute=0}",
    ] {
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_management",
            toml::from_str::<toml::Value>(&format!("enabled = true\n{fields}")).unwrap(),
        );
        assert!(parse(&doc).is_err(), "{fields}");
    }
    doc["acme"]["modules"]["issue_management"] =
        toml::from_str("enabled = true\nreport_issue = 9").unwrap();
    let mut config = parse(&doc).unwrap();
    config.repository = "../other".into();
    assert!(build_render_plan(&config).is_err());
    assert!(build_render_plan(&parse(&doc).unwrap()).is_ok());
}

#[test]
fn independent_issue_forms_without_intake_or_cargo_inputs() {
    let mut doc = base_document();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_forms",
        toml::Value::Table(
            std::iter::once(("enabled".to_owned(), toml::Value::Boolean(true))).collect(),
        ),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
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
fn omitted_forms_do_not_follow_intake_enablement() {
    for enabled in [false, true] {
        let mut doc = base_document();
        doc["acme"]["modules"]["intake"]["enabled"] = enabled.into();
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let plan = build_render_plan(&config).unwrap();
        assert!(
            plan.outputs
                .iter()
                .all(|output| !output.path.starts_with(".github/ISSUE_TEMPLATE/"))
        );
    }
}

#[test]
fn form_references_must_have_label_declarations() {
    let mut doc = base_document();
    for module in ["ci", "merge"] {
        doc["acme"]["modules"][module]["enabled"] = false.into();
    }
    insert_key(
        &mut doc["acme"]["modules"],
        "issue_forms",
        toml::from_str::<toml::Value>("enabled = true").unwrap(),
    );
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let mut modules = acme::builtin_modules().to_vec();
    modules
        .iter_mut()
        .find(|module| module.manifest().unwrap().name == "issue-forms")
        .unwrap()
        .manifest_toml = "name = 'issue-forms'\nneeds = []\nprovides = ['issue-forms']\ngate = 'enabled-issue-forms'";
    let error = acme::render::build_render_plan_with_catalog(&config, &modules)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("form") && error.contains("undeclared label"),
        "{error}"
    );
}

#[test]
fn existing_ci_accepts_explicit_contexts_without_language_metadata() {
    let mut doc = base_document();
    config_document::existing(
        &mut doc["acme"]["modules"]["ci"],
        vec!["Authored / test"].into(),
    );
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let plan = build_render_plan(&config).unwrap();
    assert!(plan.modules.iter().any(|m| m.name == "ruleset"));
}

#[test]
fn slice_b_rust_ci_supports_msrv_and_project_checks() {
    let mut doc = base_document();
    insert_key(&mut doc["acme"]["modules"]["ci"], "implementation", "rust");
    insert_key(
        &mut doc["acme"]["modules"]["ci"],
        "rust",
        toml::from_str::<toml::Value>("msrv = '1.88'").unwrap(),
    );
    insert_key(
        &mut doc["acme"]["modules"]["ci"],
        "project_checks",
        toml::Value::Array(vec![toml::Value::Table(
            [
                ("name".to_owned(), toml::Value::String("Semver".to_owned())),
                (
                    "command".to_owned(),
                    toml::Value::String("just check-semver".to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        )]),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("rust-msrv-repo");
    native_project::rust_cli(&repo.0);
    let dest = TempDir::new("rust-msrv-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();

    let ci = fs::read_to_string(dest.0.join(".github/workflows/ci.yml")).unwrap();
    assert!(ci.contains("name: MSRV"), "{ci}");
    assert!(ci.contains("toolchain: \"1.88\""), "{ci}");
    assert!(ci.contains("merge_group:"), "{ci}");
    assert!(ci.contains("if: always()"), "{ci}");
    assert!(ci.contains("RESULT_RUST: ${{ needs.rust.result }}"), "{ci}");
    assert!(ci.contains("RESULT_MSRV: ${{ needs.msrv.result }}"), "{ci}");
    assert!(ci.contains("cargo check --locked --all-targets"), "{ci}");
    assert!(ci.contains("just check-semver"), "{ci}");
    assert!(ci.contains("needs: [rust, msrv]"), "{ci}");
    assert!(
        dest.0
            .join(".github/actions/setup-rust/action.yml")
            .is_file()
    );
}

#[test]
fn slice_c_gleam_ci_renders_separate_otp_and_node_matrices_non_cartesian() {
    // Review Focus 2: tty's 3 OTP and 5 Node versions must be separate jobs (8 cells, not 15).
    let mut doc = base_document();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "generated");
    insert_key(&mut doc["acme"]["modules"]["ci"], "implementation", "gleam");
    config_document::steps(
        &mut doc["acme"]["modules"]["ci"],
        &[
            ("Format", "gleam format --check src test"),
            ("Check", "gleam check"),
        ],
    );
    insert_key(
        &mut doc["acme"]["modules"]["ci"],
        "gleam",
        toml::Value::Table(
            [
                (
                    "erlang_versions".to_owned(),
                    toml::Value::Array(
                        ["26", "27", "28"]
                            .into_iter()
                            .map(|v| toml::Value::String(v.to_owned()))
                            .collect(),
                    ),
                ),
                (
                    "node_versions".to_owned(),
                    toml::Value::Array(
                        ["20", "22", "24", "20.0.0", "20.15.0"]
                            .into_iter()
                            .map(|v| toml::Value::String(v.to_owned()))
                            .collect(),
                    ),
                ),
            ]
            .into_iter()
            .collect(),
        ),
    );
    insert_key(
        &mut doc["acme"]["modules"]["ci"],
        "project_checks",
        toml::Value::Array(vec![toml::Value::Table(
            [
                (
                    "name".to_owned(),
                    toml::Value::String("Erlang PTY tests".to_owned()),
                ),
                (
                    "command".to_owned(),
                    toml::Value::String("python3 scripts/test-erlang-tty.py".to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        )]),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("tty-repo");
    // Missing gleam.toml must fail before creating destination.
    let missing_dest = repo.0.join("out-missing");
    assert!(
        render_to_directory_with_compiled_inputs(&config, &repo.0, &missing_dest, None).is_err()
    );
    assert!(!missing_dest.exists());

    fs::write(
        repo.0.join("gleam.toml"),
        "name = \"tty\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    let dest = TempDir::new("tty-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();

    assert!(
        !dest
            .0
            .join(".github/actions/setup-rust/action.yml")
            .exists()
    );
    let ci = fs::read_to_string(dest.0.join(".github/workflows/ci.yml")).unwrap();
    assert!(ci.contains("otp: [\"26\", \"27\", \"28\"]"), "{ci}");
    assert!(
        ci.contains("node: [\"20\", \"22\", \"24\", \"20.0.0\", \"20.15.0\"]"),
        "{ci}"
    );
    assert!(ci.contains("  erlang:\n"), "{ci}");
    assert!(ci.contains("  javascript:\n"), "{ci}");
    assert!(ci.contains("python3 scripts/test-erlang-tty.py"), "{ci}");
    assert!(ci.contains("needs: [checks, erlang, javascript]"), "{ci}");
}

#[test]
fn slice_c_trellis_workspace_and_slate_reusable_workflow_ci() {
    // Lattice: trellis_workspace
    let mut lattice = base_document();
    insert_key(
        &mut lattice["acme"]["modules"]["ci"],
        "management",
        "generated",
    );
    insert_key(
        &mut lattice["acme"]["modules"]["ci"],
        "implementation",
        "trellis_workspace",
    );
    insert_key(
        &mut lattice["acme"]["modules"]["ci"],
        "trellis_workspace",
        toml::toml! {
            erlang_versions = ["28"]
            node_versions = ["24"]
        },
    );
    config_document::steps(
        &mut lattice["acme"]["modules"]["ci"],
        &[("Format", "trellis run -- gleam format --check src test")],
    );
    let lattice_config = FactoryConfig::from_toml(&toml::to_string(&lattice).unwrap()).unwrap();

    let lattice_repo = TempDir::new("lattice-repo");
    fs::write(
        lattice_repo.0.join("gleam.toml"),
        "[tools.trellis]\npackages = [\"packages/*\"]\n",
    )
    .unwrap();
    fs::write(
        lattice_repo.0.join(".mise.toml"),
        "[tools]\ntrellis = \"0.4.0\"\n",
    )
    .unwrap();
    let lattice_dest = TempDir::new("lattice-dest");
    render_to_directory_with_compiled_inputs(
        &lattice_config,
        &lattice_repo.0,
        &lattice_dest.0,
        None,
    )
    .unwrap();
    let lattice_ci = fs::read_to_string(lattice_dest.0.join(".github/workflows/ci.yml")).unwrap();
    assert!(lattice_ci.contains("jdx/mise-action@"), "{lattice_ci}");
    assert!(
        lattice_ci.contains("trellis run -- gleam format --check src test"),
        "{lattice_ci}"
    );
    for target in ["erlang", "javascript"] {
        let job = lattice_ci
            .split("\n\n")
            .find(|job| job.starts_with(&format!("  {target}:\n")))
            .unwrap();
        let command = format!("run: trellis run test --target {target}");
        assert!(job.lines().any(|line| line.trim() == command), "{job}");
    }

    // Slate: mixed gleam + rust with local reusable workflow call
    let mut slate = base_document();
    insert_key(
        &mut slate["acme"]["modules"]["ci"],
        "management",
        "generated",
    );
    insert_key(
        &mut slate["acme"]["modules"]["ci"],
        "implementation",
        "gleam",
    );
    config_document::steps(
        &mut slate["acme"]["modules"]["ci"],
        &[("Check", "gleam check")],
    );
    insert_key(
        &mut slate["acme"]["modules"]["ci"],
        "workflows",
        toml::Value::Array(vec![toml::Value::Table(
            [
                (
                    "name".to_owned(),
                    toml::Value::String("Native Qualification".to_owned()),
                ),
                (
                    "path".to_owned(),
                    toml::Value::String("./.github/workflows/native-qualify.yml".to_owned()),
                ),
                (
                    "ref_input".to_owned(),
                    toml::Value::String("commit_sha".to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        )]),
    );
    let slate_config = FactoryConfig::from_toml(&toml::to_string(&slate).unwrap()).unwrap();
    let slate_repo = TempDir::new("slate-repo");
    fs::write(
        slate_repo.0.join("gleam.toml"),
        "name = \"slate\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    let slate_dest = TempDir::new("slate-dest");
    render_to_directory_with_compiled_inputs(&slate_config, &slate_repo.0, &slate_dest.0, None)
        .unwrap();
    let slate_ci = fs::read_to_string(slate_dest.0.join(".github/workflows/ci.yml")).unwrap();
    assert!(
        slate_ci.contains("uses: ./.github/workflows/native-qualify.yml"),
        "{slate_ci}"
    );
    assert!(
        slate_ci.contains("commit_sha: ${{ github.sha }}"),
        "{slate_ci}"
    );
    assert!(!slate_ci.contains("secrets: inherit"), "{slate_ci}");
}

#[test]
fn slice_bc_rejects_unsafe_msrv_workflow_paths_and_expressions() {
    let mut bad_msrv = base_document();
    insert_key(&mut bad_msrv["acme"]["modules"]["ci"], "msrv", "latest");
    assert!(FactoryConfig::from_toml(&toml::to_string(&bad_msrv).unwrap()).is_err());

    for bad_path in [
        "owner/repo/.github/workflows/x.yml@main",
        "./.github/workflows/../x.yml",
        ".github/workflows/x.yml",
        "./.github/workflows/${{ github.sha }}.yml",
    ] {
        let mut bad_wf = base_document();
        insert_key(
            &mut bad_wf["acme"]["modules"]["ci"],
            "workflows",
            toml::Value::Array(vec![toml::Value::Table(
                [
                    ("name".to_owned(), toml::Value::String("Bad".to_owned())),
                    ("path".to_owned(), toml::Value::String(bad_path.to_owned())),
                ]
                .into_iter()
                .collect(),
            )]),
        );
        assert!(
            FactoryConfig::from_toml(&toml::to_string(&bad_wf).unwrap()).is_err(),
            "should reject {bad_path}"
        );
    }
}

#[test]
fn changie_uses_native_preparation_and_rejects_retired_hooks() {
    let mut doc = base_document();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    insert_key(
        &mut doc["acme"]["modules"],
        "release_intent",
        toml::from_str::<toml::Value>("enabled = true\nimplementation = 'changie'").unwrap(),
    );
    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("changie-prepare-repo");
    fs::write(repo.0.join(".changie.yaml"), "changesDir: .changes\n").unwrap();
    fs::write(
        repo.0.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        repo.0.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.85\"\n",
    )
    .unwrap();
    fs::write(repo.0.join("mise.toml"), "[tools]\nchangie = \"1.27.0\"\n").unwrap();
    let dest = TempDir::new("changie-prepare-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();

    let workflow = fs::read_to_string(dest.0.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(workflow.contains("cargo update --workspace"), "{workflow}");
    assert!(!workflow.contains("version-files:"));
    insert_key(
        &mut doc["acme"]["modules"]["release_intent"],
        "prepare_command",
        "just sync-version",
    );
    assert!(FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).is_err());
}

#[test]
fn slice_e_rust_coordinated_renders_crates_io_and_post_publish_and_rejects_invalid() {
    // tiny-update-check: Rust library, crates.io only
    let mut lib_doc = base_document();
    config_document::existing(&mut lib_doc["acme"]["modules"]["ci"], vec!["CI"].into());
    lib_doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    let mut release = toml::Table::new();
    release.insert("enabled".to_owned(), toml::Value::Boolean(true));
    release.insert(
        "implementation".to_owned(),
        toml::Value::String("rust_coordinated".to_owned()),
    );
    release.insert(
        "rust_coordinated".to_owned(),
        toml::Value::Table(toml::Table::new()),
    );
    insert_key(
        &mut lib_doc["acme"]["modules"],
        "release",
        toml::Value::Table(release),
    );

    let lib_config = FactoryConfig::from_toml(&toml::to_string(&lib_doc).unwrap()).unwrap();
    let lib_repo = TempDir::new("tiny-update-check-repo");
    fs::create_dir_all(lib_repo.0.join(".github/workflows")).unwrap();
    fs::create_dir_all(lib_repo.0.join("src")).unwrap();
    fs::write(lib_repo.0.join(".github/workflows/ci.yml"), "name: CI\n").unwrap();
    fs::write(lib_repo.0.join("src/lib.rs"), "pub fn check() {}\n").unwrap();
    fs::write(
        lib_repo.0.join("Cargo.toml"),
        "[package]\nname = \"tiny-update-check\"\nversion = \"0.3.0\"\nedition = \"2024\"\nrust-version = \"1.85\"\n",
    )
    .unwrap();
    fs::write(
        lib_repo.0.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"tiny-update-check\"\nversion = \"0.3.0\"\n",
    )
    .unwrap();
    fs::write(
        lib_repo.0.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.85\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
    )
    .unwrap();
    fs::write(lib_repo.0.join("CHANGELOG.md"), "# Changelog\n\n## 0.3.0\n").unwrap();

    let lib_dest = TempDir::new("tiny-update-check-dest");
    render_to_directory_with_compiled_inputs(&lib_config, &lib_repo.0, &lib_dest.0, None).unwrap();
    let wf = fs::read_to_string(lib_dest.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(wf.contains("secrets.CARGO_REGISTRY_TOKEN"), "{wf}");
    assert!(wf.contains("python3 .github/acme/release.py"), "{wf}");
    assert!(lib_dest.0.join(".github/acme/release.py").is_file());
    assert!(!lib_dest.0.join("dist-workspace.toml").exists());
}

#[test]
fn slice_e_rust_coordinated_cli_with_post_publish_and_invalid_rejections() {
    // trellis: Rust CLI with crates.io + cargo_dist + post_publish_workflow
    let mut cli_doc = base_document();
    let mut cli_release = toml::Table::new();
    cli_release.insert("enabled".to_owned(), toml::Value::Boolean(true));
    cli_release.insert(
        "implementation".to_owned(),
        toml::Value::String("rust_coordinated".to_owned()),
    );
    cli_release.insert(
        "rust_coordinated".to_owned(),
        toml::Value::Table(
            [
                ("crates_io".to_owned(), toml::Value::Boolean(true)),
                (
                    "crates_io_token_secret".to_owned(),
                    toml::Value::String("CARGO_REGISTRY_TOKEN".to_owned()),
                ),
                (
                    "cargo_dist".to_owned(),
                    toml::Value::String("existing".to_owned()),
                ),
                (
                    "post_publish_workflow".to_owned(),
                    toml::Value::String("./.github/workflows/publish-npm.yml".to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        ),
    );
    insert_key(
        &mut cli_doc["acme"]["modules"],
        "release",
        toml::Value::Table(cli_release),
    );
    let cli_config = FactoryConfig::from_toml(&toml::to_string(&cli_doc).unwrap()).unwrap();
    let cli_repo = TempDir::new("trellis-release-repo");
    native_project::rust_cli(&cli_repo.0);
    fs::create_dir_all(cli_repo.0.join(".github/workflows")).unwrap();
    fs::write(
        cli_repo.0.join(".github/workflows/publish-npm.yml"),
        "name: Publish npm\non:\n  workflow_call:\n",
    )
    .unwrap();
    fs::write(
        cli_repo.0.join("Cargo.toml"),
        "[package]\nname = \"trellis\"\nversion = \"0.5.0\"\n\n[profile.dist]\ninherits = \"release\"\n",
    )
    .unwrap();
    fs::write(
        cli_repo.0.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"trellis\"\nversion = \"0.5.0\"\n",
    )
    .unwrap();
    fs::write(
        cli_repo.0.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.85\"\ncomponents = ['rustfmt', 'clippy']\n",
    )
    .unwrap();
    fs::write(cli_repo.0.join("dist-workspace.toml"), "[workspace]\n").unwrap();
    fs::write(cli_repo.0.join("CHANGELOG.md"), "# Changelog\n\n## 0.5.0\n").unwrap();

    let cli_dest = TempDir::new("trellis-release-dest");
    render_to_directory_with_compiled_inputs(&cli_config, &cli_repo.0, &cli_dest.0, None).unwrap();
    let cli_wf = fs::read_to_string(cli_dest.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(
        cli_wf.contains("uses: ./.github/workflows/publish-npm.yml"),
        "{cli_wf}"
    );
    assert!(cli_wf.contains("needs: [publish]"), "{cli_wf}");
    assert!(
        cli_wf.contains("tag: ${{ needs.publish.outputs.tag }}"),
        "{cli_wf}"
    );
    assert!(
        cli_wf.contains("commit_sha: ${{ needs.publish.outputs.commit_sha }}"),
        "{cli_wf}"
    );

    // Reject top-level dist_config on rust_coordinated (prevents planner panic).
    let mut bad_dist = cli_doc.clone();
    insert_key(
        &mut bad_dist["acme"]["modules"]["release"],
        "dist_config",
        "generated",
    );
    assert!(FactoryConfig::from_toml(&toml::to_string(&bad_dist).unwrap()).is_err());

    // Reject neither destination enabled and unsafe post_publish_workflow path.
    cli_doc["acme"]["modules"]["release"]["rust_coordinated"]["crates_io"] = false.into();
    cli_doc["acme"]["modules"]["release"]["rust_coordinated"]
        .as_table_mut()
        .unwrap()
        .remove("cargo_dist");
    assert!(FactoryConfig::from_toml(&toml::to_string(&cli_doc).unwrap()).is_err());

    cli_doc["acme"]["modules"]["release"]["rust_coordinated"]["crates_io"] = true.into();
    cli_doc["acme"]["modules"]["release"]["rust_coordinated"]["post_publish_workflow"] =
        "owner/repo/.github/workflows/x.yml@main".into();
    assert!(FactoryConfig::from_toml(&toml::to_string(&cli_doc).unwrap()).is_err());
}
