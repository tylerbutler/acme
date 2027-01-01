use acme::FactoryConfig;
use acme::config::ModelId;
use acme::render::{compile_agent_workflows, validate_compiled_inputs};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "support/native_project.rs"]
mod native_project;
#[path = "support/shared_config.rs"]
pub mod shared_config;

const CONTROLLER_DEFAULT: &str =
    "${{ vars.GH_AW_MODEL_AGENT_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}";
const DETECTION_DEFAULT: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'detection' }}";
const DETECTION_FALLBACK: &str =
    "${{ vars.GH_AW_MODEL_DETECTION_COPILOT || vars.GH_AW_DEFAULT_MODEL_COPILOT || 'auto' }}";

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-compiler-proof-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        native_project::rust_cli(&path);
        fs::write(path.join("AGENTS.md"), "Human-owned instructions.\n").unwrap();
        fs::write(
            path.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        Self(path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn visit(root: &Path, directory: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &path, found);
            } else {
                assert!(entry.file_type().unwrap().is_file());
                found.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut found = BTreeMap::new();
    visit(root, root, &mut found);
    found
}

fn environment_values(lock: &str, job: &str, variable: &str) -> Vec<String> {
    let marker = format!("\n  {job}:\n");
    let (_, body) = lock.split_once(&marker).expect("compiled job");
    body.lines()
        .take_while(|line| {
            !line.starts_with("  ") || line.as_bytes().get(2).is_none_or(u8::is_ascii_whitespace)
        })
        .filter_map(|line| line.trim().strip_prefix(&format!("{variable}: ")))
        .map(|value| serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned()))
        .collect()
}

