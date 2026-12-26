use super::*;
use crate::ci_fixture;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const FACTORY: &str = include_str!("../fixtures/factory-no-release.toml");
const MANIFEST: &str = include_str!("../fixtures/rust-library/Cargo.toml");
const TOOLCHAIN: &str = include_str!("../fixtures/rust-library/rust-toolchain.toml");

fn config(profile: &str, mode: CiManagement) -> FactoryConfig {
    let mut config = FactoryConfig::from_toml(FACTORY).unwrap();
    config.profile = profile.into();
    ci_fixture::management(config.modules.ci.as_mut().unwrap(), mode);
    if profile == "library" {
        *config.modules.ci.as_mut().unwrap().commands_mut() = [
            "cargo fmt --all -- --check",
            "cargo clippy --locked --all-targets --all-features -- -D warnings",
            "cargo test --locked --all-features",
            "cargo doc --locked --no-deps --all-features",
        ]
        .map(str::to_owned)
        .into();
        *config.modules.ci.as_mut().unwrap().step_names_mut() =
            ["Fmt", "Clippy", "Tests", "Docs"].map(str::to_owned).into();
    }
    if mode == CiManagement::Existing {
        config.modules.ci.as_mut().unwrap().commands_mut().clear();
        config.modules.ci.as_mut().unwrap().step_names_mut().clear();
        *config.modules.ci.as_mut().unwrap().required_checks_mut() =
            vec!["CI Result".into(), "MSRV / Linux".into()];
    }
    config
}

#[test]
fn selects_only_supported_combinations_and_preserves_legacy_cli_commands() {
    for (profile, expected) in [("cli", Preset::RustCli), ("library", Preset::RustLibrary)] {
        assert_eq!(
            select(&config(profile, CiManagement::Generated)).unwrap(),
            expected
        );
    }
    let mut cli = config("cli", CiManagement::Generated);
    *cli.modules.ci.as_mut().unwrap().commands_mut() = vec!["a legacy project command".into()];
    *cli.modules.ci.as_mut().unwrap().step_names_mut() = vec!["Legacy".into()];
    assert_eq!(select(&cli).unwrap(), Preset::RustCli);
    for (profile, languages) in [
        ("unknown", vec!["rust"]),
        ("library", vec!["typescript"]),
        ("cli", vec!["rust", "rust"]),
        ("library", vec!["rust", "typescript"]),
        ("library", vec![]),
    ] {
        let mut input = config(profile, CiManagement::Generated);
        input.languages = languages.into_iter().map(str::to_owned).collect();
        assert!(select(&input).is_err());
    }
}

#[test]
fn gleam_library_checks_ci_implementation_and_library_guardrails() {
    let omitted_management = FACTORY
        .replace("profile = \"cli\"", "profile = \"library\"")
        .replace("languages = [\"rust\"]", "languages = [\"gleam\"]");
    let omitted = FactoryConfig::from_toml(&omitted_management).unwrap();
    assert!(select(&omitted).is_err());
    let mut input = config("library", CiManagement::Existing);
    input.languages = vec!["gleam".into()];
    assert!(select(&input).is_ok());
    ci_fixture::management(input.modules.ci.as_mut().unwrap(), CiManagement::Generated);
    let message = select(&input).unwrap_err().to_string();
    assert_eq!(message, "Rust CI implementation requires a Rust preset");
    input.profile = "cli".into();
    let message = select(&input).unwrap_err().to_string();
    assert!(message.contains("Gleam") && message.contains("library"));
    input.profile = "library".into();
    ci_fixture::management(input.modules.ci.as_mut().unwrap(), CiManagement::Existing);

    for edit in [
        |c: &mut FactoryConfig| *c.modules.ci.as_mut().unwrap().required_checks_mut() = vec![],
        |c: &mut FactoryConfig| {
            *c.modules.ci.as_mut().unwrap().required_checks_mut() = vec![" CI".into()];
        },
        |c: &mut FactoryConfig| {
            *c.modules.ci.as_mut().unwrap().required_checks_mut() = vec!["CI".into(), "CI".into()];
        },
        |c: &mut FactoryConfig| {
            *c.modules.ci.as_mut().unwrap().required_checks_mut() = vec!["CI\n".into()];
        },
        |c: &mut FactoryConfig| {
            c.modules
                .ci
                .as_mut()
                .unwrap()
                .commands_mut()
                .push("gleam test".into());
        },
        |c: &mut FactoryConfig| {
            c.modules
                .ci
                .as_mut()
                .unwrap()
                .step_names_mut()
                .push("test".into());
        },
        |c: &mut FactoryConfig| c.modules.ci.disable(),
        |c: &mut FactoryConfig| c.autonomy = "L4".into(),
        |c: &mut FactoryConfig| c.coordinator.automatic_dispatch = true,
        |c: &mut FactoryConfig| c.modules.merge.disable(),
        |c: &mut FactoryConfig| {
            c.modules.review = crate::config::ReviewModuleConfig {
                enabled: true,
                engine: None,
            }
            .into();
        },
    ] {
        let mut invalid = config("library", CiManagement::Existing);
        invalid.languages = vec!["gleam".into()];
        edit(&mut invalid);
        assert!(select(&invalid).is_err());
    }
    input.languages.push("rust".into());
    assert_eq!(select(&input).unwrap(), Preset::Mixed);
    input.languages = vec!["gleam".into(), "python".into()];
    assert!(select(&input).is_err());
    input.languages = vec!["gleam".into(), "gleam".into()];
    assert!(select(&input).is_err());
}

