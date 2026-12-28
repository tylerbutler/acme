use acme::config as config_types;
use acme::render::{TemplateInputs, build_render_plan, build_render_plan_with_catalog};
use acme::{ConfigBinding, FactoryConfig, ModuleAsset, builtin_modules};

#[path = "support/ci.rs"]
mod ci_fixture;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");

fn config() -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(FACTORY).unwrap();
    env!("CARGO_PKG_VERSION").clone_into(&mut config.version);
    config
}

#[test]
fn active_dependency_conflicts_fail_planning_in_any_catalog_order() {
    let config = config();
    let mut catalog = builtin_modules().to_vec();
    for (name, version) in [("ci", "=1.2.3"), ("ruleset", "=2.0.0")] {
        let module = catalog
            .iter_mut()
            .find(|module| module.manifest().unwrap().name == name)
            .unwrap();
        module.manifest_toml = Box::leak(
            format!(
                "{}\n[dependencies]\nexample = '{version}'\n",
                module.manifest_toml
            )
            .into_boxed_str(),
        );
    }
    let first = build_render_plan_with_catalog(&config, &catalog).unwrap_err();
    catalog.reverse();
    let second = build_render_plan_with_catalog(&config, &catalog).unwrap_err();
    assert_eq!(first, second);
    for detail in ["example", "ci =1.2.3", "ruleset =2.0.0"] {
        assert!(first.to_string().contains(detail), "{first}");
    }
}

#[test]
fn root_pin_must_match_the_running_version_in_both_planners() {
    let mut config = config();
    config.version = env!("CARGO_PKG_VERSION").to_owned();
    let plan = build_render_plan(&config).unwrap();
    assert_eq!(plan.acme_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        plan,
        build_render_plan_with_catalog(&config, builtin_modules()).unwrap()
    );

    for pin in [
        "0.0.1",
        "0.1.0",
        "99.0.0",
        "",
        "HEAD",
        "latest",
        "*",
        "^0.1.0",
        "~0.1.0",
        ">=0.1.0",
        "0.1",
        "v0.1.0",
        "00.1.0",
        "0.01.0",
        "0.1.00",
        " 0.1.0",
        "0.1.0 ",
        "0.1.0\n",
        "0.1.0-rc.1",
        "0.1.0+build",
    ] {
        config.version = pin.to_owned();
        for result in [
            build_render_plan(&config),
            build_render_plan_with_catalog(&config, builtin_modules()),
        ] {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("acme.version"), "{error}");
            if semver::Version::parse(pin).is_ok() {
                assert!(error.contains(env!("CARGO_PKG_VERSION")), "{error}");
            }
        }
    }
}

#[test]
fn explicit_generated_management_preserves_the_cli_plan() {
    let omitted = config();
    let explicit = FACTORY.replace(
        "[acme.modules.ci]",
        "[acme.modules.ci]\nmanagement = \"generated\"",
    );
    let mut explicit = FactoryConfig::from_toml(&explicit).unwrap();
    explicit.version = env!("CARGO_PKG_VERSION").into();
    assert_eq!(
        build_render_plan(&omitted).unwrap(),
        build_render_plan(&explicit).unwrap()
    );
}

#[test]
fn cli_existing_ci_uses_empty_inventory_and_literal_required_check_contexts() {
    let mut input = config();
    ci_fixture::management(
        input.modules.ci.as_mut().unwrap(),
        acme::config::CiManagement::Existing,
    );

    *ci_fixture::checks_mut(input.modules.ci.as_mut().unwrap()) =
        vec!["test".into(), "MSRV / Linux".into()];
    let plan = build_render_plan(&input).unwrap();
    assert!(plan.modules.iter().any(|module| module.name == "ci"));
    assert!(plan.outputs.iter().all(|output| !matches!(
        output.path,
        ".github/workflows/ci.yml" | ".github/actions/setup-rust/action.yml"
    )));
    let ruleset = plan
        .outputs
        .iter()
        .find(|output| output.path == ".github/rulesets/main.json")
        .unwrap();
    assert_eq!(
        ruleset.inputs,
        TemplateInputs::Ruleset {
            name: "main".to_owned(),
            target_ref: acme::config::RulesetTargetRef::RefsHeadsMain,
            required_checks: ["test", "MSRV / Linux"]
                .into_iter()
                .map(|context| acme::config::RequiredStatusCheckConfig {
                    context: context.to_owned(),
                    integration_id: (context == "CI").then_some(15368),
                })
                .collect(),
            bypass_actors: Vec::new(),
            required_linear_history: false,
            dismiss_stale_reviews_on_push: true,
            required_review_thread_resolution: true,
            required_approvals: 0,
            require_extra_approval_for_unattributed_changes: false,
        }
    );
}