fn assert_compiled_models(
    outputs: &BTreeMap<String, Vec<u8>>,
    controller: &str,
    detection: &str,
    fallback: Option<&str>,
    reviewed: bool,
) {
    for workflow in ["intake", "build-cloud"] {
        let path = format!(".github/workflows/{workflow}.lock.yml");
        let lock = std::str::from_utf8(&outputs[&path]).unwrap();
        if reviewed {
            let expected = fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/source-v2")
                    .join(&path),
            )
            .unwrap();
            assert_eq!(lock, expected, "{workflow} reviewed compiler output");
        }
        assert_eq!(
            environment_values(lock, "agent", "COPILOT_MODEL"),
            [controller]
        );
        assert!(environment_values(lock, "agent", "GH_AW_MODEL_ROUTING").is_empty());
        assert!(environment_values(lock, "activation", "GH_AW_MODEL_ROUTING").is_empty());
        assert_eq!(
            environment_values(lock, "detection", "COPILOT_MODEL"),
            [detection]
        );
        assert_eq!(
            environment_values(lock, "detection", "GH_AW_MODEL_FALLBACK"),
            fallback.into_iter().collect::<Vec<_>>()
        );
        if workflow == "build-cloud" {
            let configs = lock
                .lines()
                .filter_map(|line| {
                    line.trim()
                        .strip_prefix("GH_AW_SAFE_OUTPUTS_HANDLER_CONFIG: ")
                })
                .map(|value| {
                    let json: String = serde_json::from_str(value).unwrap();
                    serde_json::from_str::<serde_json::Value>(&json).unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(configs.len(), 1);
            assert_eq!(configs[0]["assign_to_agent"]["model"], "gpt-6.1-sol");
        }
    }
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint; run just prove-compilation"]
#[allow(clippy::too_many_lines)]
fn pinned_compiler_preserves_model_roles_and_repeatable_review_bytes() {
    for (controller, detection, expected_controller, expected_detection, expected_fallback) in [
        (
            None,
            None,
            CONTROLLER_DEFAULT,
            DETECTION_DEFAULT,
            Some(DETECTION_FALLBACK),
        ),
        (
            Some("gpt-4.1"),
            None,
            "gpt-4.1",
            DETECTION_DEFAULT,
            Some(DETECTION_FALLBACK),
        ),
        (
            None,
            Some("gpt-5-mini"),
            CONTROLLER_DEFAULT,
            "gpt-5-mini",
            None,
        ),
        (
            Some("gpt-4.1"),
            Some("gpt-5-mini"),
            "gpt-4.1",
            "gpt-5-mini",
            None,
        ),
        (Some("gpt-4.1"), Some("auto"), "gpt-4.1", "auto", None),
    ] {
        let repository = Workspace::new();
        let mut config =
            FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
        env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
        config
            .modules
            .intake
            .as_mut()
            .unwrap()
            .engine
            .controller_model = controller.map(|id| ModelId::try_from(id.to_owned()).unwrap());
        config
            .modules
            .build_cloud
            .as_mut()
            .unwrap()
            .engine
            .controller_model = controller.map(|id| ModelId::try_from(id.to_owned()).unwrap());
        config
            .modules
            .intake
            .as_mut()
            .unwrap()
            .engine
            .detection_model = detection.map(|id| ModelId::try_from(id.to_owned()).unwrap());
        config
            .modules
            .build_cloud
            .as_mut()
            .unwrap()
            .engine
            .detection_model = detection.map(|id| ModelId::try_from(id.to_owned()).unwrap());
        fs::write(
            repository.0.join("factory.toml"),
            shared_config::document(&config),
        )
        .unwrap();
        let before = files(&repository.0);
        let first = Workspace::new();
        let second = Workspace::new();
        compile_agent_workflows(&config, &repository.0, &first.0.join("review")).unwrap();
        let repeated = Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&repository.0)
            .env("GH_AW_DEFAULT_DETECTION_MODEL", "ambient-detector")
            .env("GHAW_POLICY_MODELS_ALLOWED", "ambient-only")
            .env("GHAW_POLICY_MODELS_BLOCKED", "*")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_PAT")
            .args(["compile", "--config", "factory.toml", "--output"])
            .arg(second.0.join("review"))
            .output()
            .unwrap();
        assert!(
            repeated.status.success(),
            "{}",
            String::from_utf8_lossy(&repeated.stderr)
        );
        validate_compiled_inputs(&config, &repository.0, &first.0.join("review")).unwrap();
        validate_compiled_inputs(&config, &repository.0, &second.0.join("review")).unwrap();
        let outputs = files(&first.0.join("review"));
        assert_eq!(outputs, files(&second.0.join("review")));
        assert_eq!(files(&repository.0), before);
        assert_eq!(outputs.len(), 6);
        if controller.is_none()
            && detection.is_none()
            && std::env::var_os("ACME_UPDATE_SOURCE_FIXTURES").is_some()
        {
            let rendered = first.0.join("rendered");
            acme::render::render_to_directory_with_compiled_inputs(
                &config,
                &repository.0,
                &rendered,
                Some(&first.0.join("review")),
            )
            .unwrap();
            let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/source-v2");
            for (path, bytes) in files(&rendered) {
                let path = fixtures.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
        }
        assert_eq!(
            outputs["scripts/check-build-approval.py"],
            fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/source-v2/scripts/check-build-approval.py")
            )
            .unwrap()
        );
        assert_compiled_models(
            &outputs,
            expected_controller,
            expected_detection,
            expected_fallback,
            controller.is_none() && detection.is_none(),
        );
    }
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint; run just prove-compilation"]
fn pinned_compile_render_sync_and_toolchain_disable_preserve_native_pins() {
    let repository = Workspace::new();
    let document = shared_config::with_settings(
        include_str!("fixtures/factory-no-release.toml"),
        "[acme.modules.release_intent]\nenabled = true\nimplementation = \"changie\"\n",
    );
    let mut config = FactoryConfig::from_toml(&document).unwrap();
    config.version = env!("CARGO_PKG_VERSION").into();
    fs::write(
        repository.0.join("factory.toml"),
        shared_config::document(&config),
    )
    .unwrap();
    fs::write(repository.0.join(".changie.yaml"), "changesDir: .changes\n").unwrap();
    let reviews = Workspace::new();
    let first = reviews.0.join("first");
    let before = files(&repository.0);
    compile_agent_workflows(&config, &repository.0, &first).unwrap();
    let rendered = reviews.0.join("rendered");
    acme::render::render_to_directory_with_compiled_inputs(
        &config,
        &repository.0,
        &rendered,
        Some(&first),
    )
    .unwrap();
    assert_eq!(files(&repository.0), before);
    acme::render::sync_repository_with_compiled_inputs(&config, &repository.0, false, Some(&first))
        .unwrap();
    let native = fs::read_to_string(repository.0.join("mise.toml")).unwrap();
    let synced = files(&repository.0);
    for _ in 0..2 {
        assert!(
            acme::render::sync_repository_with_compiled_inputs(
                &config,
                &repository.0,
                true,
                Some(&first)
            )
            .unwrap()
            .is_clean()
        );
        assert_eq!(files(&repository.0), synced);
    }
    config.modules.toolchain.disable();
    fs::write(
        repository.0.join("factory.toml"),
        shared_config::document(&config),
    )
    .unwrap();
    assert!(validate_compiled_inputs(&config, &repository.0, &first).is_err());
    let second = reviews.0.join("second");
    compile_agent_workflows(&config, &repository.0, &second).unwrap();
    let report = acme::render::sync_repository_with_compiled_inputs(
        &config,
        &repository.0,
        false,
        Some(&second),
    )
    .unwrap();
    assert!(report.metadata_changed);
    assert!(report.creates.is_empty() && report.removals.is_empty());
    assert_eq!(report.updates, ["mise.toml"]);
    let unmanaged: String = native
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("# Managed by Acme."))
        .collect();
    assert_ne!(unmanaged, native);
    assert_eq!(
        fs::read_to_string(repository.0.join("mise.toml")).unwrap(),
        unmanaged
    );
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(repository.0.join("factory/managed-files.json")).unwrap())
            .unwrap();
    assert!(record.get("settings").is_none());
    let disabled = files(&repository.0);
    for _ in 0..2 {
        assert!(
            acme::render::sync_repository_with_compiled_inputs(
                &config,
                &repository.0,
                true,
                Some(&second)
            )
            .unwrap()
            .is_clean()
        );
        assert_eq!(files(&repository.0), disabled);
    }
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint; run just prove-compilation"]
fn pinned_validator_compatibility_preserves_unrelated_errors() {
    let repository = Workspace::new();
    let mut config =
        FactoryConfig::from_toml(include_str!("fixtures/factory-cargo-dist.toml")).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    let review = repository.0.join("review");
    compile_agent_workflows(&config, &repository.0, &review).unwrap();
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(review.join("compiled-workflows.json")).unwrap()).unwrap();
    let options: Vec<_> = record["validator_options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|option| option.as_str().unwrap())
        .collect();
    let workflow = repository.0.join("validation.yml");
    for (queue_key, cache_key, expression, expected_error) in [
        ("queue", "cache-mode", "job.workflow_ref", None),
        ("queue", "cache-mode", "job.workflow_sha", None),
        (
            "queuee",
            "cache-mode",
            "job.workflow_ref",
            Some("unexpected key \"queuee\""),
        ),
        (
            "queue",
            "cache-modee",
            "job.workflow_ref",
            Some("unexpected key \"cache-modee\""),
        ),
        (
            "queue",
            "cache-mode",
            "job.workflow_reff",
            Some("property \"workflow_reff\" is not defined"),
        ),
        (
            "queue",
            "cache-mode",
            "runner.workflow_ref",
            Some("property \"workflow_ref\" is not defined"),
        ),
        (
            "queue",
            "cache-mode",
            "runner.workflow_sha",
            Some("property \"workflow_sha\" is not defined"),
        ),
    ] {
        fs::write(
            &workflow,
            format!(
                "name: Validation
on: push
concurrency:
  group: validation
  {queue_key}: max
jobs:
  example:
    runs-on: ubuntu-latest
    {cache_key}: read
    steps:
      - run: echo ok
        env:
          WORKFLOW: ${{{{ {expression} }}}}
",
            ),
        )
        .unwrap();
        let output = Command::new("actionlint")
            .args(&options)
            .arg(&workflow)
            .output()
            .unwrap();
        let diagnostic = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.status.success(),
            expected_error.is_none(),
            "{diagnostic}"
        );
        if let Some(expected) = expected_error {
            assert!(diagnostic.contains(expected), "{diagnostic}");
        }
    }
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint; run just prove-compilation"]
fn pinned_compiler_matches_the_reviewed_issue_management_lock() {
    const LOCK: &str = ".github/workflows/issue-management.lock.yml";
    let repository = Workspace::new();
    let mut config =
        FactoryConfig::from_toml(include_str!("fixtures/factory-no-release.toml")).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    config.modules.issue_management = serde_json::from_value(serde_json::json!({
        "enabled": true,
        "report_issue": 42,
        "schedule": {"day": 2, "hour": 6, "minute": 15},
    }))
    .unwrap();
    let review = Workspace::new();
    let directory = review.0.join("review");
    compile_agent_workflows(&config, &repository.0, &directory).unwrap();
    validate_compiled_inputs(&config, &repository.0, &directory).unwrap();
    let lock = fs::read_to_string(directory.join(LOCK)).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/source-v2")
        .join(LOCK);
    if std::env::var_os("ACME_UPDATE_SOURCE_FIXTURES").is_some() {
        fs::write(&fixture, &lock).unwrap();
    }
    assert_eq!(lock, fs::read_to_string(fixture).unwrap());
}

fn review_config(triggers: &str) -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(&shared_config::with_settings(
        include_str!("fixtures/factory-no-release.toml"),
        &format!(
            r#"[acme.modules.review]
enabled = true
triggers = [{triggers}]
max_findings = 10
timeout_minutes = 10

[acme.modules.review.engine]
provider = "copilot"
inference_token_secret = "REVIEW_TOKEN"
max_ai_credits_per_run = 2000
"#
        ),
    ))
    .unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config.modules.intake.disable();
    config.modules.build_cloud.disable();
    config
}