#[test]
fn validates_library_mode_and_exact_command_contract() {
    assert!(select(&config("library", CiManagement::Existing)).is_ok());
    assert!(select(&config("cli", CiManagement::Existing)).is_ok());
    for edit in [
        |c: &mut FactoryConfig| c.modules.ci.disable(),
        |c: &mut FactoryConfig| c.autonomy = "L4".into(),
        |c: &mut FactoryConfig| c.coordinator.automatic_dispatch = true,
        |c: &mut FactoryConfig| c.modules.merge.disable(),
        |c: &mut FactoryConfig| c.modules.merge.as_mut().unwrap().auto_merge = true,
        |c: &mut FactoryConfig| {
            c.modules.review = crate::config::ReviewModuleConfig {
                enabled: true,
                engine: None,
            }
            .into();
        },
    ] {
        let mut input = config("cli", CiManagement::Existing);
        edit(&mut input);
        assert!(select(&input).is_err());
    }
    for edit in [
        |c: &mut FactoryConfig| c.modules.ci.disable(),
        |c: &mut FactoryConfig| c.autonomy = "L4".into(),
        |c: &mut FactoryConfig| c.coordinator.automatic_dispatch = true,
        |c: &mut FactoryConfig| c.modules.merge.disable(),
        |c: &mut FactoryConfig| c.modules.merge.as_mut().unwrap().auto_merge = true,
        |c: &mut FactoryConfig| {
            c.modules.release =
                FactoryConfig::from_toml(include_str!("../fixtures/factory-cargo-dist.toml"))
                    .unwrap()
                    .modules
                    .release;
            c.languages = vec!["gleam".into()];
        },
    ] {
        let mut input = config("library", CiManagement::Existing);
        edit(&mut input);
        assert!(select(&input).is_err());
    }
    for commands in [
        vec![],
        vec!["cargo test"],
        vec![
            LIBRARY_COMMANDS[0],
            LIBRARY_COMMANDS[1],
            LIBRARY_COMMANDS[2],
            "cargo doc --locked --no-deps --all-features; echo unsafe",
        ],
        vec![
            LIBRARY_COMMANDS[1],
            LIBRARY_COMMANDS[0],
            LIBRARY_COMMANDS[2],
            LIBRARY_COMMANDS[3],
        ],
    ] {
        let mut input = config("library", CiManagement::Generated);
        *input.modules.ci.as_mut().unwrap().commands_mut() =
            commands.into_iter().map(str::to_owned).collect();
        assert!(select(&input).is_err());
    }
    let mut input = config("library", CiManagement::Generated);
    input.modules.ci.as_mut().unwrap().step_names_mut()[0] = " ".into();
    assert!(select(&input).is_err());
}

