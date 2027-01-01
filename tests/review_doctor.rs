use acme::{
    DoctorReport, FactoryConfig, GitHubError, GitHubMethod, GitHubTransport, run_doctor,
    run_doctor_fix, run_doctor_fix_with_compiled_inputs, run_doctor_with_compiled_inputs,
    supports_doctor_fix,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const PREFIX: &str = "repos/example/project";
const ALL_SETTINGS: &str = r#"
effort = "balanced"
min_severity = "medium"
custom_instructions_enabled = true
mcp_enabled = false
cross_repo_context_enabled = false
"#;

fn config(settings: &str, modules: &str) -> FactoryConfig {
    FactoryConfig::from_toml(&format!(
        r#"[acme]
schema_version = 2
version = "{}"
repository = "example/project"
{modules}
[acme.modules.review]
enabled = true
[acme.modules.review.reviewers.general]
implementation = "copilot_code_review"
{settings}
"#,
        env!("CARGO_PKG_VERSION"),
    ))
    .unwrap()
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            ".review-doctor-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname='sample'\nversion='0.1.0'\nedition='2024'\nrust-version='1.88'\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version=4\n[[package]]\nname='sample'\nversion='0.1.0'\n",
        )
        .unwrap();
        fs::write(
            root.join("rust-toolchain.toml"),
            "[toolchain]\nchannel='1.88'\ncomponents=['rustfmt','clippy']\n",
        )
        .unwrap();
        Self(root)
    }

    fn bytes(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn read(root: &Path, output: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for item in fs::read_dir(root).unwrap() {
                let path = item.unwrap().path();
                if path.is_dir() {
                    read(&path, output);
                } else {
                    output.insert(path.clone(), fs::read(path).unwrap());
                }
            }
        }
        let mut output = BTreeMap::new();
        read(&self.0, &mut output);
        output
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Stub {
    rulesets: Vec<Value>,
    details: Vec<Value>,
    settings: Result<Vec<Value>, GitHubError>,
    reads: RefCell<Vec<String>>,
}

impl Stub {
    fn matching() -> Self {
        Self {
            rulesets: vec![json!([{"id": 8, "name": "acme-review"}])],
            details: vec![json!({
                "id": 8,
                "name": "acme-review",
                "target": "branch",
                "enforcement": "active",
                "bypass_actors": [],
                "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
                "rules": [{
                    "type": "copilot_code_review",
                    "parameters": {"review_draft_pull_requests": false, "review_on_push": false}
                }]
            })],
            settings: Ok(vec![json!({
                "review_effort": {"configured": "balanced", "effective": "lite"},
                "available_review_efforts": ["lite", "balanced", "max", "adaptive"],
                "severity_filter": "low",
                "custom_instructions_enabled": true,
                "mcp_enabled": false,
                "cross_repo_context_enabled": false
            })]),
            reads: RefCell::new(Vec::new()),
        }
    }
}

impl GitHubTransport for Stub {
    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        self.reads.borrow_mut().push(endpoint.into());
        match endpoint.strip_prefix(PREFIX).unwrap() {
            "/rulesets?per_page=100&includes_parents=false" => Ok(self.rulesets.clone()),
            "/rulesets?per_page=100" => Ok(vec![json!([])]),
            "/rulesets/8" => Ok(self.details.clone()),
            "/copilot/code-review/settings" => self.settings.clone(),
            _ => Err(GitHubError::ApiFailure),
        }
    }

    fn write(&self, _: GitHubMethod, _: &str, _: &Value) -> Result<(), GitHubError> {
        panic!("doctor must not write to GitHub")
    }
}

fn review_passes(report: &DoctorReport) -> bool {
    let checks: Vec<_> = report
        .checks
        .iter()
        .filter(|check| check.id.starts_with("github.review."))
        .collect();
    !checks.is_empty() && checks.iter().all(|check| check.passed)
}