fn job<'a>(lock: &'a str, name: &str) -> &'a str {
    let (_, body) = lock.split_once(&format!("\n  {name}:\n")).expect(name);
    let end = body
        .match_indices("\n  ")
        .find(|(index, _)| !body[index + 3..].starts_with([' ', '#', '\n']))
        .map_or(body.len(), |(index, _)| index);
    &body[..end]
}

#[test]
#[ignore = "requires installed gh-aw v1.4.8 and actionlint; run just prove-compilation"]
fn pinned_compiler_isolates_review_publication() {
    const LOCK: &str = ".github/workflows/acme-review.lock.yml";
    for triggers in [
        r#""pr_opened", "on_demand""#,
        r#""pr_opened""#,
        r#""on_demand""#,
    ] {
        let repository = Workspace::new();
        let config = review_config(triggers);
        let review = repository.0.join("review");
        compile_agent_workflows(&config, &repository.0, &review).unwrap();
        let lock = fs::read_to_string(review.join(LOCK)).unwrap();

        assert!(!lock.contains("issues: write"), "{triggers}");
        assert!(!lock.contains("contents: write"), "{triggers}");
        assert_eq!(lock.matches("pull-requests: write").count(), 1);
        assert!(lock.contains("cancel-in-progress: false"));

        let artifact = "name: acme-review-snapshot-${{ github.run_id }}";
        assert!(job(&lock, "snapshot").contains(artifact));
        let agent = job(&lock, "agent");
        let order = [
            artifact,
            "name: Verify the snapshot manifest",
            "name: Recheck authorization and captured head",
            "name: Execute GitHub Copilot CLI",
        ]
        .map(|step| agent.find(step).expect(step));
        assert!(order.is_sorted(), "{order:?}");
        assert!(agent.contains("needs.snapshot.outputs.eligible == 'true'"));
        assert!(!agent.contains("name: Checkout repository"));

        let publisher = job(&lock, "publish_review");
        assert!(publisher.contains("pull-requests: write"));
        assert!(publisher.contains("needs.detection.result == 'success'"));
        assert!(publisher.contains("needs.agent.result == 'success'"));
        // The compiler does not give this job access to snapshot outputs.
        assert!(!publisher.contains("needs.snapshot"));
        assert!(
            publisher.find(artifact).expect("snapshot download")
                < publisher.find("name: Publish validated comments").unwrap()
        );

        if triggers.contains(',') {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/source-v2")
                .join(LOCK);
            if std::env::var_os("ACME_UPDATE_SOURCE_FIXTURES").is_some() {
                fs::write(&fixture, &lock).unwrap();
            }
            assert!(
                lock == fs::read_to_string(fixture).unwrap(),
                "the stored review lock is stale; refresh the source fixtures"
            );
        }
    }
}