#[test]
fn existing_ci_requires_literal_distinct_contexts_and_no_commands_or_steps() {
    for checks in [
        vec![],
        vec![""],
        vec![" CI"],
        vec!["CI "],
        vec!["CI\nResult"],
        vec!["CI\u{7f}"],
        vec!["CI", "CI"],
    ] {
        let mut input = config("library", CiManagement::Existing);
        *input.modules.ci.as_mut().unwrap().required_checks_mut() =
            checks.into_iter().map(Into::into).collect();
        assert!(select(&input).is_err());
    }
    for steps in [false, true] {
        let mut input = config("library", CiManagement::Existing);
        if steps {
            input
                .modules
                .ci
                .as_mut()
                .unwrap()
                .step_names_mut()
                .push("Authored".into());
        } else {
            input
                .modules
                .ci
                .as_mut()
                .unwrap()
                .commands_mut()
                .push("cargo test".into());
        }
        assert!(select(&input).is_err());
    }
    let input = config("library", CiManagement::Existing);
    assert!(select(&input).is_ok());
    assert_eq!(
        input
            .modules
            .ci
            .as_ref()
            .unwrap()
            .required_checks()
            .iter()
            .map(super::super::config::RequiredCheck::as_str)
            .collect::<Vec<_>>(),
        ["CI Result", "MSRV / Linux"]
    );
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-library-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let workspace = Self(root);
        for (path, text) in [
            ("Cargo.toml", MANIFEST),
            (
                "Cargo.lock",
                include_str!("../fixtures/rust-library/Cargo.lock"),
            ),
            ("rust-toolchain.toml", TOOLCHAIN),
            (
                "src/lib.rs",
                include_str!("../fixtures/rust-library/src/lib.rs"),
            ),
            (
                "tests/value.rs",
                include_str!("../fixtures/rust-library/tests/value.rs"),
            ),
            (
                "examples/demo.rs",
                include_str!("../fixtures/rust-library/examples/demo.rs"),
            ),
            (
                "benches/measure/main.rs",
                include_str!("../fixtures/rust-library/benches/measure/main.rs"),
            ),
            (
                ".cargo/config.toml",
                include_str!("../fixtures/rust-library/.cargo/config.toml"),
            ),
        ] {
            workspace.write(path, text);
        }
        workspace
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn check(&self, valid: bool, message: &str) {
        let before = snapshot(&self.0);
        let result = preflight_library(&self.0);
        assert_eq!(result.is_ok(), valid, "{message}: {result:?}");
        assert_eq!(snapshot(&self.0), before, "{message}");
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let bytes = if metadata.is_symlink() {
                fs::read_link(&path)
                    .unwrap()
                    .to_string_lossy()
                    .as_bytes()
                    .to_vec()
            } else if metadata.is_dir() {
                visit(root, &path, files);
                Vec::new()
            } else if metadata.is_file() {
                fs::read(&path).unwrap()
            } else {
                b"special".to_vec()
            };
            files.insert(path.strip_prefix(root).unwrap().into(), bytes);
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

#[test]
fn captures_authored_toolchain_without_changing_project_or_reading_ci() {
    let workspace = Workspace::new();
    workspace.write(".github/workflows/ci.yml", "not a workflow: [");
    workspace.check(true, "target-shaped fixture");
    let inputs = preflight_library(&workspace.0).unwrap();
    assert_eq!(inputs.channel, "1.89");
    assert_eq!(
        inputs.components,
        ["rustfmt", "clippy", "llvm-tools-preview"]
    );
}

#[test]
fn rejects_unsupported_manifest_fields_and_layouts_without_writes() {
    for manifest in [
        MANIFEST.replace("name = \"library-fixture\"", "name = \"\""),
        MANIFEST.replace("version = \"0.1.0\"", "version.workspace = true"),
        MANIFEST.replace("edition = \"2024\"", "edition = \"2021\""),
        MANIFEST.replace("rust-version = \"1.87\"", "rust-version.workspace = true"),
        MANIFEST.replace(
            "rust-version = \"1.87\"",
            "workspace = \"..\"\nrust-version = \"1.87\"",
        ),
        format!("{MANIFEST}\n[workspace]\n"),
        format!("{MANIFEST}\n[dependencies]\nx = {{ path = \"../x\" }}\n"),
        format!("{MANIFEST}\n[target.'cfg(unix)'.dev-dependencies]\nx = {{ path = \"../x\" }}\n"),
        format!("{MANIFEST}\n[dependencies]\nx.workspace = true\n"),
        format!("{MANIFEST}\n[lib]\npath = \"../lib.rs\"\n"),
        format!("{MANIFEST}\n[lib]\nproc-macro = true\n"),
        format!("{MANIFEST}\n[lib]\ncrate-type = [\"cdylib\"]\n"),
        format!("{MANIFEST}\n[[bin]]\nname = \"binary\"\n"),
        format!("{MANIFEST}\n[[test]]\nname = \"escape\"\npath = \"../escape.rs\"\n"),
        MANIFEST.replace(
            "edition = \"2024\"",
            "edition = \"2024\"\nbuild = \"custom.rs\"",
        ),
        MANIFEST.replace("edition = \"2024\"", "edition = \"2024\"\nautolib = false"),
        MANIFEST.replace(
            "edition = \"2024\"",
            "edition = \"2024\"\nautoexamples = \"false\"",
        ),
    ] {
        let workspace = Workspace::new();
        workspace.write("Cargo.toml", &manifest);
        workspace.check(false, &manifest);
    }
    for path in [
        "src/main.rs",
        "src/bin/extra.rs",
        "build.rs",
        "rust-toolchain",
        ".cargo/config",
    ] {
        let workspace = Workspace::new();
        workspace.write(path, "unsupported");
        workspace.check(false, path);
    }
    for path in [
        "Cargo.toml",
        "src/lib.rs",
        "Cargo.lock",
        "rust-toolchain.toml",
    ] {
        let workspace = Workspace::new();
        fs::remove_file(workspace.0.join(path)).unwrap();
        workspace.check(false, path);
    }
    for (path, text) in [
        ("src/lib.rs", " \n"),
        ("Cargo.lock", "version = 3"),
        ("Cargo.lock", "["),
        ("Cargo.toml", "["),
    ] {
        let workspace = Workspace::new();
        workspace.write(path, text);
        workspace.check(false, path);
    }
}

#[test]
fn validates_literal_versions_and_bounded_toolchain() {
    for (channel, msrv, valid) in [
        ("1.89", "1.87", true),
        ("1.87.0", "1.87", true),
        ("1.85", "1.85.0", true),
        ("1.87.1", "1.87.2", false),
        ("1.89", "1.84", false),
        ("1.086", "1.85", false),
        ("1.89.00", "1.85", false),
        ("stable", "1.85", false),
        ("beta", "1.85", false),
        ("nightly-2026-01-01", "1.85", false),
        ("1.89", "^1.87", false),
        ("1.89 ", "1.87", false),
        ("2.0", "1.87", false),
        ("1.89", "1.87-beta", false),
        ("1.999999999999999999999", "1.85", false),
    ] {
        let workspace = Workspace::new();
        workspace.write("rust-toolchain.toml", &TOOLCHAIN.replace("1.89", channel));
        workspace.write("Cargo.toml", &MANIFEST.replace("1.87", msrv));
        workspace.check(valid, channel);
    }
    for toolchain in [
        TOOLCHAIN.replace("\"clippy\", ", ""),
        TOOLCHAIN.replace("\"llvm-tools-preview\"", "\"miri\""),
        TOOLCHAIN.replace("\"llvm-tools-preview\"", "\"clippy\""),
        format!("{TOOLCHAIN}\ntargets = [\"wasm32-unknown-unknown\"]"),
        format!("{TOOLCHAIN}\n[other]\n"),
        TOOLCHAIN.replace("\"minimal\"", "\"custom\""),
        TOOLCHAIN.replace("channel = \"1.89\"", "path = \"/tmp/toolchain\""),
    ] {
        let workspace = Workspace::new();
        workspace.write("rust-toolchain.toml", &toolchain);
        workspace.check(false, &toolchain);
    }
}

#[test]
fn bounds_cargo_config_without_executing_or_replacing_it() {
    for (text, valid) in [
        ("", true),
        ("[alias]\n[build]\n[net]\n[target]\n", true),
        ("[build]\njobs = 1\n[net]\nretry = 0", true),
        ("[build]\njobs = 0", false),
        ("[build]\njobs = \"2\"", false),
        ("[net]\nretry = -1", false),
        ("[alias]\nt = \"test --all\"", false),
        ("[alias]\nx = \"!touch bad\"", false),
        ("[build]\nrustc-wrapper = \"evil\"", false),
        ("[env]\nSECRET = \"value\"", false),
        (
            "[target.x86_64-unknown-linux-gnu]\nrunner = \"evil\"",
            false,
        ),
        ("[target.aarch64-apple-darwin]", false),
        ("[source.crates-io]\nreplace-with = \"local\"", false),
    ] {
        let workspace = Workspace::new();
        workspace.write(".cargo/config.toml", text);
        workspace.check(valid, text);
    }
    let workspace = Workspace::new();
    fs::remove_file(workspace.0.join(".cargo/config.toml")).unwrap();
    workspace.check(true, "absent config");
}

#[test]
fn ordinary_targets_honor_discovery_and_explicit_configuration() {
    let workspace = Workspace::new();
    workspace.write("examples/nested/main.rs", "mod helper; fn main() {}");
    workspace.write("examples/nested/helper.rs", "pub fn helper() {}");
    workspace.write("benches/flat.rs", "fn main() {}");
    workspace.check(true, "ordinary targets and helpers");
    for suffix in [
        "\n[[example]]\nname = \"missing\"\n",
        "\n[[example]]\nname = \"demo\"\n",
        "\n[[example]]\nname = \"../escape\"\n",
        "\n[[example]]\nname = \"demo\"\npath = \"../escape.rs\"\n",
        "\n[[example]]\nname = \"demo\"\nedition = \"2021\"\n",
    ] {
        let workspace = Workspace::new();
        workspace.write("Cargo.toml", &format!("{MANIFEST}{suffix}"));
        workspace.check(false, suffix);
    }
    for replacement in [
        "required-features = [\"missing\"]",
        "required-features = [\"demo\", \"demo\"]",
        "required-features = \"demo\"",
        "harness = \"false\"",
        "path = \"custom.rs\"",
    ] {
        let workspace = Workspace::new();
        workspace.write(
            "Cargo.toml",
            &MANIFEST.replace("required-features = [\"demo\"]", replacement),
        );
        workspace.check(false, replacement);
    }
    let workspace = Workspace::new();
    workspace.write("examples/demo/main.rs", "fn main() {}");
    workspace.check(false, "ambiguous automatic target");
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        &MANIFEST.replace(
            "edition = \"2024\"",
            "edition = \"2024\"\nautoexamples = false\nautobenches = false",
        ),
    );
    workspace.check(true, "explicit targets with discovery disabled");
    for (feature, valid) in [("optional_dep", true), ("dep:optional_dep", false)] {
        let workspace = Workspace::new();
        let manifest = MANIFEST.replace("[\"demo\"]", &format!("[\"{feature}\"]"));
        workspace.write("Cargo.toml", &format!("{manifest}\n[dependencies]\noptional_dep = {{ version = \"1\", optional = true }}\n"));
        workspace.check(valid, feature);
    }
    let workspace = Workspace::new();
    workspace.write(
        "Cargo.toml",
        &format!(
            "{}\n[dependencies]\noptional_dep = {{ version = \"1\", optional = true }}\n",
            MANIFEST
                .replace("default = []", "default = [\"dep:optional_dep\"]")
                .replace("[\"demo\"]", "[\"optional_dep\"]")
        ),
    );
    workspace.check(false, "dep: suppresses implicit feature");
}

#[cfg(unix)]
#[test]
fn rejects_unsafe_files_and_ancestors_without_following_them() {
    use std::os::unix::fs::symlink;
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "src/lib.rs",
        ".cargo/config.toml",
        "examples/demo.rs",
        "benches/measure/main.rs",
    ] {
        let workspace = Workspace::new();
        fs::remove_file(workspace.0.join(path)).unwrap();
        symlink("/nonexistent/acme-input", workspace.0.join(path)).unwrap();
        workspace.check(false, path);
    }
}