#[test]
fn generated_mode_plans_ci_and_ruleset_without_filesystem_access() {
    let mut input = config();
    ci_fixture::management(
        input.modules.ci.as_mut().unwrap(),
        acme::config::CiManagement::Generated,
    );
    ci_fixture::steps(
        input.modules.ci.as_mut().unwrap(),
        &[
            ("Check formatting", "cargo fmt --all -- --check"),
            (
                "Run clippy",
                "cargo clippy --locked --all-targets --all-features -- -D warnings",
            ),
            ("Run tests", "cargo test --locked --all-features"),
            ("Build docs", "cargo doc --locked --no-deps --all-features"),
        ],
    );
    input.modules.intake.disable();
    input.modules.issue_forms = acme::config::Module::Absent;
    input.github = None;
    input.modules.build_cloud.disable();

    let plan = build_render_plan(&input).unwrap();
    let paths: Vec<_> = plan.outputs.iter().map(|output| output.path).collect();
    assert_eq!(
        paths,
        vec![
            ".github/actions/setup-rust/action.yml",
            ".github/labels.yml",
            ".github/rulesets/main.json",
            ".github/workflows/ci.yml",
        ]
    );
    assert!(plan.modules.iter().any(|module| module.name == "ci"));
    assert!(plan.modules.iter().any(|module| module.name == "ruleset"));
}

