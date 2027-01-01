use super::*;

const REPORTER: &str = ".github/workflows/acme-agent-failure.yml";
const INTAKE: &str = ".github/workflows/intake.md";
const BUILD: &str = ".github/workflows/build-cloud.md";

fn reporting_config() -> FactoryConfig {
    let mut config = config();
    config.modules.agent_failure = serde_json::from_value(json!({"enabled": true})).unwrap();
    config
}

#[test]
fn reporter_render_is_portable_and_owns_only_one_workflow() {
    for repository in ["first/project", "second/other"] {
        let workspace = Workspace::new();
        let mut config = reporting_config();
        config.repository = repository.to_owned();
        config.modules.issue_management =
            serde_json::from_value(json!({"enabled": true, "report_issue": 7})).unwrap();
        let review = workspace.review(&config, agent_modules());
        let destination = workspace.0.join("rendered");
        crate::render::render_to_directory_with_compiled_inputs(
            &config,
            &workspace.0,
            &destination,
            Some(&review),
        )
        .unwrap();
        let rendered = fs::read_to_string(destination.join(REPORTER)).unwrap();
        let yaml: serde_yaml_ng::Value = serde_yaml_ng::from_str(&rendered).unwrap();
        assert_eq!(
            yaml["on"]["workflow_run"]["workflows"],
            serde_yaml_ng::to_value(["Build cloud", "Intake", "Issue management"]).unwrap()
        );
        let script = yaml["jobs"]["report"]["steps"][0]["with"]["script"]
            .as_str()
            .unwrap();
        assert!(script.contains(&format!("const configuredRepository = \"{repository}\";")));
        let inventory = script
            .lines()
            .find(|line| line.starts_with("const inventory = "))
            .unwrap();
        let inventory: Value = serde_json::from_str(
            inventory
                .strip_prefix("const inventory = ")
                .unwrap()
                .strip_suffix(';')
                .unwrap(),
        )
        .unwrap();
        assert_eq!(inventory[0]["source_path"], BUILD);
        assert_eq!(
            inventory[0]["lock_path"],
            ".github/workflows/build-cloud.lock.yml"
        );
        assert_eq!(inventory[0]["source_events"], json!(["issues"]));
        assert_eq!(inventory[2]["source_events"], json!([]));
        assert!(!rendered.contains("@@ACME_"));
        sync_repository_with_modules(
            &config,
            &workspace.0,
            false,
            Some(&review),
            &NoTools,
            agent_modules(),
        )
        .unwrap();
        let record: Value = serde_json::from_slice(
            &fs::read(workspace.0.join("factory/managed-files.json")).unwrap(),
        )
        .unwrap();
        let owned: Vec<_> = record["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["module"] == "agent_failure")
            .collect();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0]["path"], REPORTER);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn reporter_sync_checks_drift_then_removes_only_unchanged_output() {
    let workspace = Workspace::new();
    let config = reporting_config();
    let review = workspace.review(&config, agent_modules());
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        agent_modules(),
    )
    .unwrap();
    assert!(
        sync_repository_with_modules(
            &config,
            &workspace.0,
            true,
            Some(&review),
            &NoTools,
            agent_modules()
        )
        .unwrap()
        .is_clean()
    );
    fs::write(workspace.0.join("unmanaged.txt"), "keep\n").unwrap();
    let record = fs::read(workspace.0.join("factory/managed-files.json")).unwrap();
    let bytes = fs::read(workspace.0.join(REPORTER)).unwrap();
    fs::write(workspace.0.join(REPORTER), "edited reporter\n").unwrap();
    for check in [true, false] {
        assert!(
            sync_repository_with_modules(
                &config,
                &workspace.0,
                check,
                Some(&review),
                &NoTools,
                agent_modules()
            )
            .is_err()
        );
        assert_eq!(
            fs::read(workspace.0.join("factory/managed-files.json")).unwrap(),
            record
        );
        assert_eq!(
            fs::read_to_string(workspace.0.join(REPORTER)).unwrap(),
            "edited reporter\n"
        );
    }
    let mut native = reporting_config();
    native.modules.agent_failure.disable();
    let review = workspace.review(&native, agent_modules());
    assert!(
        sync_repository_with_modules(
            &native,
            &workspace.0,
            false,
            Some(&review),
            &NoTools,
            agent_modules()
        )
        .is_err()
    );
    fs::write(workspace.0.join(REPORTER), bytes).unwrap();
    assert!(
        !sync_repository_with_modules(
            &native,
            &workspace.0,
            true,
            Some(&review),
            &NoTools,
            agent_modules()
        )
        .unwrap()
        .is_clean()
    );
    sync_repository_with_modules(
        &native,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        agent_modules(),
    )
    .unwrap();
    assert!(!workspace.0.join(REPORTER).exists());
    for output in build_agent_source_plan_with_modules(&native, &workspace.0, agent_modules())
        .unwrap()
        .outputs
    {
        assert_eq!(
            fs::read(workspace.0.join(output.path)).unwrap(),
            output.contents
        );
    }
    assert_eq!(
        fs::read_to_string(workspace.0.join("unmanaged.txt")).unwrap(),
        "keep\n"
    );
    assert!(
        sync_repository_with_modules(
            &native,
            &workspace.0,
            true,
            Some(&review),
            &NoTools,
            agent_modules()
        )
        .unwrap()
        .is_clean()
    );
}