#[test]
fn rejects_local_dependency_overrides_and_workspace_lints() {
    for suffix in [
        "\n[patch.crates-io]\nx = { path = \"../x\" }\n",
        "\n[patch.'https://example.com/registry']\nx = { path = \"../x\" }\n",
        "\n[replace]\n'x:1.0.0' = { path = \"../x\" }\n",
        "\n[lints]\nworkspace = true\n",
    ] {
        let workspace = Workspace::new();
        workspace.write("Cargo.toml", &format!("{MANIFEST}{suffix}"));
        workspace.check(false, suffix);
    }
}

#[test]
fn rejects_malformed_v4_lockfile_structure() {
    for lock in [
        "version = 4\npackage = \"invalid\"\n",
        "version = 4\n[[package]]\nname = \"x\"\n",
        "version = 4\n[[package]]\nname = \"x\"\nversion = 1\n",
        "version = 4\n[[package]]\nname = \"x\"\nversion = \"1.0.0\"\ndependencies = [1]\n",
    ] {
        let workspace = Workspace::new();
        workspace.write("Cargo.lock", lock);
        workspace.check(false, lock);
    }
}

#[test]
fn collects_optional_build_dependency_features_with_dep_suppression() {
    for table in [
        "build-dependencies",
        "target.'cfg(unix)'.build-dependencies",
    ] {
        for suppressed in [false, true] {
            let workspace = Workspace::new();
            let manifest = MANIFEST.replace("[\"demo\"]", "[\"optional_build\"]");
            let manifest = if suppressed {
                manifest.replace("default = []", "default = [\"dep:optional_build\"]")
            } else {
                manifest
            };
            workspace.write("Cargo.toml", &format!("{manifest}\n[{table}]\noptional_build = {{ version = \"1\", optional = true }}\n"));
            workspace.check(!suppressed, table);
        }
    }
}

