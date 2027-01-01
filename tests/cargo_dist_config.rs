use acme::FactoryConfig;

const FACTORY: &str = include_str!("fixtures/factory-no-release.toml");

fn release_document(settings: &str) -> String {
    FACTORY.replace(
        "[acme.modules.release]\nenabled = false",
        &format!("[acme.modules.release]\n{settings}"),
    )
}

fn assert_parser_and_schema(document: &str, expected: bool) {
    let raw: toml::Value = toml::from_str(document).unwrap();
    let instance = serde_json::to_value(raw).unwrap();
    let schema = serde_json::to_value(acme::config::factory_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert_eq!(
        FactoryConfig::from_toml(document).is_ok(),
        expected,
        "{document}"
    );
    assert_eq!(validator.is_valid(&instance), expected, "{document}");
}

#[test]
fn cargo_dist_accepts_only_its_module_level_selection() {
    for enabled in [false, true] {
        let settings = format!("enabled = {enabled}\nimplementation = \"cargo_dist\"");
        let document = release_document(&settings);
        assert_parser_and_schema(&document, true);
        let config = FactoryConfig::from_toml(&document).unwrap();
        let normalized = serde_json::to_value(config.modules.release).unwrap();
        assert!(normalized.get("publication_enabled").is_none());
        assert!(normalized.get("targets").is_none());
    }
}

#[test]
fn cargo_dist_rejects_retired_fields_even_when_disabled_empty_or_wrongly_typed() {
    for enabled in [false, true] {
        let base = format!("enabled = {enabled}\nimplementation = \"cargo_dist\"");
        for retired in [
            "publication_enabled = false",
            "publication_enabled = true",
            "publication_enabled = \"false\"",
            "dist_config = \"existing\"",
            "dist_config = \"generated\"",
            "dist_config = false",
            "targets = []",
            "targets = [\"x86_64-unknown-linux-gnu\"]",
            "targets = false",
            "binary = \"demo\"",
            "binary = false",
            "include = []",
            "include = [\"LICENSE\"]",
            "include = false",
        ] {
            let document = release_document(&format!("{base}\n{retired}"));
            assert_parser_and_schema(&document, false);
            let error = FactoryConfig::from_toml(&document).unwrap_err().to_string();
            assert!(error.contains("retired"), "{error}");
            assert!(error.contains("remove"), "{error}");
            if retired.starts_with("publication_enabled") {
                assert!(error.contains("automatic_handoff_enabled"), "{error}");
                assert!(error.contains("manual"), "{error}");
            } else {
                assert!(error.contains("project-owned"), "{error}");
            }
        }
    }
}

#[test]
fn cargo_dist_handoff_setting_rejects_wrong_types_and_other_implementations() {
    for settings in [
        "enabled = false\nautomatic_handoff_enabled = true",
        "enabled = false\nimplementation = \"rust_coordinated\"\nautomatic_handoff_enabled = true",
        "enabled = false\nimplementation = \"trellis\"\nautomatic_handoff_enabled = true",
        "enabled = false\nimplementation = \"cargo_dist\"\nautomatic_handoff_enabled = \"false\"",
    ] {
        assert_parser_and_schema(&release_document(settings), false);
    }
}

#[test]
fn rust_coordinated_keeps_generated_binary_and_include_settings() {
    let document = release_document(
        "enabled = true\nimplementation = \"rust_coordinated\"\n[acme.modules.release.rust_coordinated]\nbinary = \"demo\"\ninclude = [\"LICENSE\"]\ncrates_io = false\ncargo_dist = \"generated\"",
    );
    assert_parser_and_schema(&document, true);
    let config = FactoryConfig::from_toml(&document).unwrap();
    assert_eq!(
        config
            .modules
            .release
            .rust_coordinated()
            .unwrap()
            .binary
            .as_ref()
            .unwrap()
            .as_str(),
        "demo"
    );
    assert_eq!(
        config
            .modules
            .release
            .rust_coordinated()
            .unwrap()
            .include
            .len(),
        1
    );
}

#[test]
fn cargo_dist_fixture_matches_parser_and_schema_after_migration() {
    let document = include_str!("fixtures/factory-cargo-dist.toml");
    assert_parser_and_schema(document, true);
}

#[test]
fn cargo_dist_macos_builder_is_optional_and_explicit() {
    let base = "enabled = true\nimplementation = \"cargo_dist\"";
    for (table, builder) in [
        ("", acme::config::MacosBuilder::CargoDist),
        (
            "\n[acme.modules.release.cargo_dist]\nmacos_builder = \"cargo-dist\"",
            acme::config::MacosBuilder::CargoDist,
        ),
        (
            "\n[acme.modules.release.cargo_dist]\nmacos_builder = \"zigbuild\"",
            acme::config::MacosBuilder::Zigbuild,
        ),
    ] {
        let document = release_document(&format!("{base}{table}"));
        assert_parser_and_schema(&document, true);
        let config = FactoryConfig::from_toml(&document).unwrap();
        assert_eq!(config.modules.release.macos_builder(), Some(builder));
    }
    for invalid in [
        "\n[acme.modules.release.cargo_dist]",
        "\n[acme.modules.release.cargo_dist]\nmacos_builder = \"xcode\"",
        "\n[acme.modules.release.cargo_dist]\nmacos_builder = \"zigbuild\"\nextra = true",
    ] {
        assert_parser_and_schema(&release_document(&format!("{base}{invalid}")), false);
    }
    assert_parser_and_schema(
        &release_document(
            "enabled = true\nimplementation = \"trellis_hex\"\n[acme.modules.release.trellis_hex]\n[acme.modules.release.cargo_dist]\nmacos_builder = \"zigbuild\"",
        ),
        false,
    );
}

#[test]
fn homebrew_app_settings_match_parser_and_schema() {
    let base =
        "enabled = true\nimplementation = \"cargo_dist\"\n[acme.modules.release.cargo_dist]\n";
    for (settings, valid) in [
        ("homebrew_publisher = \"cargo-dist\"", true),
        (
            "homebrew_publisher = \"github-app\"\napp_id_secret = \"APP_ID\"\napp_private_key_secret = \"APP_KEY\"",
            true,
        ),
        (
            "macos_builder = \"zigbuild\"\nhomebrew_publisher = \"github-app\"\napp_id_secret = \"APP_ID\"\napp_private_key_secret = \"APP_KEY\"",
            true,
        ),
        ("homebrew_publisher = \"other\"", false),
        ("homebrew_publisher = \"github-app\"", false),
        (
            "homebrew_publisher = \"github-app\"\napp_id_secret = \"APP_ID\"",
            false,
        ),
        (
            "homebrew_publisher = \"github-app\"\napp_private_key_secret = \"APP_KEY\"",
            false,
        ),
        (
            "homebrew_publisher = \"github-app\"\napp_id_secret = \"GITHUB_ID\"\napp_private_key_secret = \"APP_KEY\"",
            false,
        ),
        (
            "homebrew_publisher = \"github-app\"\napp_id_secret = \"APP_ID\"\napp_private_key_secret = \"bad-name\"",
            false,
        ),
        (
            "homebrew_publisher = \"cargo-dist\"\napp_id_secret = \"APP_ID\"",
            false,
        ),
        (
            "macos_builder = \"zigbuild\"\napp_private_key_secret = \"APP_KEY\"",
            false,
        ),
    ] {
        assert_parser_and_schema(&release_document(&format!("{base}{settings}")), valid);
    }
}