fn check<'a>(report: &'a DoctorReport, id: &str) -> &'a crate::Check {
    report
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("{id}: {report}"))
}

#[test]
fn reporter_doctor_checks_local_bytes_watch_list_and_source_suppression_without_writes() {
    let workspace = Workspace::new();
    let config = reporting_config();
    let review = workspace.review(&config, agent_modules());
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        agent_modules(),
    )
    .unwrap();
    let (report, github) = doctor(&config, &workspace.0, &review, agent_modules());
    for id in [
        "local.agent-failure.workflow-bytes",
        "local.agent-failure.watch-list",
        "local.agent-failure.suppression.Intake",
        "local.agent-failure.suppression.Build cloud",
        "github.agent-failure.workflow-state",
    ] {
        assert!(check(&report, id).passed, "{report}");
    }
    assert_eq!(report.unverified.len(), 3);
    assert!(
        github
            .requests
            .borrow()
            .iter()
            .any(|endpoint| endpoint.ends_with("/acme-agent-failure.yml"))
    );
    let reporter = workspace.0.join(REPORTER);
    let original = fs::read_to_string(&reporter).unwrap();
    fs::write(
        &reporter,
        original.replacen("[\"Build cloud\",\"Intake\"]", "[\"Intake\"]", 1),
    )
    .unwrap();
    let before = workspace.tree();
    let (report, _) = doctor(&config, &workspace.0, &review, agent_modules());
    assert!(!check(&report, "local.agent-failure.workflow-bytes").passed);
    assert!(!check(&report, "local.agent-failure.watch-list").passed);
    assert_eq!(workspace.tree(), before);
    fs::remove_file(&reporter).unwrap();
    let (report, _) = doctor(&config, &workspace.0, &review, agent_modules());
    assert!(!check(&report, "local.agent-failure.workflow-bytes").passed);
    fs::write(reporter, original).unwrap();
    for (from, to) in [
        (
            "report-blocked-version: false",
            "report-blocked-version: true",
        ),
        ("report-issues: false", "report-issues: true"),
        ("create-issue: false", "create-issue: true"),
        ("acme-source:issue", "other-source:issue"),
    ] {
        let path = workspace.0.join(INTAKE);
        let original = fs::read_to_string(&path).unwrap();
        fs::write(&path, original.replacen(from, to, 1)).unwrap();
        let before = workspace.tree();
        let (report, _) = doctor(&config, &workspace.0, &review, agent_modules());
        assert!(
            !check(&report, "local.agent-failure.suppression.Intake").passed,
            "{report}"
        );
        assert_eq!(workspace.tree(), before);
        fs::write(path, original).unwrap();
    }
}