#[test]
fn existing_cli_preflight_accepts_scoped_trellis_layout_without_writes() {
    let workspace = cli_workspace();
    workspace.write("website/node_modules/ignored", "unrelated");
    let before = snapshot(&workspace.0);
    crate::presets::preflight_existing_cli(&workspace.0).unwrap();
    assert_eq!(snapshot(&workspace.0), before);
}

#[test]
fn existing_cli_preflight_rejects_unsupported_and_unsafe_inputs() {
    for (path, contents) in [
        (
            "Cargo.toml",
            cli_manifest().replace("name = \"trellis-gleam\"", "name = \"\""),
        ),
        (
            "Cargo.toml",
            cli_manifest().replace("edition = \"2024\"", "edition = \"2021\""),
        ),
        ("Cargo.toml", format!("{}\n[workspace]\n", cli_manifest())),
        (
            "Cargo.toml",
            format!(
                "{}\n[dependencies]\nx = {{ path = \"../x\" }}",
                cli_manifest()
            ),
        ),
        (
            "Cargo.toml",
            format!("{}\n[[bin]]\nname = \"../escape\"", cli_manifest()),
        ),
        (
            "Cargo.toml",
            format!(
                "{}\n[[bin]]\nname = \"trellis\"\npath = \"src/bin/trellis.rs\"",
                cli_manifest()
            ),
        ),
        (
            "Cargo.toml",
            cli_manifest().replace("build = \"build.rs\"", "build = \"../build.rs\""),
        ),
        ("Cargo.lock", "version = 3".to_owned()),
        (
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"\"".to_owned(),
        ),
        ("build.rs", " \n".to_owned()),
        ("src/bin/trellis.rs", " \n".to_owned()),
    ] {
        let workspace = cli_workspace();
        workspace.write(path, &contents);
        workspace.check_existing_cli(false, path);
    }

    let workspace = cli_workspace();
    fs::remove_file(workspace.0.join("src/bin/trellis.rs")).unwrap();
    workspace.check_existing_cli(false, "missing binary target");
}