#[test]
fn library_existing_mode_selects_ci_with_empty_output_inventory_and_multiple_checks() {
    let mut input = config();
    ci_fixture::management(
        input.modules.ci.as_mut().unwrap(),
        acme::config::CiManagement::Existing,
    );

    *ci_fixture::checks_mut(input.modules.ci.as_mut().unwrap()) =
        vec!["CI".into(), "MSRV".into(), "Docs".into()];
    input.modules.intake.disable();
    input.modules.issue_forms = acme::config::Module::Absent;
    input.github = None;
    input.modules.build_cloud.disable();

    let plan = build_render_plan(&input).unwrap();
    assert!(
        plan.modules
            .iter()
            .any(|module| module.name == "ci" && module.provides.iter().any(|cap| cap == "ci"))
    );
    let paths: Vec<_> = plan.outputs.iter().map(|output| output.path).collect();
    assert_eq!(
        paths,
        vec![".github/labels.yml", ".github/rulesets/main.json"]
    );
    assert_eq!(
        plan.outputs
            .iter()
            .find(|output| output.module == "ruleset")
            .unwrap()
            .inputs,
        TemplateInputs::Ruleset {
            name: "main".to_owned(),
            target_ref: acme::config::RulesetTargetRef::RefsHeadsMain,
            required_checks: ["CI", "MSRV", "Docs"]
                .into_iter()
                .map(|context| acme::config::RequiredStatusCheckConfig {
                    context: context.to_owned(),
                    integration_id: (context == "CI").then_some(15368),
                })
                .collect(),
            bypass_actors: Vec::new(),
            required_linear_history: false,
            dismiss_stale_reviews_on_push: true,
            required_review_thread_resolution: true,
            required_approvals: 0,
            require_extra_approval_for_unattributed_changes: false,
        }
    );
}
#[test]
fn plan_is_stable_and_orders_modules_paths_and_template_inputs() {
    let config = config();
    let plan = build_render_plan(&config).unwrap();
    assert_eq!(plan, build_render_plan(&config).unwrap());
    let mut reversed = builtin_modules().to_vec();
    reversed.reverse();
    assert_eq!(
        plan,
        build_render_plan_with_catalog(&config, &reversed).unwrap()
    );
    assert_eq!(
        plan.modules
            .iter()
            .map(|module| module.name.as_str())
            .collect::<Vec<_>>(),
        ["ci", "issue-forms", "ruleset", "toolchain"]
    );
    assert_eq!(
        plan.outputs
            .iter()
            .map(|output| output.path)
            .collect::<Vec<_>>(),
        [
            ".github/ISSUE_TEMPLATE/bug.yml",
            ".github/ISSUE_TEMPLATE/config.yml",
            ".github/ISSUE_TEMPLATE/idea.yml",
            ".github/ISSUE_TEMPLATE/spec-request.yml",
            ".github/ISSUE_TEMPLATE/tracking.yml",
            ".github/actions/setup-rust/action.yml",
            ".github/labels.yml",
            ".github/rulesets/main.json",
            ".github/workflows/ci.yml",
        ]
    );
    assert_eq!(
        plan.external_stages
            .iter()
            .map(|stage| stage.name.as_str())
            .collect::<Vec<_>>(),
        ["build_cloud", "intake", "merge"]
    );
    let ci = plan.outputs.last().unwrap();
    assert_eq!(
        ci.template,
        include_bytes!("../modules/ci/assets/ci.yml.tmpl")
    );
    let TemplateInputs::Ci {
        required_check,
        steps,
        ..
    } = &ci.inputs
    else {
        panic!("CI workflow needs typed inputs");
    };
    assert_eq!(required_check, "CI");
    assert_eq!(steps.len(), 6);
    assert_eq!(steps[3].name, "Factory schema freshness");
    assert_eq!(
        steps[3].command,
        "cargo run --quiet --locked --bin generate-schema -- --check"
    );
    let fixture = include_str!("../modules/ci/assets/ci.yml");
    let fixture_commands: Vec<_> = fixture
        .lines()
        .filter_map(|line| line.strip_prefix("        run: "))
        .collect();
    let fixture_names: Vec<_> = fixture
        .lines()
        .filter_map(|line| line.strip_prefix("      - name: "))
        .collect();
    assert_eq!(
        steps
            .iter()
            .map(|step| step.command.as_str())
            .collect::<Vec<_>>(),
        fixture_commands
    );
    assert_eq!(
        steps
            .iter()
            .map(|step| step.name.as_str())
            .collect::<Vec<_>>(),
        fixture_names
    );
}

#[test]
fn mapped_fields_reach_only_their_template_inputs() {
    let mut config = config();
    config
        .modules
        .ci
        .as_mut()
        .unwrap()
        .steps_mut()
        .unwrap()
        .push(acme::config::CiStep {
            name: "Extra check".into(),
            command: "echo extra".into(),
        });
    config.modules.merge.as_mut().unwrap().required_approvals = 2;
    config
        .modules
        .merge
        .as_mut()
        .unwrap()
        .require_extra_approval_for_unattributed_changes = true;
    let plan = build_render_plan(&config).unwrap();
    let TemplateInputs::Ci {
        required_check,
        steps,
        ..
    } = &plan.outputs.last().unwrap().inputs
    else {
        panic!("missing CI inputs");
    };
    assert_eq!(required_check, "CI");
    assert_eq!(steps.last().unwrap().name, "Extra check");
    assert_eq!(steps.last().unwrap().command, "echo extra");
    let ruleset = plan
        .outputs
        .iter()
        .find(|output| output.module == "ruleset")
        .unwrap();
    assert_eq!(
        ruleset.inputs,
        TemplateInputs::Ruleset {
            name: "main".to_owned(),
            target_ref: acme::config::RulesetTargetRef::RefsHeadsMain,
            required_checks: vec![acme::config::RequiredStatusCheckConfig {
                context: "CI".to_owned(),
                integration_id: Some(15368),
            }],
            bypass_actors: Vec::new(),
            required_linear_history: false,
            dismiss_stale_reviews_on_push: true,
            required_review_thread_resolution: true,
            required_approvals: 2,
            require_extra_approval_for_unattributed_changes: true,
        }
    );
    assert!(
        plan.outputs
            .iter()
            .filter(|output| output.module != "ruleset"
                && output.module != "factory"
                && output.path != ".github/ISSUE_TEMPLATE/config.yml"
                && output.path != ".github/workflows/ci.yml")
            .all(|output| output.inputs == TemplateInputs::Static)
    );
}