#[test]
fn reporter_without_agents_adds_no_doctor_checks_or_requests() {
    let workspace = Workspace::new();
    let mut config = reporting_config();
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    let review = workspace.review(&config, agent_modules());
    let (report, github) = doctor(&config, &workspace.0, &review, agent_modules());
    assert!(report.checks.is_empty());
    assert!(report.unverified.is_empty());
    assert!(github.requests.borrow().is_empty());
}

fn pinned_review(workspace: &Workspace, config: &FactoryConfig) -> PathBuf {
    let plan = build_agent_source_plan_with_modules(config, &workspace.0, agent_modules()).unwrap();
    let compiler = Workspace::new();
    for output in &plan.outputs {
        let path = compiler.0.join(output.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &output.contents).unwrap();
    }
    let cache = compiler.0.join(CACHE_PATH);
    fs::create_dir_all(cache.parent().unwrap()).unwrap();
    fs::write(cache, action_cache(&plan.gh_aw_version).unwrap()).unwrap();
    let git = Command::new("git")
        .current_dir(&compiler.0)
        .args(["init", "--quiet", "--template=", "--initial-branch=acme"])
        .output()
        .unwrap();
    assert!(git.status.success());
    let paths: Vec<_> = plan
        .ownership
        .iter()
        .filter(|owned| owned.kind == AgentPathKind::WorkflowSource)
        .map(|owned| owned.path)
        .collect();
    let result = Command::new("gh-aw")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", &compiler.0)
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "")
        .current_dir(&compiler.0)
        .arg("compile")
        .args(OPTIONS)
        .args(["--action-tag", COMPILER])
        .args(&paths)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let locks: Vec<_> = plan
        .ownership
        .iter()
        .filter(|owned| owned.kind == AgentPathKind::CompilerOutput)
        .map(|owned| owned.path)
        .collect();
    let lint = Command::new("actionlint")
        .current_dir(&compiler.0)
        .args(LINT_OPTIONS)
        .args(locks)
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let review = workspace.0.join("pinned-review");
    fs::create_dir_all(&review).unwrap();
    let outputs: Vec<_> = plan
        .ownership
        .iter()
        .map(|ownership| {
            let contents = fs::read(compiler.0.join(ownership.path)).unwrap();
            let path = review.join(ownership.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, &contents).unwrap();
            CompiledAgentOutput {
                ownership: *ownership,
                contents,
            }
        })
        .collect();
    fs::write(
        review.join(RECORD),
        json(&make_record(config, &plan, &outputs, agent_modules()).unwrap()).unwrap(),
    )
    .unwrap();
    validate_compiled_inputs(config, &workspace.0, &review).unwrap();
    review
}