#[test]
fn existing_cli_rejects_nonportable_target_paths_and_names() {
    let workspace = cli_workspace();
    workspace.write("C:/outside.rs", "fn main() {}\n");
    workspace.write(
        "Cargo.toml",
        &format!(
            "{}\n[[bin]]\nname = \"other\"\npath = \"C:/outside.rs\"\n",
            cli_manifest()
        ),
    );
    workspace.check_existing_cli(false, "drive-prefixed binary path");

    let workspace = cli_workspace();
    workspace.write("src/bin/unsafe:target.rs", "fn main() {}\n");
    workspace.write(
        "Cargo.toml",
        &format!("{}\n[[bin]]\nname = \"unsafe:target\"\n", cli_manifest()),
    );
    workspace.check_existing_cli(false, "colon in binary target name");
}

fn cli_manifest() -> String {
    "[package]\nname = \"trellis-gleam\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\nbuild = \"build.rs\"\n\n[[bin]]\nname = \"trellis\"\n\n[features]\ncli = []\n".to_owned()
}

fn cli_workspace() -> Workspace {
    let workspace = Workspace::new();
    for path in [
        "Cargo.lock",
        "rust-toolchain.toml",
        "src/lib.rs",
        "tests/value.rs",
        "examples/demo.rs",
        "benches/measure/main.rs",
        ".cargo/config.toml",
    ] {
        let _ = fs::remove_file(workspace.0.join(path));
    }
    for path in ["tests", "examples", "benches", ".cargo"] {
        let _ = fs::remove_dir_all(workspace.0.join(path));
    }
    workspace.write("Cargo.toml", &cli_manifest());
    workspace.write(
        "Cargo.lock",
        "version = 4\n[[package]]\nname = \"trellis-gleam\"\nversion = \"0.1.0\"\n",
    );
    workspace.write("src/bin/trellis.rs", "fn main() {}\n");
    workspace.write("build.rs", "fn main() {}\n");
    workspace.write("examples/demo.rs", "fn main() {}\n");
    workspace.write("examples/gleam-hex-release.yml", "name: release\n");
    workspace.write("tests/cli.rs", "#[test] fn works() {}\n");
    workspace.write("tests/common/mod.rs", "pub fn helper() {}\n");
    workspace.write("tests/fixtures/input.json", "{}\n");
    workspace.write("tests/snapshots/output.snap", "snapshot\n");
    workspace.write(".github/workflows/ci.yml", "authored bytes\n");
    workspace
}

