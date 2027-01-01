use acme::{ConfigBinding, FactoryConfig, builtin_modules};

const FACTORY: &str = include_str!("fixtures/factory-cargo-dist.toml");

#[test]
fn loads_all_builtin_manifests_and_expected_mappings() {
    let modules = builtin_modules();
    let config = FactoryConfig::from_toml(FACTORY).expect("factory fixture should load");
    let expected = [
        (
            "toolchain",
            "enabled-toolchain",
            ConfigBinding::ModuleSection("modules.toolchain"),
        ),
        (
            "ci",
            "required-status-check",
            ConfigBinding::ModuleSection("modules.ci"),
        ),
        ("ruleset", "human-merge", ConfigBinding::HumanMerge),
        (
            "issue-forms",
            "enabled-issue-forms",
            ConfigBinding::ModuleSection("modules.issue_forms"),
        ),
        (
            "github-release-execution",
            "human-merged-release-pr",
            ConfigBinding::ModuleSection("modules.release"),
        ),
        (
            "release_intent",
            "enabled-release-intent",
            ConfigBinding::ModuleSection("modules.release_intent"),
        ),
        (
            "spec-issues",
            "enabled-spec-issues",
            ConfigBinding::ModuleSection("modules.spec_issues"),
        ),
        (
            "next_build",
            "enabled-next-build",
            ConfigBinding::ModuleSection("modules.next_build"),
        ),
        (
            "agent_failure",
            "human-merge",
            ConfigBinding::ModuleSection("modules.agent_failure"),
        ),
        (
            "review",
            "enabled-review",
            ConfigBinding::ModuleSection("modules.review"),
        ),
    ];

    assert_eq!(modules.len(), expected.len());
    for (module, (name, gate, binding)) in modules.iter().zip(expected) {
        let manifest = module.manifest().expect("built-in manifest should load");

        assert_eq!(manifest.name, name);
        assert_eq!(manifest.gate, gate);
        assert_eq!(module.binding, binding);

        match module.binding {
            ConfigBinding::ModuleSection(section) => match section {
                "modules.ci" => assert!(config.modules.ci.enabled()),
                "modules.toolchain" => assert!(config.modules.toolchain.enabled()),
                "modules.issue_forms" => assert!(config.modules.issue_forms_enabled()),
                "modules.spec_issues" => assert!(!config.modules.spec_issues.enabled()),
                "modules.next_build" => assert!(!config.modules.next_build.enabled()),
                "modules.agent_failure" => assert!(!config.modules.agent_failure.enabled()),
                "modules.review" => assert!(!config.modules.review.enabled()),
                "modules.release" => assert!(config.modules.release.enabled()),
                "modules.release_intent" => {
                    assert!(config.modules.release_intent.as_ref().unwrap().enabled);
                }
                _ => panic!("unexpected module section: {section}"),
            },
            ConfigBinding::EnabledDependency(section) => {
                assert_eq!(section, "modules.intake");
                assert!(config.modules.intake.enabled());
                assert!(
                    acme::agent_catalog::agent_modules()[0]
                        .manifest()
                        .unwrap()
                        .needs
                        .contains(&manifest.name)
                );
            }
            ConfigBinding::HumanMerge => {
                assert!(config.modules.merge.enabled());
            }
        }
    }
}