fn without_incomplete_publisher(mut value: serde_yaml_ng::Value) -> serde_yaml_ng::Value {
    fn remove(value: &mut serde_yaml_ng::Value) {
        match value {
            serde_yaml_ng::Value::Mapping(mapping) => {
                for value in mapping.values_mut() {
                    remove(value);
                }
            }
            serde_yaml_ng::Value::Sequence(values) => {
                for value in values {
                    remove(value);
                }
            }
            serde_yaml_ng::Value::String(text) => {
                if let Ok(mut config) = serde_json::from_str::<Value>(text)
                    && let Some(config) = config.as_object_mut()
                    && config.remove("create_report_incomplete_issue").is_some()
                {
                    *text = serde_json::to_string(config).unwrap();
                }
            }
            _ => {}
        }
    }
    remove(&mut value);
    value
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint"]
#[allow(clippy::too_many_lines)]
fn pinned_agent_failure_suppresses_native_publishers_and_preserves_failed_conclusions() {
    let workspace = Workspace::new();
    let mut config = reporting_config();
    config.modules.issue_management =
        serde_json::from_value(json!({"enabled": true, "report_issue": 7})).unwrap();
    let review = pinned_review(&workspace, &config);
    let native_workspace = Workspace::new();
    let mut native_config = reporting_config();
    native_config.modules.issue_management =
        serde_json::from_value(json!({"enabled": true, "report_issue": 7})).unwrap();
    native_config.modules.agent_failure.disable();
    let native_review = pinned_review(&native_workspace, &native_config);
    for path in [
        ".github/workflows/intake.lock.yml",
        ".github/workflows/build-cloud.lock.yml",
        ".github/workflows/issue-management.lock.yml",
    ] {
        let lock = fs::read_to_string(review.join(path)).unwrap();
        let document: serde_yaml_ng::Value = serde_yaml_ng::from_str(&lock).unwrap();
        let original = fs::read_to_string(native_review.join(path)).unwrap();
        let original: serde_yaml_ng::Value = serde_yaml_ng::from_str(&original).unwrap();
        assert!(!lock.contains("create_report_incomplete_issue"), "{path}");
        assert_eq!(document["on"], original["on"], "{path}");
        assert!(
            lock.contains("GH_AW_BLOCKED_VERSION_REPORT_AS_ISSUE: \"false\""),
            "{path}"
        );
        assert!(lock.contains("check_version_updates.cjs"), "{path}");
        assert_eq!(
            document["jobs"]["agent"],
            without_incomplete_publisher(original["jobs"]["agent"].clone()),
            "{path}"
        );
        assert_eq!(
            document["jobs"]["detection"], original["jobs"]["detection"],
            "{path}"
        );
        assert_eq!(
            document["jobs"]["approval"], original["jobs"]["approval"],
            "{path}"
        );
        assert_eq!(
            document["jobs"]["conclusion"]["if"], original["jobs"]["conclusion"]["if"],
            "{path}"
        );
        let steps = document["jobs"]["conclusion"]["steps"]
            .as_sequence()
            .unwrap();
        let failure = steps
            .iter()
            .find(|step| step["id"].as_str() == Some("handle_agent_failure"))
            .unwrap();
        assert_eq!(
            failure["env"]["GH_AW_FAILURE_REPORT_AS_ISSUE"].as_str(),
            Some("false"),
            "{path}"
        );
        assert!(
            !steps
                .iter()
                .any(|step| step["id"].as_str() == Some("report_failed_jobs")),
            "{path}"
        );
        for step in steps {
            for setting in [
                "GH_AW_REPORT_INCOMPLETE_CREATE_ISSUE",
                "GH_AW_MISSING_TOOL_CREATE_ISSUE",
                "GH_AW_NOOP_REPORT_AS_ISSUE",
            ] {
                if !step["env"][setting].is_null() {
                    assert_eq!(
                        step["env"][setting].as_str(),
                        Some("false"),
                        "{path}: {setting}"
                    );
                }
            }
        }
        if path == ".github/workflows/issue-management.lock.yml" {
            assert_eq!(document["run-name"], original["run-name"]);
        } else {
            assert!(lock.contains("\"report_incomplete\""), "{path}");
            assert!(
                fs::read_to_string(native_review.join(path))
                    .unwrap()
                    .contains("create_report_incomplete_issue"),
                "{path}"
            );
        }
    }
    let build = fs::read_to_string(review.join(".github/workflows/build-cloud.lock.yml")).unwrap();
    assert!(build.contains("approval:"));
    assert!(build.contains("assign_to_agent"));
    let intake = fs::read_to_string(review.join(".github/workflows/intake.lock.yml")).unwrap();
    assert!(intake.contains("add_comment"));
    assert!(intake.contains("add_labels"));
    let output = workspace.0.join("pinned-render");
    crate::render::render_to_directory_with_compiled_inputs(
        &config,
        &workspace.0,
        &output,
        Some(&review),
    )
    .unwrap();
    sync_repository_with_modules(
        &config,
        &workspace.0,
        false,
        Some(&review),
        &NoTools,
        agent_modules(),
    )
    .unwrap();
    assert!(
        sync_repository_with_modules(
            &config,
            &workspace.0,
            true,
            Some(&review),
            &NoTools,
            agent_modules()
        )
        .unwrap()
        .is_clean()
    );
}