impl Workspace {
    fn check_existing_cli(&self, valid: bool, message: &str) {
        let before = snapshot(&self.0);
        let result = crate::presets::preflight_existing_cli(&self.0);
        assert_eq!(result.is_ok(), valid, "{message}: {result:?}");
        assert_eq!(snapshot(&self.0), before, "{message}");
    }
}

#[test]
fn existing_cli_accepts_optional_companion_library_and_toolchain_files() {
    let workspace = cli_workspace();
    workspace.write(
        "Cargo.toml",
        &format!(
            "{}\n[lib]\npath = \"src/lib.rs\"\ncrate-type = [\"rlib\"]\n",
            cli_manifest()
        ),
    );
    workspace.write("src/lib.rs", "pub fn library() {}\n");
    workspace.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.88.2\"\n");
    workspace.check_existing_cli(true, "optional library and modern toolchain");

    fs::remove_file(workspace.0.join("rust-toolchain.toml")).unwrap();
    workspace.write("rust-toolchain", "stable\n");
    workspace.check_existing_cli(true, "legacy toolchain file");
}

#[test]
fn existing_cli_validates_explicit_targets_and_required_features() {
    let workspace = cli_workspace();
    workspace.write("examples/custom/demo.rs", "fn main() {}\n");
    workspace.write("tests/custom/fixture.rs", "#[test] fn fixture() {}\n");
    workspace.write(
        "Cargo.toml",
        &format!(
            "{}\n[[example]]\nname = \"demo\"\npath = \"examples/custom/demo.rs\"\nrequired-features = [\"cli\"]\n\n[[test]]\nname = \"fixture\"\npath = \"tests/custom/fixture.rs\"\n",
            cli_manifest()
        ),
    );
    workspace.check_existing_cli(true, "explicit targets");

    workspace.write(
        "Cargo.toml",
        &format!(
            "{}\n[[example]]\nname = \"demo\"\nrequired-features = [\"missing\"]\n",
            cli_manifest()
        ),
    );
    workspace.check_existing_cli(false, "unknown required feature");
}