const EXPECTED_ASSETS: &[(&str, &[u8])] = &[
    (
        ".github/workflows/ci.yml",
        include_bytes!("../modules/ci/assets/ci.yml").as_slice(),
    ),
    (
        ".github/actions/setup-rust/action.yml",
        include_bytes!("fixtures/source-v2/.github/actions/setup-rust/action.yml").as_slice(),
    ),
    (
        ".github/rulesets/main.json",
        include_bytes!("fixtures/source-v2/.github/rulesets/main.json").as_slice(),
    ),
    (
        ".github/ISSUE_TEMPLATE/idea.yml",
        include_bytes!("fixtures/source-v2/.github/ISSUE_TEMPLATE/idea.yml").as_slice(),
    ),
    (
        ".github/ISSUE_TEMPLATE/bug.yml",
        include_bytes!("fixtures/source-v2/.github/ISSUE_TEMPLATE/bug.yml").as_slice(),
    ),
    (
        ".github/ISSUE_TEMPLATE/spec-request.yml",
        include_bytes!("fixtures/source-v2/.github/ISSUE_TEMPLATE/spec-request.yml").as_slice(),
    ),
    (
        ".github/ISSUE_TEMPLATE/tracking.yml",
        include_bytes!("fixtures/source-v2/.github/ISSUE_TEMPLATE/tracking.yml").as_slice(),
    ),
    (
        ".github/workflows/acme-release.yml",
        include_bytes!("../modules/github-release-execution/assets/acme-release.yml").as_slice(),
    ),
    (
        ".github/acme/release.py",
        include_bytes!("../modules/github-release-execution/assets/release.py").as_slice(),
    ),
    (
        ".github/workflows/acme-release-check.yml",
        include_bytes!("../modules/github-release-execution/assets/acme-release-check.yml")
            .as_slice(),
    ),
    (
        ".github/workflows/acme-release-build.yml",
        include_bytes!("../modules/github-release-execution/assets/acme-release-build.yml")
            .as_slice(),
    ),
    (
        ".github/workflows/acme-publish-homebrew.yml",
        include_bytes!("../modules/github-release-execution/assets/acme-publish-homebrew.yml.tmpl")
            .as_slice(),
    ),
    (
        ".github/workflows/acme-release-status.yml",
        include_bytes!("../modules/github-release-execution/assets/acme-release-status.yml")
            .as_slice(),
    ),
    (
        "dist-workspace.toml",
        include_bytes!(
            "../modules/github-release-execution/assets/dist-workspace-coordinated.toml"
        )
        .as_slice(),
    ),
    (
        ".github/workflows/changelog-check.yml",
        include_bytes!("../modules/release-intent/assets/changelog-check-changie.yml.tmpl")
            .as_slice(),
    ),
    (
        ".github/workflows/release-intent.yml",
        include_bytes!("../modules/release-intent/assets/release-intent-changie.yml.tmpl")
            .as_slice(),
    ),
    (
        ".github/acme/link-changelog-prs.py",
        include_bytes!("../modules/release-intent/assets/link-changelog-prs.py").as_slice(),
    ),
    (
        ".github/workflows/acme-spec-issues.yml",
        include_bytes!("../modules/spec-issues/assets/workflow.yml.tmpl").as_slice(),
    ),
    (
        ".github/acme/spec-issues.py",
        include_bytes!("../modules/spec-issues/assets/spec-issues.py").as_slice(),
    ),
    (
        ".github/workflows/acme-next-build.yml",
        include_bytes!("../modules/next-build/assets/workflow.yml.tmpl").as_slice(),
    ),
    (
        ".github/acme/next-build.py",
        include_bytes!("../modules/next-build/assets/next-build.py").as_slice(),
    ),
    (
        ".github/workflows/acme-agent-failure.yml",
        include_bytes!("../modules/agent-failure/assets/workflow.yml.tmpl").as_slice(),
    ),
    (
        ".github/rulesets/acme-review.json",
        include_bytes!("../modules/review/assets/acme-review.json").as_slice(),
    ),
];

#[test]
fn catalog_declares_exact_fixture_inventory_and_embeds_matching_bytes() {
    let modules = builtin_modules();
    let assets: Vec<_> = modules.iter().flat_map(|module| module.assets).collect();

    assert_eq!(assets.len(), EXPECTED_ASSETS.len());
    for (asset, (path, contents)) in assets.iter().zip(EXPECTED_ASSETS.iter().copied()) {
        assert_eq!(asset.output_path, path);
        assert_eq!(asset.contents, contents);
    }
}