fn fails(report: &DoctorReport, id: &str) {
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.id == id && !check.passed),
        "{report}"
    );
}

#[test]
fn matching_review_checks_all_doctor_routes_without_writes() {
    for (modules, library) in [
        ("", false),
        (
            "[acme.modules.ci]\nenabled=true\nimplementation='rust'\nsteps=[{name='Tests',command='cargo test'}]\n",
            false,
        ),
        (
            "[acme.modules.ci]\nenabled=true\nimplementation='rust'\nsteps=[{name='Tests',command='cargo test'}]\n",
            true,
        ),
        (
            "[acme.modules.ci]\nenabled=true\nmanagement='existing'\nchecks=['Authored CI']\n[acme.modules.merge]\nenabled=true\nrequired_approvals=0\nrequire_extra_approval_for_unattributed_changes=false\n",
            false,
        ),
        (
            "[acme.modules.ci]\nenabled=true\nmanagement='existing'\nchecks=['Authored CI']\n[acme.modules.merge]\nenabled=true\nrequired_approvals=0\nrequire_extra_approval_for_unattributed_changes=false\n",
            true,
        ),
    ] {
        let config = config(ALL_SETTINGS, modules);
        let fixture = Fixture::new();
        if library {
            fs::remove_file(fixture.0.join("src/main.rs")).unwrap();
            fs::write(fixture.0.join("src/lib.rs"), "pub fn sample() {}\n").unwrap();
        }
        acme::render::sync_repository(&config, &fixture.0, false).unwrap();
        let before = fixture.bytes();
        for compiled in [false, true] {
            let github = Stub::matching();
            let report = if compiled {
                run_doctor_with_compiled_inputs(&config, &fixture.0, &github, None)
            } else {
                run_doctor(&config, &fixture.0, &github)
            };
            assert!(review_passes(&report), "{report}");
            assert!(
                report.checks.iter().any(|check| {
                    check.id == "local.module.review.config-binding" && check.passed
                }),
                "{report}"
            );
            assert!(
                report.checks.iter().any(|check| {
                    check.id.starts_with("local.asset.")
                        && check.id.contains("acme_review")
                        && check.passed
                }),
                "{report}"
            );
            assert_eq!(fixture.bytes(), before);
            assert!(
                github.reads.borrow().iter().any(|endpoint| {
                    endpoint == &format!("{PREFIX}/copilot/code-review/settings")
                })
            );
        }
    }
}

#[test]
fn generated_doctor_checks_only_selected_rendered_review_assets() {
    let modules = "[acme.modules.ci]\nenabled=true\nimplementation='rust'\nsteps=[{name='Tests',command='cargo test'}]\n";
    for automatic in [false, true] {
        let settings = if automatic {
            "review_drafts=true\nreview_on_push=true\n"
        } else {
            "automatic=false\n"
        };
        let config = config(settings, modules);
        let fixture = Fixture::new();
        acme::render::sync_repository(&config, &fixture.0, false).unwrap();
        let github = Stub::matching();
        let report = run_doctor(&config, &fixture.0, &github);
        let asset_checks: Vec<_> = report
            .checks
            .iter()
            .filter(|check| {
                check.id.starts_with("local.asset.") && check.id.contains("acme_review")
            })
            .collect();
        assert_eq!(asset_checks.len(), usize::from(automatic), "{report}");
        assert!(asset_checks.iter().all(|check| check.passed), "{report}");
        if automatic {
            fs::write(fixture.0.join(".github/rulesets/acme-review.json"), "{}\n").unwrap();
            let report = run_doctor(&config, &fixture.0, &github);
            assert!(
                report.checks.iter().any(|check| {
                    check.id.starts_with("local.asset.")
                        && check.id.contains("acme_review")
                        && !check.passed
                }),
                "{report}"
            );
        }
    }
}