#[test]
fn existing_cli_allows_uninterpreted_package_metadata() {
    let workspace = cli_workspace();
    workspace.write(
        "Cargo.toml",
        &format!("{}\n[package.metadata]\nworkspace = true\n", cli_manifest()),
    );
    workspace.check_existing_cli(true, "package metadata");
}

#[cfg(unix)]
#[test]
fn existing_cli_rejects_scoped_symlinks_but_does_not_walk_unrelated_trees() {
    use std::os::unix::fs::symlink;

    let workspace = cli_workspace();
    workspace.write("website/node_modules/ignored", "unrelated");
    symlink(
        "/nonexistent/acme-unrelated",
        workspace.0.join("website/node_modules/link"),
    )
    .unwrap();
    workspace.check_existing_cli(true, "unrelated symlink");

    let workspace = cli_workspace();
    symlink(
        "/nonexistent/acme-example",
        workspace.0.join("examples/release-link"),
    )
    .unwrap();
    workspace.check_existing_cli(false, "symlink in examples");

    for path in ["src/bin/trellis.rs", "tests/cli.rs"] {
        let workspace = cli_workspace();
        let path = workspace.0.join(path);
        fs::remove_file(&path).unwrap();
        symlink("/nonexistent/acme-scoped", path).unwrap();
        workspace.check_existing_cli(false, "symlink in scoped Rust inputs");
    }
}
#[cfg(unix)]
#[test]
fn rejects_unsafe_directories_and_nonregular_inputs() {
    use std::os::unix::fs::symlink;
    for path in ["src", ".cargo", "examples", "benches", "examples/helpers"] {
        let workspace = Workspace::new();
        let path = workspace.0.join(path);
        if path.exists() {
            fs::rename(&path, path.with_extension("saved")).unwrap();
        }
        symlink("/nonexistent/acme-directory", &path).unwrap();
        workspace.check(false, "symlink directory");
    }
    for path in ["Cargo.toml", "examples/demo.rs", ".cargo/config.toml"] {
        let workspace = Workspace::new();
        fs::remove_file(workspace.0.join(path)).unwrap();
        fs::create_dir(workspace.0.join(path)).unwrap();
        workspace.check(false, "directory in place of input");
    }
    let workspace = Workspace::new();
    fs::remove_file(workspace.0.join("Cargo.lock")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(workspace.0.join("Cargo.lock")).unwrap();
    workspace.check(false, "non-regular input");
}

#[test]
fn gleam_preflight_validates_and_normalizes_root() {
    let workspace = Workspace::new();
    workspace.write("gleam.toml", "");
    workspace.write(".github/workflows/ci.yml", "");
    assert!(preflight_gleam(&workspace.0).is_ok());
    assert!(
        preflight_gleam(Path::new(""))
            .unwrap_err()
            .to_string()
            .contains("existing directory")
    );
    assert!(
        preflight_gleam(&workspace.0.join("sub/.."))
            .unwrap_err()
            .to_string()
            .contains("parent (..)")
    );
    assert!(
        preflight_gleam(&workspace.0.join("gleam.toml"))
            .unwrap_err()
            .to_string()
            .contains("not a real directory")
    );
    assert!(
        preflight_gleam(&workspace.0.join("missing"))
            .unwrap_err()
            .to_string()
            .contains("existing directory")
    );
    #[cfg(unix)]
    {
        let link = workspace.0.join("linked-root");
        std::os::unix::fs::symlink(&workspace.0, &link).unwrap();
        assert!(
            preflight_gleam(&link)
                .unwrap_err()
                .to_string()
                .contains("symlink directory component")
        );
    }
}
