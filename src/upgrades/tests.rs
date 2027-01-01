use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "../../tests/support/upgrade_fixture.rs"]
mod upgrade_fixture;

fn config(pin: &str) -> String {
    format!(
        "# shared document\n[other]\nvalue = 'kept' # comment\n\n\
         [acme]\nschema_version = 2\nversion = '{pin}' # approved pin\n\
         repository = 'owner/project'\nmodules = {{}}\n\n\
         [tail]\nvalue  =  42\n"
    )
}

fn conversion(input: &str, records: &str) -> Conversion {
    convert(
        input,
        &Version::new(0, 18, 0),
        &super::records(&[("test.toml", records)]).unwrap(),
    )
    .unwrap()
    .unwrap()
}

#[test]
fn bundled_records_are_valid_and_all_embedded() {
    records(BUNDLED).unwrap();
    let mut files: Vec<_> = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(
        files,
        BUNDLED
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect::<Vec<_>>()
    );
}

#[test]
fn each_record_boundary_has_a_full_example_that_upgrades() {
    let versions = ["0.14.0", "0.15.0", "0.16.0", "0.17.0"];
    let records = records(BUNDLED).unwrap();
    let mut boundaries: Vec<_> = records
        .iter()
        .map(|record| record.last_version.to_string())
        .collect();
    boundaries.dedup();
    assert_eq!(boundaries, versions);
    for version in versions {
        let result = convert(
            &upgrade_fixture::historical(version),
            &Version::new(0, 18, 0),
            &records,
        )
        .unwrap()
        .unwrap();
        let config = FactoryConfig::from_toml(&result.text).unwrap();
        assert_eq!(config.version, "0.18.0");
        assert!(result.lines.iter().any(|line| line.contains("gh-aw")));
    }
}

#[test]
fn structural_edits_preserve_foreign_blocks_and_kept_comments() {
    let input = "# foreign\r\n[foreign]\r\nvalue='keep'\r\n\
                 [acme]\r\nschema_version=2\r\nversion='0.14.0'\r\nrepository='owner/project'\r\n\
                 [acme.modules]\r\n\
                 # remove the whole table\r\n[acme.obsolete]\r\nvalue='remove'\r\n\
                 [foreign.child]\r\nvalue='keep'\r\n\
                 [acme.obsolete.child]\r\nvalue='remove'\r\n\
                 # keep this comment\r\n[acme.github]\r\n";
    let result = conversion(
        input,
        "last_version='0.14.0'\nsummary='test'\n[[change]]\nremove='obsolete'",
    );
    assert_eq!(
        result.text,
        input
            .replace("version='0.14.0'", "version=\"0.18.0\"")
            .replace(
                "# remove the whole table\r\n[acme.obsolete]\r\nvalue='remove'\r\n",
                ""
            )
            .replace("[acme.obsolete.child]\r\nvalue='remove'\r\n", "")
    );
}

#[test]
fn renames_move_values_and_tables_without_losing_kept_comments() {
    let input = "[acme]\n# keep the source comment\nold = { value = 'keep' } # keep inline\n\
                 # keep the sibling comment\nsibling = 3\n";
    let mut document: DocumentMut = input.parse().unwrap();
    let change = Change::try_from(RawChange {
        rename: Some("old".into()),
        to: Some("new".into()),
        ..RawChange::default()
    })
    .unwrap();
    apply_change(&mut document["acme"], &change, &mut Conversion::default()).unwrap();
    let text = document.to_string();
    assert!(text.contains("# keep the source comment"), "{text}");
    assert!(
        text.contains("new = { value = 'keep' } # keep inline"),
        "{text}"
    );
    assert!(
        text.contains("# keep the sibling comment\nsibling = 3"),
        "{text}"
    );
}

#[test]
fn replacement_preserves_key_comments_quotes_and_spacing() {
    let input = config("0.14.0").replace(
        "modules = {}",
        "modules = {}\n# keep this comment\n  'repository-alias'  =  'before' # keep inline",
    );
    let result = conversion(
        &input,
        "last_version='0.14.0'\nsummary='test'\n\
         [[change]]\nreplace='repository-alias'\nfrom='before'\nto='after'\n\
         [[change]]\nask='new-required'\nmessage='Choose the required setting.'",
    );
    assert!(
        result
            .text
            .contains("# keep this comment\n  'repository-alias'  =  \"after\" # keep inline"),
        "{}",
        result.text
    );
}