#[test]
fn disabled_stages_have_no_outputs_or_capabilities() {
    let mut config = config();
    config.modules.intake.disable();
    assert!(build_render_plan(&config).is_ok());
    config.modules.build_cloud.disable();
    config.modules.issue_forms = acme::config::Module::Absent;
    config.github = None;
    let plan = build_render_plan(&config).unwrap();
    assert_eq!(plan.outputs.len(), 4);
    assert!(
        plan.outputs
            .iter()
            .all(|output| matches!(output.module.as_str(), "ci" | "ruleset" | "factory"))
    );
    config.modules.merge.disable();
    config.modules.ci.disable();
    assert!(build_render_plan(&config).unwrap().outputs.is_empty());
}

#[test]
fn missing_ambiguous_and_cyclic_stage_capabilities_fail() {
    let mut missing = builtin_modules().to_vec();
    missing[1].manifest_toml =
        "name='ci'\nneeds=['missing']\nprovides=['ci']\ngate='required-status-check'";
    assert!(
        build_render_plan_with_catalog(&config(), &missing)
            .unwrap_err()
            .to_string()
            .contains("missing")
    );

    let mut ambiguous = builtin_modules().to_vec();
    ambiguous[1].manifest_toml =
        "name='ci'\nneeds=[]\nprovides=['ci','issue-forms']\ngate='required-status-check'";
    assert!(
        build_render_plan_with_catalog(&config(), &ambiguous)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );

    let mut cycle = builtin_modules().to_vec();
    cycle[1].manifest_toml =
        "name='ci'\nneeds=['draft-pr']\nprovides=['ci']\ngate='required-status-check'";
    assert!(
        build_render_plan_with_catalog(&config(), &cycle)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );

    let mut self_cycle = builtin_modules().to_vec();
    self_cycle[1].manifest_toml =
        "name='ci'\nneeds=['ci']\nprovides=['ci']\ngate='required-status-check'";
    assert!(
        build_render_plan_with_catalog(&config(), &self_cycle)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
}

#[test]
fn manifest_dependencies_are_resolved_in_both_directions() {
    let mut catalog = builtin_modules().to_vec();
    catalog[1].manifest_toml =
        "name = 'ci'\nneeds = ['issue-forms']\nprovides = ['ci']\ngate = 'required-status-check'";
    let plan = build_render_plan_with_catalog(&config(), &catalog).unwrap();
    assert!(
        plan.modules
            .iter()
            .find(|module| module.name == "ci")
            .unwrap()
            .needs
            .contains(&"issue-forms".to_owned())
    );
    catalog[1].manifest_toml =
        "name = 'ci'\nneeds = ['draft-pr']\nprovides = ['ci']\ngate = 'required-status-check'";
    assert!(
        build_render_plan_with_catalog(&config(), &catalog)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
}

#[test]
fn unsupported_gates_and_bindings_fail() {
    let mut catalog = builtin_modules().to_vec();
    catalog[1].manifest_toml = "name = 'ci'\nneeds = []\nprovides = ['ci']\ngate = 'unimplemented'";
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
    catalog = builtin_modules().to_vec();
    catalog[1].binding = ConfigBinding::HumanMerge;
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
}

#[test]
fn invalid_ci_inputs_fail_before_a_plan_is_returned() {
    for checks in [
        vec![],
        vec!["CI".to_owned(), "CI".to_owned()],
        vec![String::new()],
    ] {
        let mut config = config();
        ci_fixture::management(
            config.modules.ci.as_mut().unwrap(),
            acme::config::CiManagement::Existing,
        );
        *ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()) =
            checks.into_iter().map(Into::into).collect();
        assert!(build_render_plan(&config).is_err());
    }
    let mut config = config();
    config.modules.ci.as_mut().unwrap().steps_mut().unwrap()[0]
        .name
        .clear();
    assert!(build_render_plan(&config).is_err());
}

#[test]
fn collisions_and_portably_unsafe_paths_fail() {
    macro_rules! rejects_paths {
        ($($path:literal),+ $(,)?) => {
            $({
                let mut catalog = builtin_modules().to_vec();
                catalog[1].assets = &[ModuleAsset { output_path: $path, contents: b"" }];
                assert!(build_render_plan_with_catalog(&config(), &catalog).is_err(), "{:?}", $path);
            })+
        };
    }
    rejects_paths!(
        "",
        "/absolute",
        "../escape",
        "a/../escape",
        "./file",
        "a//b",
        "a/",
        "C:/escape",
        r"a\b",
        "a\nb",
        ".git/config",
        ".github/workflows/ci.yml",
        ".github/workflows",
        ".github/workflows/ci.yml/child",
    );
}

#[test]
fn duplicate_missing_or_malformed_catalog_modules_fail() {
    let mut catalog = builtin_modules().to_vec();
    catalog.push(catalog[0]);
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
    assert!(build_render_plan_with_catalog(&config(), &[]).is_err());
    catalog[0].manifest_toml = "not valid TOML";
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
}

#[test]
fn required_ci_gate_cannot_be_bypassed_by_removing_declared_needs() {
    let mut config = config();
    config.modules.ci.disable();
    config.modules.build_cloud.disable();
    assert!(
        build_render_plan(&config)
            .unwrap_err()
            .to_string()
            .to_lowercase()
            .contains("ci")
    );
}

#[test]
fn external_gate_declarations_are_not_claimed_as_verified() {
    let plan = build_render_plan(&config()).unwrap();
    assert_eq!(plan.external_stages[0].gate, "owner-ready-for-agent");
    assert_eq!(plan.external_stages[1].gate, "issue-form");
    assert!(
        !plan
            .outputs
            .iter()
            .any(|output| output.path.contains("build-cloud") || output.path.contains("intake"))
    );
}

#[test]
fn supplied_catalog_cannot_claim_paths_outside_its_m2_inventory() {
    let mut catalog = builtin_modules().to_vec();
    catalog[1].assets = &[ModuleAsset {
        output_path: "AGENTS.md",
        contents: b"",
    }];
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
}

#[test]
fn supplied_catalog_must_include_all_assets_of_each_enabled_module() {
    let mut catalog = builtin_modules().to_vec();
    catalog[1].assets = &[];
    assert!(build_render_plan_with_catalog(&config(), &catalog).is_err());
}

#[test]
fn dependency_order_places_a_provider_before_its_consumer() {
    let mut catalog = builtin_modules().to_vec();
    catalog[1].manifest_toml =
        "name = 'ci'\nneeds = ['issue-forms']\nprovides = ['ci']\ngate = 'required-status-check'";
    let plan = build_render_plan_with_catalog(&config(), &catalog).unwrap();
    assert_eq!(
        plan.modules
            .iter()
            .map(|module| module.name.as_str())
            .collect::<Vec<_>>(),
        ["issue-forms", "ci", "ruleset", "toolchain"]
    );
}

#[test]
fn external_ci_provider_preserves_required_checks_in_ruleset_inputs() {
    let mut config = config();
    ci_fixture::management(
        config.modules.ci.as_mut().unwrap(),
        acme::config::CiManagement::Existing,
    );

    let plan = build_render_plan(&config).unwrap();
    assert!(!plan.outputs.iter().any(|output| output.module == "ci"));
    let ruleset = plan
        .outputs
        .iter()
        .find(|output| output.module == "ruleset")
        .unwrap();
    let TemplateInputs::Ruleset {
        required_checks, ..
    } = &ruleset.inputs
    else {
        panic!("missing ruleset inputs");
    };
    assert_eq!(
        required_checks
            .iter()
            .map(|check| check.context.as_str())
            .collect::<Vec<_>>(),
        ["CI"]
    );

    ci_fixture::checks_mut(config.modules.ci.as_mut().unwrap()).clear();
    assert!(build_render_plan(&config).is_err());
}