#[test]
fn missing_and_duplicate_review_rulesets_fail() {
    let config = config(ALL_SETTINGS, "");
    let fixture = Fixture::new();
    for rulesets in [
        vec![json!([])],
        vec![
            json!([{"id": 8, "name": "acme-review"}]),
            json!([{"id": 9, "name": "acme-review"}]),
        ],
    ] {
        let mut github = Stub::matching();
        github.rulesets = rulesets;
        let report = run_doctor(&config, &fixture.0, &github);
        fails(&report, "github.review.ruleset.presence");
        assert!(
            !github
                .reads
                .borrow()
                .iter()
                .any(|path| path.ends_with("/8"))
        );
    }
}

#[test]
fn malformed_ruleset_responses_fail_without_remote_writes() {
    let fixture = Fixture::new();
    let config = config(ALL_SETTINGS, "");
    for rulesets in [vec![], vec![json!({})], vec![json!([null])]] {
        let mut github = Stub::matching();
        github.rulesets = rulesets;
        fails(
            &run_doctor(&config, &fixture.0, &github),
            "github.review.ruleset.list",
        );
    }
    for details in [vec![], vec![json!([])], vec![json!({}), json!({})]] {
        let mut github = Stub::matching();
        github.details = details;
        fails(
            &run_doctor(&config, &fixture.0, &github),
            "github.review.ruleset.details",
        );
    }
}

#[test]
fn changed_review_ruleset_structural_fields_fail() {
    let config = config(ALL_SETTINGS, "");
    let fixture = Fixture::new();
    for (field, changed) in [
        ("name", json!("another")),
        ("target", json!("tag")),
        ("enforcement", json!("disabled")),
        (
            "bypass_actors",
            json!([{"actor_id": 1, "actor_type": "Team", "bypass_mode": "always"}]),
        ),
        (
            "conditions",
            json!({"ref_name": {"include": ["refs/heads/main"], "exclude": []}}),
        ),
        ("rules", json!([])),
        (
            "rules",
            json!([{"type": "copilot_code_review", "parameters": {"review_draft_pull_requests": true, "review_on_push": false}}]),
        ),
        (
            "rules",
            json!([{"type": "copilot_code_review", "parameters": {"review_draft_pull_requests": false, "review_on_push": true}}]),
        ),
        (
            "rules",
            json!([{"type": "copilot_code_review", "parameters": {"review_draft_pull_requests": false, "review_on_push": false}}, {"type": "deletion"}]),
        ),
    ] {
        let mut github = Stub::matching();
        github.details[0][field] = changed;
        fails(
            &run_doctor(&config, &fixture.0, &github),
            &format!("github.review.ruleset.{field}"),
        );
    }
}

#[test]
fn each_changed_setting_fails_and_effort_never_uses_effective_value() {
    let config = config(ALL_SETTINGS, "");
    let fixture = Fixture::new();
    for (name, field, changed) in [
        (
            "effort",
            "review_effort",
            json!({"configured": "lite", "effective": "balanced"}),
        ),
        (
            "effort",
            "review_effort",
            json!({"configured": null, "effective": "balanced"}),
        ),
        ("min_severity", "severity_filter", json!("no_filter")),
        (
            "custom_instructions_enabled",
            "custom_instructions_enabled",
            json!(false),
        ),
        ("mcp_enabled", "mcp_enabled", json!(true)),
        (
            "cross_repo_context_enabled",
            "cross_repo_context_enabled",
            json!(true),
        ),
    ] {
        let mut github = Stub::matching();
        github.settings.as_mut().unwrap()[0][field] = changed;
        fails(
            &run_doctor(&config, &fixture.0, &github),
            &format!("github.review.settings.{name}"),
        );
    }
}

