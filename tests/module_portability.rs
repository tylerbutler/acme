use acme::FactoryConfig;
use acme::render::{build_render_plan, render_to_directory_with_compiled_inputs};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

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
    doc["acme"]["toolchain"]["acme"]["bootstrap"] = false.into();
    doc["acme"]["toolchain"]["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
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
    for module in ["ci", "merge", "spec"] {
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
fn chooser_policy_can_exist_without_any_form_or_agent() {
    for blank_issues_enabled in [false, true] {
        let mut doc = base_document();
        for module in ["ci", "merge", "spec"] {
            doc["acme"]["modules"][module]["enabled"] = false.into();
        }
        insert_key(
            &mut doc["acme"],
            "github",
            toml::from_str::<toml::Value>(&format!(
                "[issue_forms]\nblank_issues_enabled = {blank_issues_enabled}"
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
        assert!(!dest.0.join(".github/ISSUE_TEMPLATE/bug.yml").exists());
        assert!(!dest.0.join(".github/labels.yml").exists());
    }
}

#[test]
fn intake_sources_do_not_require_forms() {
    let mut doc = base_document();
    for module in ["ci", "merge", "spec"] {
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
fn configured_release_label_cannot_override_a_form_label() {
    let mut config =
        FactoryConfig::from_toml(include_str!("fixtures/factory-cargo-dist.toml")).unwrap();
    config.toolchain.acme.version = env!("CARGO_PKG_VERSION").into();
    let acme::config::ReleaseSettings::CargoDist { cargo_dist } =
        &mut config.modules.release.as_mut().unwrap().settings
    else {
        panic!("cargo-dist fixture required");
    };
    cargo_dist.release_label = "bug".to_owned().try_into().unwrap();
    let error = build_render_plan(&config)
        .map(|_| ())
        .expect_err("a conflicting release label must fail")
        .to_string();
    assert!(
        error.contains("bug") && error.contains("conflict"),
        "{error}"
    );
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

    for (repository, report, known) in [("example/first", 42, 43), ("other/second", 12, 13)] {
        doc["acme"]["repository"] = repository.into();
        doc["acme"]["modules"]["issue_management"] = toml::from_str(&format!(
            "enabled = true\nreport_issue = {report}\nschedule = {{ day = 2, hour = 6, minute = 15 }}\n[coverage]\n\"docs/specs/demo.md\" = {known}"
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
        assert_eq!(local["coverage"]["docs/specs/demo.md"], known);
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
        assert!(tools.join("unrelated").exists() && root.0.join(".github/labels.yml").exists());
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
        "report_issue = 1\n[coverage]\n\"../evil.md\" = 3",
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
    let mut invalid = doc.clone();
    invalid["acme"]["modules"]["spec"]["enabled"] = false.into();
    assert!(build_render_plan(&parse(&invalid).unwrap()).is_err());
}

#[test]
fn independent_issue_forms_without_intake_or_cargo_inputs() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam"].into();
    doc["acme"]["modules"]["ci"]["enabled"] = false.into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "existing");
    doc["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .remove("implementation");
    doc["acme"]["modules"]["ci"]["commands"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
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
    for module in ["ci", "merge", "spec"] {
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
fn slice_a_accepts_multi_language_gleam_and_rust_metadata() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam", "rust"].into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "existing");
    doc["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .remove("implementation");
    doc["acme"]["modules"]["ci"]["commands"] = Vec::<String>::new().into();
    doc["acme"]["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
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
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam"].into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "management", "generated");
    insert_key(&mut doc["acme"]["modules"]["ci"], "implementation", "gleam");
    doc["acme"]["modules"]["ci"]["commands"] =
        vec!["gleam format --check src test", "gleam check"].into();
    doc["acme"]["modules"]["ci"]["step_names"] = vec!["Format", "Check"].into();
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
    lattice["acme"]["profile"] = "library".into();
    lattice["acme"]["languages"] = vec!["gleam"].into();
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
    lattice["acme"]["modules"]["ci"]["commands"] =
        vec!["trellis run -- gleam format --check src test"].into();
    lattice["acme"]["modules"]["ci"]["step_names"] = vec!["Format"].into();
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
    slate["acme"]["profile"] = "library".into();
    slate["acme"]["languages"] = vec!["gleam", "rust"].into();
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
    slate["acme"]["modules"]["ci"]["commands"] = vec!["gleam check"].into();
    slate["acme"]["modules"]["ci"]["step_names"] = vec!["Check"].into();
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
fn slice_d_changie_prepare_command_renders_post_batch_and_rejects_unsafe() {
    let mut doc = base_document();
    let changie = toml::Value::Table(
        [
            (
                "version_files".to_owned(),
                toml::Value::Array(vec![toml::Value::String("Cargo.toml:cargo".to_owned())]),
            ),
            ("update_cargo_lock".to_owned(), toml::Value::Boolean(true)),
            (
                "prepare_command".to_owned(),
                toml::Value::String("just sync-version".to_owned()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    let release_intent = toml::Value::Table(
        [
            ("enabled".to_owned(), toml::Value::Boolean(true)),
            (
                "implementation".to_owned(),
                toml::Value::String("changie".to_owned()),
            ),
            ("changie".to_owned(), changie),
        ]
        .into_iter()
        .collect(),
    );
    insert_key(
        &mut doc["acme"]["modules"],
        "release_intent",
        release_intent,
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
    assert!(
        workflow.contains("post-batch-command: cargo update --workspace && just sync-version"),
        "{workflow}"
    );

    // Without update_cargo_lock, only prepare_command is rendered.
    doc["acme"]["modules"]["release_intent"]["changie"]["update_cargo_lock"] = false.into();
    let config_no_lock = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let dest_no_lock = TempDir::new("changie-prepare-nolock-dest");
    render_to_directory_with_compiled_inputs(&config_no_lock, &repo.0, &dest_no_lock.0, None)
        .unwrap();
    let workflow_no_lock =
        fs::read_to_string(dest_no_lock.0.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(
        workflow_no_lock.contains("post-batch-command: just sync-version"),
        "{workflow_no_lock}"
    );

    // Reject unsafe expressions and control characters.
    doc["acme"]["modules"]["release_intent"]["changie"]["prepare_command"] =
        "echo ${{ secrets.TOKEN }}".into();
    assert!(FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).is_err());

    doc["acme"]["modules"]["release_intent"]["changie"]["prepare_command"] =
        "just sync\nrm -rf /".into();
    assert!(FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).is_err());
}

#[test]
fn slice_d_trellis_release_intent_works_for_workspace_and_mixed_native_repos() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam", "rust"].into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "implementation", "gleam");
    doc["acme"]["modules"]["ci"]["commands"] = vec!["gleam check"].into();
    doc["acme"]["modules"]["ci"]["step_names"] = vec!["Check"].into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    let trellis = toml::Value::Table(
        std::iter::once((
            "release_mode".to_owned(),
            toml::Value::String("hex".to_owned()),
        ))
        .collect(),
    );
    let release_intent = toml::Value::Table(
        [
            ("enabled".to_owned(), toml::Value::Boolean(true)),
            (
                "implementation".to_owned(),
                toml::Value::String("trellis".to_owned()),
            ),
            ("trellis".to_owned(), trellis),
        ]
        .into_iter()
        .collect(),
    );
    insert_key(
        &mut doc["acme"]["modules"],
        "release_intent",
        release_intent,
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("slate-intent-repo");
    fs::write(
        repo.0.join("gleam.toml"),
        "name = \"slate\"\nversion = \"0.1.0\"\n\n[tools.trellis]\n",
    )
    .unwrap();
    fs::write(
        repo.0.join("mise.toml"),
        "[tools]\ngleam = \"1.15.2\"\ntrellis = \"1.9.0\"\n",
    )
    .unwrap();
    let dest = TempDir::new("slate-intent-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();

    let workflow = fs::read_to_string(dest.0.join(".github/workflows/release-intent.yml")).unwrap();
    assert!(workflow.contains("trellis-release.yml"), "{workflow}");
}

#[test]
fn slice_e_rust_coordinated_renders_crates_io_and_post_publish_and_rejects_invalid() {
    // tiny-update-check: Rust library, crates.io only
    let mut lib_doc = base_document();
    lib_doc["acme"]["profile"] = "library".into();
    lib_doc["acme"]["languages"] = vec!["rust"].into();
    insert_key(
        &mut lib_doc["acme"]["modules"]["ci"],
        "management",
        "existing",
    );
    lib_doc["acme"]["modules"]["ci"]
        .as_table_mut()
        .unwrap()
        .remove("implementation");
    lib_doc["acme"]["modules"]["ci"]["commands"] = Vec::<String>::new().into();
    lib_doc["acme"]["modules"]["ci"]["step_names"] = Vec::<String>::new().into();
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
        "[toolchain]\nchannel = \"1.85\"\n",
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

#[test]
fn slice_f_trellis_hex_single_and_workspace_renders_and_preflights() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam"].into();
    insert_key(
        &mut doc["acme"]["modules"]["ci"],
        "implementation",
        "trellis_workspace",
    );
    doc["acme"]["modules"]["ci"]["commands"] = vec!["trellis check"].into();
    doc["acme"]["modules"]["ci"]["step_names"] = vec!["Check"].into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    let mut release = toml::Table::new();
    release.insert("enabled".to_owned(), toml::Value::Boolean(true));
    release.insert(
        "implementation".to_owned(),
        toml::Value::String("trellis_hex".to_owned()),
    );
    release.insert(
        "trellis_hex".to_owned(),
        toml::Value::Table(
            [
                ("workspace".to_owned(), toml::Value::Boolean(true)),
                ("lockfile_refresh".to_owned(), toml::Value::Boolean(true)),
            ]
            .into_iter()
            .collect(),
        ),
    );
    insert_key(
        &mut doc["acme"]["modules"],
        "release",
        toml::Value::Table(release),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("lattice-release-repo");
    fs::write(
        repo.0.join("gleam.toml"),
        "name = \"lattice\"\nversion = \"0.2.0\"\n\n[tools.trellis]\n",
    )
    .unwrap();
    fs::write(
        repo.0.join("mise.toml"),
        "[tools]\ngleam = \"1.15.2\"\ntrellis = \"0.5.0\"\n",
    )
    .unwrap();

    let dest = TempDir::new("lattice-release-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();
    let wf = fs::read_to_string(dest.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(wf.contains("secrets.HEX_API_KEY"), "{wf}");
    assert!(wf.contains("python3 .github/acme/release.py"), "{wf}");
    let helper = fs::read_to_string(dest.0.join(".github/acme/release.py")).unwrap();
    assert!(helper.contains("WORKSPACE = True"), "{helper}");
    assert!(helper.contains("LOCKFILE_REFRESH = True"), "{helper}");
}

#[test]
fn slice_g_slate_native_qualification_and_sbom_recovery_renders_and_preflights() {
    let mut doc = base_document();
    doc["acme"]["profile"] = "library".into();
    doc["acme"]["languages"] = vec!["gleam", "rust"].into();
    insert_key(&mut doc["acme"]["modules"]["ci"], "implementation", "gleam");
    doc["acme"]["modules"]["ci"]["commands"] = vec!["gleam check"].into();
    doc["acme"]["modules"]["ci"]["step_names"] = vec!["Check"].into();
    doc["acme"]["modules"]["intake"]["enabled"] = false.into();
    let mut release = toml::Table::new();
    release.insert("enabled".to_owned(), toml::Value::Boolean(true));
    release.insert(
        "implementation".to_owned(),
        toml::Value::String("trellis_hex".to_owned()),
    );
    release.insert(
        "trellis_hex".to_owned(),
        toml::Value::Table(
            [
                ("workspace".to_owned(), toml::Value::Boolean(false)),
                (
                    "require_sbom_attestation".to_owned(),
                    toml::Value::Boolean(true),
                ),
                (
                    "qualification_workflow".to_owned(),
                    toml::Value::String("./.github/workflows/native-qualify.yml".to_owned()),
                ),
            ]
            .into_iter()
            .collect(),
        ),
    );
    insert_key(
        &mut doc["acme"]["modules"],
        "release",
        toml::Value::Table(release),
    );

    let config = FactoryConfig::from_toml(&toml::to_string(&doc).unwrap()).unwrap();
    let repo = TempDir::new("slate-release-repo");
    fs::write(
        repo.0.join("gleam.toml"),
        "name = \"slate\"\nversion = \"0.1.0\"\n\n[tools.trellis]\n",
    )
    .unwrap();
    fs::write(
        repo.0.join("mise.toml"),
        "[tools]\ngleam = \"1.15.2\"\ntrellis = \"0.5.0\"\n",
    )
    .unwrap();
    // Missing qualification workflow must fail preflight before creating destination.
    let missing_dest = repo.0.join("missing-dest");
    assert!(
        render_to_directory_with_compiled_inputs(&config, &repo.0, &missing_dest, None).is_err()
    );
    assert!(!missing_dest.exists());

    fs::create_dir_all(repo.0.join(".github/workflows")).unwrap();
    fs::write(
        repo.0.join(".github/workflows/native-qualify.yml"),
        "name: Qualify\non:\n  workflow_call:\n",
    )
    .unwrap();
    let dest = TempDir::new("slate-release-dest");
    render_to_directory_with_compiled_inputs(&config, &repo.0, &dest.0, None).unwrap();

    let wf = fs::read_to_string(dest.0.join(".github/workflows/acme-release.yml")).unwrap();
    assert!(
        wf.contains("uses: ./.github/workflows/native-qualify.yml"),
        "{wf}"
    );
    assert!(wf.contains("commit_sha: ${{ github.sha }}"), "{wf}");
    assert!(wf.contains("needs: [qualify]"), "{wf}");
    let helper = fs::read_to_string(dest.0.join(".github/acme/release.py")).unwrap();
    assert!(
        helper.contains("REQUIRE_SBOM_ATTESTATION = True"),
        "{helper}"
    );
}