#[test]
fn pin_replacement_preserves_unrelated_bytes() {
    for ending in ["\n", "\r\n"] {
        let input = config("0.14.0").replace('\n', ending);
        let result = convert(&input, &Version::new(0, 18, 0), &records(BUNDLED).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(result.text, input.replace("'0.14.0'", "\"0.18.0\""));
    }
}

#[test]
fn operations_are_ordered_and_conditions_see_previous_changes() {
    let input = config("0.14.0").replace(
        "modules = {}",
        "modules = {}\nold = { value = 'before' }\n# removed comment\nobsolete = true",
    );
    let result = conversion(
        &input,
        r#"
last_version = "0.14.0"
summary = "Test operations"
[[change]]
rename = "old"
to = "new"
[[change]]
when = "new"
replace = "new.value"
from = "before"
to = "after"
[[change]]
remove = "obsolete"
[[change]]
when = "obsolete"
notice = "Must not appear"
[[change]]
remove = "new"
[[change]]
notice = "Review this behavior"
"#,
    );
    assert_eq!(
        result.text,
        config("0.14.0").replace("'0.14.0'", "\"0.18.0\"")
    );
    assert_eq!(result.lines.len(), 6);
    assert!(result.notices);
}

#[test]
fn rename_conflicts_and_invalid_outputs_fail_before_writes() {
    let input = config("0.14.0");
    for record in [
        r#"rename = "repository"
to = "version""#,
        r#"remove = "repository""#,
    ] {
        let records = records(&[(
            "test",
            &format!("last_version = '0.14.0'\nsummary = 'test'\n[[change]]\n{record}"),
        )])
        .unwrap();
        assert!(convert(&input, &Version::new(0, 18, 0), &records).is_err());
    }
    let invalid = input.replace("repository =", "unknown =");
    assert!(
        convert(
            &invalid,
            &Version::new(0, 18, 0),
            &records(BUNDLED).unwrap()
        )
        .is_err()
    );
}

#[test]
fn malformed_records_are_rejected() {
    for change in [
        "remove = 'x'\nunknown = true",
        "remove = 'x'\nnotice = 'y'",
        "remove = 'x'\nto = 'y'",
        "rename = 'x'",
        "rename = 'x'\nto = 'x.y'",
        "replace = 'x'\nfrom = 'a'",
        "ask = 'x'",
        "notice = ''",
        "remove = 'broken..path'",
    ] {
        let text = format!("last_version = '0.14.0'\nsummary = 'test'\n[[change]]\n{change}");
        assert!(records(&[("invalid", &text)]).is_err(), "{change}");
    }
    for prefix in [
        "last_version = 'not-a-version'",
        "last_version = '0.14.0-dev.1'",
        "last_version = '0.14.0'\nunknown = true",
        "last_version = '0.14.0'\nsummary = ''",
    ] {
        let text = format!("{prefix}\nsummary = 'test'\n[[change]]\nremove = 'x'");
        assert!(records(&[("invalid", &text)]).is_err());
    }
}

#[test]
fn records_sort_by_version_then_filename() {
    let record = |version, message| {
        format!("last_version = '{version}'\nsummary = 'test'\n[[change]]\nnotice = '{message}'")
    };
    let c = record("0.15.0", "third");
    let b = record("0.14.0", "second");
    let a = record("0.14.0", "first");
    let sorted = records(&[("c", &c), ("b", &b), ("a", &a)]).unwrap();
    let result = convert(&config("0.14.0"), &Version::new(0, 18, 0), &sorted)
        .unwrap()
        .unwrap();
    assert_eq!(
        &result.lines[1..],
        ["notice   first", "notice   second", "notice   third"]
    );
}

#[test]
fn numbered_dev_upgrades_include_the_previous_stable_boundary() {
    let input = config("0.18.0-dev.9").replace(
        "modules = {}",
        "modules = { issue_management = { enabled = false, report_issue = 1 } }",
    );
    let bundled = records(BUNDLED).unwrap();
    let target = Version::parse("0.18.0-dev.42").unwrap();
    let result = convert(&input, &target, &bundled).unwrap().unwrap();
    assert!(result.notices);
    assert!(result.lines.iter().any(|line| line.contains("gh-aw")));
    assert!(convert(&result.text, &target, &bundled).unwrap().is_none());
    assert!(
        convert(
            &result.text,
            &Version::parse("0.18.0-dev.9").unwrap(),
            &bundled
        )
        .is_err()
    );
}

#[test]
fn unsupported_versions_and_schemas_fail() {
    let bundled = records(BUNDLED).unwrap();
    for input in [
        config("0.13.0"),
        config("99.0.0"),
        config("not-semver"),
        config("0.14.0").replace("schema_version = 2", "schema_version = 1"),
    ] {
        assert!(convert(&input, &Version::new(0, 18, 0), &bundled).is_err());
    }
}

#[test]
fn structural_operations_handle_inline_dotted_and_header_tables() {
    let edit = |input: &str, raw| {
        let mut document: DocumentMut = input.parse().unwrap();
        apply_change(
            &mut document["acme"],
            &Change::try_from(raw).unwrap(),
            &mut Conversion::default(),
        )
        .unwrap();
        source::preserve(input, &document.to_string()).unwrap()
    };
    for remove in ["a", "b", "c"] {
        let input = "[acme]\nvalues = { a = 1, b = 2, c = 3 }\n";
        let output = edit(
            input,
            RawChange {
                remove: Some(format!("values.{remove}")),
                ..RawChange::default()
            },
        );
        let parsed: toml::Value = toml::from_str(&output).unwrap();
        assert!(parsed["acme"]["values"].get(remove).is_none());
        assert_eq!(parsed["acme"]["values"].as_table().unwrap().len(), 2);
    }
    let dotted = edit(
        "acme.parent.child = 1\n",
        RawChange {
            remove: Some("parent.child".into()),
            ..RawChange::default()
        },
    );
    let parsed: toml::Value = toml::from_str(&dotted).unwrap();
    assert!(parsed.get("acme").is_none());
    let input =
        "[acme.old]\r\nvalue='keep'\r\n[foreign]\r\nvalue='foreign'\r\n[acme.old.child]\nvalue=3\n";
    let output = edit(
        input,
        RawChange {
            rename: Some("old".into()),
            to: Some("new.parent".into()),
            ..RawChange::default()
        },
    );
    let parsed: toml::Value = toml::from_str(&output).unwrap();
    assert_eq!(
        parsed["acme"]["new"]["parent"]["child"]["value"].as_integer(),
        Some(3)
    );
    assert!(
        output.contains("[foreign]\r\nvalue='foreign'\r\n"),
        "{output}"
    );
    let output = edit(
        "[acme.old]\nvalue = 1\n",
        RawChange {
            replace: Some("old".into()),
            from: Some(toml::from_str("value=1").unwrap()),
            to: Some(toml::from_str("value=2").unwrap()),
            ..RawChange::default()
        },
    );
    let parsed: toml::Value = toml::from_str(&output).unwrap();
    assert_eq!(parsed["acme"]["old"]["value"].as_integer(), Some(2));
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "acme-upgrades-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn ask_writes_only_the_config_and_resume_is_normal_sync() {
    let workspace = Workspace::new();
    let path = workspace.0.join("approved.toml");
    let before = config("0.14.0").replace("repository = 'owner/project'\n", "");
    fs::write(&path, &before).unwrap();
    fs::write(workspace.0.join("unrelated"), "keep").unwrap();
    let record = records(&[(
        "test",
        "last_version = '0.14.0'\nsummary = 'test'\n[[change]]\n\
         ask = 'repository'\nmessage = 'Choose the GitHub repository.'",
    )])
    .unwrap();
    let target = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let upgrade = ConfigUpgrade {
        path: path.clone(),
        before: before.into_bytes(),
        conversion: convert(&fs::read_to_string(&path).unwrap(), &target, &record).unwrap(),
    };
    assert!(upgrade.needs_input());
    assert!(upgrade.to_string().contains("missing repository: Choose"));
    assert!(
        upgrade
            .apply(true)
            .unwrap_err()
            .to_string()
            .contains("upgrade pending")
    );
    assert_eq!(fs::read(&path).unwrap(), upgrade.before);
    assert!(
        upgrade
            .apply(false)
            .unwrap_err()
            .to_string()
            .contains("missing settings")
    );
    assert_eq!(fs::read_dir(&workspace.0).unwrap().count(), 2);
    assert_eq!(
        fs::read_to_string(workspace.0.join("unrelated")).unwrap(),
        "keep"
    );
    let text = fs::read_to_string(&path).unwrap();
    assert!(FactoryConfig::from_toml(&text).is_err());
    fs::write(
        &path,
        text.replace(
            "schema_version = 2",
            "schema_version = 2\nrepository = 'owner/project'",
        ),
    )
    .unwrap();
    let resumed = ConfigUpgrade::load(&path).unwrap();
    assert!(!resumed.is_pending());
    crate::render::sync_repository(&resumed.config().unwrap(), &workspace.0, false).unwrap();
    assert!(
        crate::render::sync_repository(&resumed.config().unwrap(), &workspace.0, true)
            .unwrap()
            .is_clean()
    );
}

#[test]
fn config_write_rejects_a_changed_snapshot() {
    let workspace = Workspace::new();
    let path = workspace.0.join("approved.toml");
    fs::write(&path, config("0.14.0")).unwrap();
    let upgrade = ConfigUpgrade::load(&path).unwrap();
    fs::write(&path, "changed").unwrap();
    assert!(
        upgrade
            .write()
            .unwrap_err()
            .to_string()
            .contains("changed during sync")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed");
}
