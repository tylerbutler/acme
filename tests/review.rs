use acme::FactoryConfig;
use acme::config::{ReviewEffort, ReviewSeverity, factory_schema};
use acme::render::{build_render_plan, review_ruleset, review_ruleset_bytes};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "support/native_project.rs"]
mod native_project;

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = PathBuf::from(format!(
            "target/review-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        native_project::rust_cli(&path);
        std::fs::create_dir(path.join("factory")).unwrap();
        std::fs::write(
            path.join("commit-types.json"),
            include_bytes!("../commit-types.json"),
        )
        .unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn run(&self, source: &str, args: &[&str]) -> Output {
        std::fs::write(self.0.join("factory/factory.toml"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_acme"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn render(&self, source: &str) -> BTreeMap<PathBuf, Vec<u8>> {
        let output = self.run(source, &["render", "--output", "rendered"]);
        succeeds(&output);
        let rendered = self.0.join("rendered");
        let bytes = tree(&rendered);
        std::fs::remove_dir_all(rendered).unwrap();
        bytes
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn succeeds(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, bytes: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, bytes);
            } else {
                bytes.insert(
                    path.strip_prefix(root).unwrap().into(),
                    std::fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut bytes = BTreeMap::new();
    visit(root, root, &mut bytes);
    bytes
}

fn root() -> String {
    format!(
        "[acme]\nschema_version = 2\nversion = \"{}\"\nrepository = \"tylerbutler/acme\"\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn review(settings: &str) -> String {
    format!(
        "{}\n[acme.modules.review]\nenabled = true\n\
         [acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\n{settings}",
        root()
    )
}

fn assert_contract(input: &str, valid: bool) -> Option<FactoryConfig> {
    let parsed = FactoryConfig::from_toml(input);
    assert_eq!(parsed.is_ok(), valid, "{parsed:?}\n{input}");
    let raw: toml::Value = toml::from_str(input).unwrap();
    let validator = jsonschema::validator_for(&factory_schema().to_value()).unwrap();
    assert_eq!(
        validator.is_valid(&serde_json::to_value(raw).unwrap()),
        valid,
        "schema disagrees:\n{input}"
    );
    parsed.ok()
}

#[test]
fn review_defaults_and_optional_settings_preserve_presence() {
    let config = assert_contract(&review(""), true).unwrap();
    let reviewer = &config.modules.review.active().unwrap().reviewers["general"];
    assert!(reviewer.automatic);
    assert!(!reviewer.review_drafts);
    assert!(!reviewer.review_on_push);
    assert_eq!(reviewer.effort, None);
    assert_eq!(reviewer.min_severity, None);
    assert_eq!(reviewer.custom_instructions_enabled, None);
    assert_eq!(reviewer.mcp_enabled, None);
    assert_eq!(reviewer.cross_repo_context_enabled, None);
    let settings = "effort = \"adaptive\"\nmin_severity = \"high\"\n\
        custom_instructions_enabled = false\nmcp_enabled = true\ncross_repo_context_enabled = false\n";
    let config = assert_contract(&review(settings), true).unwrap();
    let reviewer = &config.modules.review.active().unwrap().reviewers["general"];
    assert_eq!(reviewer.effort, Some(ReviewEffort::Adaptive));
    assert_eq!(reviewer.min_severity, Some(ReviewSeverity::High));
    assert_eq!(reviewer.custom_instructions_enabled, Some(false));
    assert_eq!(reviewer.mcp_enabled, Some(true));
    assert_eq!(reviewer.cross_repo_context_enabled, Some(false));
    for effort in ["lite", "balanced", "max", "adaptive"] {
        assert_contract(&review(&format!("effort = \"{effort}\"\n")), true);
    }
    for severity in ["low", "medium", "high"] {
        assert_contract(&review(&format!("min_severity = \"{severity}\"\n")), true);
    }
}

#[test]
fn review_contract_rejects_invalid_names_and_repository_wide_duplicates() {
    for name in ["a", "0", "a-b-0", &"a".repeat(32)] {
        assert_contract(
            &review("").replace("reviewers.general", &format!("reviewers.{name}")),
            true,
        );
    }
    for name in ["", "General", "-a", "a-", "a_b", "é", &"a".repeat(33)] {
        assert_contract(
            &review("").replace("reviewers.general", &format!("reviewers.\"{name}\"")),
            false,
        );
    }
    assert_contract(
        &format!("{}\n[acme.modules.review]\nenabled = true\n", root()),
        false,
    );
    assert_contract(
        &format!(
            "{}\n[acme.modules.review.reviewers.second]\nimplementation = \"copilot_code_review\"\n",
            review("")
        ),
        false,
    );
    assert_contract(
        &review("").replace("enabled = true", "enabled = false"),
        true,
    );
    assert_contract(
        &format!(
            "{}\n[acme.modules.review]\nenabled = false\nreviewers = {{}}\n",
            root()
        ),
        true,
    );
}

#[test]
fn review_contract_rejects_other_implementations_models_and_invalid_settings() {
    for setting in [
        "skill = \"review\"",
        "triggers = [\"pr_opened\"]",
        "max_findings = 10",
        "timeout_minutes = 10",
        "enabled = false",
        "engine = { provider = \"copilot\" }",
        "model = \"gpt-6.2-sol\"",
        "engine = { model = \"gpt-6.2-sol\" }",
        "effort = \"extreme\"",
        "min_severity = \"critical\"",
        "automatic = \"true\"",
        "mcp_enabled = \"false\"",
        "automatic = false\nreview_drafts = true",
        "automatic = false\nreview_on_push = true",
    ] {
        assert_contract(&review(setting), false);
    }
    for setting in [
        "model = \"gpt-6.2-sol\"",
        "engine = { model = \"gpt-6.2-sol\" }",
    ] {
        let error = FactoryConfig::from_toml(&review(setting))
            .unwrap_err()
            .to_string();
        assert!(error.contains("effort"), "{error}");
    }
    assert_contract(&review("").replace("copilot_code_review", "gh_aw"), false);
    assert_contract(
        &review("").replace("implementation = \"copilot_code_review\"", ""),
        false,
    );
    assert_contract(&review("automatic = false"), true);
}

#[test]
fn review_inventory_is_optional_and_independent_of_merge() {
    let mut document: toml::Value =
        toml::from_str(include_str!("fixtures/factory-no-release.toml")).unwrap();
    document["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    let base = toml::to_string(&document).unwrap();
    let base_config = FactoryConfig::from_toml(&base).unwrap();
    let base_plan = build_render_plan(&base_config).unwrap();
    for disabled in [
        "enabled = false",
        "enabled = false\nreviewers = {}",
        "enabled = false\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"",
    ] {
        let config =
            FactoryConfig::from_toml(&format!("{base}\n[acme.modules.review]\n{disabled}\n"))
                .unwrap();
        assert_eq!(build_render_plan(&config).unwrap(), base_plan);
    }
    let enabled = "\n[acme.modules.review]\nenabled = true\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\n";
    for merge in [true, false] {
        let mut config = FactoryConfig::from_toml(&format!("{base}{enabled}")).unwrap();
        if !merge {
            config.modules.merge.disable();
        }
        let plan = build_render_plan(&config).unwrap();
        let review_output = plan
            .outputs
            .iter()
            .filter(|output| output.module == "review")
            .collect::<Vec<_>>();
        assert_eq!(review_output.len(), 1);
        assert_eq!(review_output[0].path, ".github/rulesets/acme-review.json");
        config.modules.review.disable();
        let without = build_render_plan(&config).unwrap();
        assert_eq!(
            plan.outputs
                .into_iter()
                .filter(|output| output.module != "review")
                .collect::<Vec<_>>(),
            without.outputs
        );
    }
    let config = FactoryConfig::from_toml(&format!("{base}{enabled}automatic = false\n")).unwrap();
    let plan = build_render_plan(&config).unwrap();
    assert_eq!(plan.outputs, base_plan.outputs);
}

#[test]
fn review_ruleset_contains_only_automatic_review_controls_and_renders_deterministically() {
    let config = FactoryConfig::from_toml(&review(
        "review_drafts = true\nreview_on_push = true\neffort = \"max\"\nmcp_enabled = true\n",
    ))
    .unwrap();
    let reviewer = &config.modules.review.active().unwrap().reviewers["general"];
    let expected = serde_json::json!({
        "name": "acme-review", "target": "branch", "enforcement": "active",
        "bypass_actors": [],
        "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
        "rules": [{
            "type": "copilot_code_review",
            "parameters": {"review_draft_pull_requests": true, "review_on_push": true}
        }]
    });
    assert_eq!(review_ruleset(reviewer), expected);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&review_ruleset_bytes(reviewer)).unwrap(),
        expected
    );
    let workspace = Workspace::new();
    let destination = workspace.0.join("rendered");
    for _ in 0..2 {
        acme::render::render_to_directory_with_compiled_inputs(
            &config,
            &workspace.0,
            &destination,
            None,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(destination.join(".github/rulesets/acme-review.json")).unwrap(),
            review_ruleset_bytes(reviewer)
        );
        std::fs::remove_dir_all(&destination).unwrap();
    }
    let default_config = FactoryConfig::from_toml(&review("")).unwrap();
    let default_reviewer = &default_config.modules.review.active().unwrap().reviewers["general"];
    assert_eq!(
        review_ruleset_bytes(default_reviewer),
        include_bytes!("../modules/review/assets/acme-review.json")
    );
}

#[test]
fn cli_review_render_preserves_existing_bytes_with_and_without_merge() {
    let workspace = Workspace::new();
    let mut base: toml::Value =
        toml::from_str(include_str!("fixtures/factory-no-release.toml")).unwrap();
    base["acme"]["version"] = env!("CARGO_PKG_VERSION").into();
    for module in ["intake", "build_cloud", "toolchain"] {
        base["acme"]["modules"][module]["enabled"] = false.into();
    }
    for merge in [true, false] {
        base["acme"]["modules"]["merge"]["enabled"] = merge.into();
        let source = toml::to_string(&base).unwrap();
        let existing = workspace.render(&source);
        for settings in [
            "enabled = false",
            "enabled = false\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"",
            "enabled = true\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\nautomatic = false",
        ] {
            assert_eq!(
                workspace.render(&format!("{source}\n[acme.modules.review]\n{settings}\n")),
                existing
            );
        }
        let enabled = format!(
            "{source}\n[acme.modules.review]\nenabled = true\n[acme.modules.review.reviewers.general]\nimplementation = \"copilot_code_review\"\n"
        );
        let mut rendered = workspace.render(&enabled);
        assert_eq!(
            rendered
                .remove(Path::new(".github/rulesets/acme-review.json"))
                .unwrap(),
            include_bytes!("../modules/review/assets/acme-review.json")
        );
        assert_eq!(rendered, existing);
    }
}

#[test]
fn cli_review_sync_checks_ownership_and_removes_only_unchanged_review_output() {
    let workspace = Workspace::new();
    let main = "[acme.modules.merge]\nenabled = true\nrequired_approvals = 0\nrequire_extra_approval_for_unattributed_changes = false\n[acme.modules.ci]\nenabled = true\nmanagement = \"existing\"\nchecks = [\"CI\"]\n";
    let enabled = format!("{}\n{main}", review(""));
    let disabled = enabled.replace(
        "[acme.modules.review]\nenabled = true",
        "[acme.modules.review]\nenabled = false",
    );
    succeeds(&workspace.run(&enabled, &["sync"]));
    succeeds(&workspace.run(&enabled, &["sync", "--check"]));
    let main_path = workspace.0.join(".github/rulesets/main.json");
    let main_before = std::fs::read(&main_path).unwrap();
    let review_path = workspace.0.join(".github/rulesets/acme-review.json");
    let review_before = std::fs::read(&review_path).unwrap();
    let record_before = std::fs::read(workspace.0.join("factory/managed-files.json")).unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record_before).unwrap();
    assert!(record["entries"].as_array().unwrap().iter().any(|file| {
        file["module"] == "review" && file["path"] == ".github/rulesets/acme-review.json"
    }));
    let output = workspace.run(&disabled, &["sync", "--check"]);
    assert!(!output.status.success());
    assert_eq!(std::fs::read(&review_path).unwrap(), review_before);
    assert_eq!(
        std::fs::read(workspace.0.join("factory/managed-files.json")).unwrap(),
        record_before
    );
    std::fs::write(&review_path, b"project changes\n").unwrap();
    let output = workspace.run(&disabled, &["sync"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("acme-review.json"));
    assert_eq!(std::fs::read(&main_path).unwrap(), main_before);
    assert_eq!(
        std::fs::read(workspace.0.join("factory/managed-files.json")).unwrap(),
        record_before
    );
    std::fs::write(&review_path, &review_before).unwrap();
    let on_demand = enabled.replace(
        "implementation = \"copilot_code_review\"",
        "implementation = \"copilot_code_review\"\nautomatic = false",
    );
    succeeds(&workspace.run(&on_demand, &["sync"]));
    succeeds(&workspace.run(&on_demand, &["sync", "--check"]));
    assert!(!review_path.exists());
    assert_eq!(std::fs::read(&main_path).unwrap(), main_before);
    succeeds(&workspace.run(&enabled, &["sync"]));
    succeeds(&workspace.run(&disabled, &["sync"]));
    succeeds(&workspace.run(&disabled, &["sync", "--check"]));
    assert!(!review_path.exists());
    assert_eq!(std::fs::read(&main_path).unwrap(), main_before);
}