#[test]
fn omitted_settings_and_review_limits_are_each_unverified() {
    let fixture = Fixture::new();
    let report = run_doctor(&config("", ""), &fixture.0, &Stub::matching());
    assert!(review_passes(&report), "{report}");
    for suffix in [
        "settings.effort",
        "settings.min_severity",
        "settings.custom_instructions_enabled",
        "settings.mcp_enabled",
        "settings.cross_repo_context_enabled",
        "approvals",
        "access",
        "credits",
        "other-triggers",
    ] {
        assert!(
            report
                .unverified
                .iter()
                .any(|check| { check.id == format!("github.review.{suffix}") }),
            "{report}"
        );
    }
}

#[test]
fn invalid_or_unavailable_settings_fail_each_configured_setting() {
    let fixture = Fixture::new();
    for settings in [
        Err(GitHubError::PermissionDenied),
        Ok(vec![]),
        Ok(vec![json!({}), json!({})]),
        Ok(vec![json!({})]),
    ] {
        let mut github = Stub::matching();
        github.settings = settings;
        let report = run_doctor(&config(ALL_SETTINGS, ""), &fixture.0, &github);
        for name in [
            "effort",
            "min_severity",
            "custom_instructions_enabled",
            "mcp_enabled",
            "cross_repo_context_enabled",
        ] {
            fails(&report, &format!("github.review.settings.{name}"));
        }
    }
}

#[test]
fn automatic_false_requires_live_ruleset_absence_but_still_checks_settings() {
    let fixture = Fixture::new();
    let config = config(&format!("automatic = false\n{ALL_SETTINGS}"), "");
    for present in [false, true] {
        let mut github = Stub::matching();
        if !present {
            github.rulesets = vec![json!([])];
        }
        let report = run_doctor(&config, &fixture.0, &github);
        assert_eq!(review_passes(&report), !present, "{report}");
        assert!(
            report
                .checks
                .iter()
                .any(|check| { check.id == "github.review.settings.effort" && check.passed })
        );
        assert!(
            !github
                .reads
                .borrow()
                .iter()
                .any(|path| path.ends_with("/8"))
        );
    }
}

#[test]
fn disabled_and_omitted_review_do_not_access_review_settings() {
    let fixture = Fixture::new();
    for document in [
        "[acme]\nschema_version=2\nversion='0.17.0'\nrepository='example/project'\n[acme.modules]\n",
        "[acme]\nschema_version=2\nversion='0.17.0'\nrepository='example/project'\n[acme.modules.review]\nenabled=false\n",
    ] {
        let config = FactoryConfig::from_toml(document).unwrap();
        let github = Stub::matching();
        let report = run_doctor(&config, &fixture.0, &github);
        assert!(
            !report
                .checks
                .iter()
                .any(|check| check.id.starts_with("github.review."))
        );
        assert!(
            !report
                .unverified
                .iter()
                .any(|check| check.id.starts_with("github.review."))
        );
        assert!(
            !github
                .reads
                .borrow()
                .iter()
                .any(|path| path.contains("copilot"))
        );
    }
}

#[test]
fn fix_rejects_enabled_review_before_any_github_access() {
    struct NoGitHub;
    impl GitHubTransport for NoGitHub {
        fn get(&self, _: &str) -> Result<Vec<Value>, GitHubError> {
            panic!("enabled review must reject repair before GitHub access")
        }
        fn write(&self, _: GitHubMethod, _: &str, _: &Value) -> Result<(), GitHubError> {
            panic!("enabled review must never write to GitHub")
        }
    }
    let fixture = Fixture::new();
    for settings in [
        ALL_SETTINGS.to_string(),
        format!("automatic=false\n{ALL_SETTINGS}"),
    ] {
        let config = config(&settings, "");
        assert!(!supports_doctor_fix(&config, &fixture.0));
        for report in [
            run_doctor_fix(&config, &fixture.0, &NoGitHub, None),
            run_doctor_fix_with_compiled_inputs(&config, &fixture.0, &NoGitHub, None, None),
        ] {
            fails(&report, "repair.plan");
            assert!(report.checks[0].observed.contains("enabled review"));
        }
    }
}
