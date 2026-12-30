use acme::FactoryConfig;
use acme::render::{build_render_plan, render_to_directory_with_compiled_inputs};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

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
    let labels: serde_json::Value =
        serde_json::from_slice(&fs::read(dest.0.join(".github/labels.yml")).unwrap()).unwrap();
    assert_eq!(
        labels
            .as_array()
            .unwrap()
            .iter()
            .map(|label| label["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["bug", "idea", "needs-spec", "task", "tracking"]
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
            assert!(combined.outputs.contains(output));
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
        assert!(!root.0.join(".github/labels.yml").exists());

        let approved = fs::read(&helper).unwrap();
        fs::write(&helper, "edited").unwrap();
        assert!(sync_repository(&config, &root.0, false).is_err());
        assert_eq!(fs::read_to_string(&helper).unwrap(), "edited");
        fs::write(&helper, approved).unwrap();

        fs::write(root.0.join(".github/acme/unrelated"), "keep").unwrap();
        set(&mut doc, false);
        sync_repository(&parse(&doc), &root.0, false).unwrap();
        assert!(!workflow.exists() && !helper.exists());
        assert!(root.0.join(".github/acme/unrelated").exists());
    }
}

#[test]
fn issue_management_is_opt_in_and_scoped_to_each_repository() {
    use acme::render::sync_repository;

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
        sync_repository(&config, &root.0, false).unwrap();
        assert!(sync_repository(&config, &root.0, true).unwrap().is_clean());
        let tools = root.0.join(".github/acme");
        let workflow = root.0.join(".github/workflows/issue-management.yml");
        let yaml = fs::read_to_string(&workflow).unwrap();
        assert!(yaml.contains("15 6 * * 2") && yaml.contains(repository));
        let local = serde_json::from_slice::<serde_json::Value>(
            &fs::read(tools.join("issue_management/settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(local["repository"], repository);
        assert_eq!(local["report_issue"], report);
        assert!(local.get("coverage").is_none());
        let output = std::process::Command::new("python3")
            .current_dir(&tools)
            .args(["-B", "issue-management.py", "task"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let task = String::from_utf8(output.stdout).unwrap();
        assert!(
            task.contains(repository)
                && !task.contains("tylerbutler/acme")
                && !task.contains("#186")
        );
        fs::write(tools.join("unrelated"), "keep").unwrap();
        doc["acme"]["modules"]["issue_management"]["enabled"] = false.into();
        sync_repository(&parse(&doc), &root.0, false).unwrap();
        assert!(!workflow.exists() && !tools.join("issue_management/executor.py").exists());
        assert!(tools.join("unrelated").exists());
        assert!(!root.0.join(".github/labels.yml").exists());
    }
}

#[test]
fn issue_management_needs_no_repository_variables() {
    for (schedule, has_cron) in [
        ("", false),
        ("schedule = { day = 2, hour = 6, minute = 15 }\n", true),
    ] {
        let mut doc = base_document();
        doc["acme"]["modules"]["ci"]["enabled"] = false.into();
        doc["acme"]["modules"]["merge"]["enabled"] = false.into();
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_management",
            toml::from_str::<toml::Value>(&format!(
                "enabled = true\nreport_issue = 42\n{schedule}"
            ))
            .unwrap(),
        );
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let root = TempDir::new("issue-management-activation");
        let dest = TempDir::new("issue-management-activation-output");
        render_to_directory_with_compiled_inputs(&config, &root.0, &dest.0, None).unwrap();
        let workflow =
            fs::read_to_string(dest.0.join(".github/workflows/issue-management.yml")).unwrap();

        assert!(!workflow.contains("vars."), "{workflow}");
        assert_eq!(workflow.contains("cron:"), has_cron, "{workflow}");
        // A manual run writes only if the caller selects apply. A scheduled run writes.
        assert!(
            workflow.contains("  APPLY: ${{ inputs.apply || github.event_name == 'schedule' }}\n")
        );
        assert!(workflow.contains(
            "    needs: assess\n    if: inputs.apply || github.event_name == 'schedule'\n"
        ));
    }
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
fn issue_management_gives_the_selected_secret_only_to_the_assessment_step() {
    let mut doc = base_document();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    doc["acme"]["modules"]["merge"]["enabled"] = false.into();
    let mut workflow = |secret: &str| {
        insert_key(
            &mut doc["acme"]["modules"],
            "issue_management",
            toml::from_str::<toml::Value>(&format!("enabled = true\nreport_issue = 42\n{secret}"))
                .unwrap(),
        );
        let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
        let root = TempDir::new("issue-management-secret");
        let dest = TempDir::new("issue-management-secret-output");
        render_to_directory_with_compiled_inputs(&config, &root.0, &dest.0, None).unwrap();
        fs::read_to_string(dest.0.join(".github/workflows/issue-management.yml")).unwrap()
    };
    let default = workflow("");
    let shared = workflow("inference_token_secret = \"GH_PAT\"");

    for (yaml, secret) in [(&default, "ACME_ISSUE_COPILOT_TOKEN"), (&shared, "GH_PAT")] {
        let steps = yaml
            .split("\n      - ")
            .filter(|step| step.contains("secrets."))
            .collect::<Vec<_>>();
        assert_eq!(steps.len(), 2, "{yaml}");
        assert!(steps[0].contains("issue-management.py assess"));
        assert!(steps[0].contains(&format!(
            "COPILOT_GITHUB_TOKEN: ${{{{ secrets.{secret} }}}}"
        )));
        assert_eq!(steps[0].matches("secrets.").count(), 1);
        assert!(steps[1].contains("issue-management.py apply"));
        assert_eq!(steps[1].matches("secrets.").count(), 1);
        assert!(steps[1].contains("secrets.ACME_ISSUE_JOURNAL_KEY"));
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
