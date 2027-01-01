//! Checks the sync rules in "Generation during sync" of spec 0032 against the real Trellis.
//!
//! `sync` is a model of the spec text. It is not the Acme implementation. If you change the
//! rules in the spec, change the model too.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PR: &str = ".github/workflows/trellis-pr.yml";
const PREPARE: &str = ".github/workflows/trellis-prepare.yml";
const PUBLISH: &str = ".github/workflows/trellis-publish.yml";
/// Trellis 1.10.0 generated this file. Later versions delete it.
const RETIRED: &str = ".github/workflows/trellis-release.yml";
const WORKFLOWS: [&str; 4] = [PR, PREPARE, PUBLISH, RETIRED];
const TOOL: &str = "github:tylerbutler/trellis";
const VERSION_KEY: &str = "  TRELLIS_VERSION: ";
const MAX_ACTIONS: usize = 4;

type Files = BTreeMap<&'static str, String>;

#[derive(Clone)]
struct Run {
    code: i32,
    stdout: String,
    files: Files,
}

/// Runs the required Trellis version and keeps each result.
struct Trellis {
    binary: PathBuf,
    version: String,
    root: PathBuf,
    runs: HashMap<(Files, bool), Run>,
}

impl Trellis {
    fn new(name: &str) -> Self {
        let manifest: toml::Table = fs::read_to_string("modules/release-intent/module.toml")
            .unwrap()
            .parse()
            .unwrap();
        let version = find(&manifest, "trellis")
            .expect("the module must pin Trellis")
            .trim_start_matches('=')
            .to_string();
        let tool = format!("{TOOL}@{version}");
        output(Command::new("mise").args(["install", &tool]));
        let directory = output(Command::new("mise").args(["where", &tool]));
        let root = std::env::temp_dir().join(format!("acme-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join(".github/workflows")).unwrap();
        output(Command::new("git").args(["init", "--quiet"]).arg(&root));
        Self {
            binary: Path::new(directory.trim()).join("trellis"),
            version,
            root,
            runs: HashMap::new(),
        }
    }

    fn pin(&self) -> String {
        format!("\"{TOOL}\" = \"{}\"\n", self.version)
    }

    fn run(&mut self, files: &Files, check: bool) -> Run {
        let key = (files.clone(), check);
        if let Some(run) = self.runs.get(&key) {
            return run.clone();
        }
        for path in WORKFLOWS {
            if !files.contains_key(path) && self.root.join(path).exists() {
                fs::remove_file(self.root.join(path)).unwrap();
            }
        }
        for (path, text) in files {
            fs::write(self.root.join(path), text).unwrap();
        }
        let mut command = Command::new(&self.binary);
        command.args(["ci", "generate"]).current_dir(&self.root);
        if check {
            command.arg("--check");
        }
        let result = command.output().unwrap();
        let mut after = files.clone();
        after.retain(|path, _| !WORKFLOWS.contains(path));
        for path in WORKFLOWS {
            if let Ok(text) = fs::read_to_string(self.root.join(path)) {
                after.insert(path, text);
            }
        }
        let run = Run {
            code: result.status.code().unwrap(),
            stdout: String::from_utf8(result.stdout).unwrap(),
            files: after,
        };
        self.runs.insert(key, run.clone());
        run
    }
}

impl Drop for Trellis {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn output(command: &mut Command) -> String {
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn find(table: &toml::Table, key: &str) -> Option<String> {
    table.iter().find_map(|(name, value)| match value {
        toml::Value::String(text) if name == key => Some(text.clone()),
        toml::Value::Table(child) => find(child, key),
        _ => None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Flag {
    ReleaseModule,
    PublishSelected,
    BaseSetting,
    BrokenSetting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Edit {
    ActionPin,
    LowerVersion,
    RaiseVersion,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interrupt {
    Never,
    AfterPin,
    AfterFirstFile,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Edit(&'static str, Edit),
    Delete(&'static str),
    Toggle(Flag),
    RemoveManagedOutput,
    StaleManagedSetting,
    Sync(Interrupt),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Done,
    BadConfig,
    ManualEdit(Vec<&'static str>),
    ToolError,
    Failed,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Project {
    files: Files,
    flags: BTreeSet<Flag>,
    record: Option<Files>,
    pending: bool,
    managed_output: bool,
    managed_setting: bool,
    edits: BTreeSet<(Edit, &'static str, String)>,
}

impl Project {
    fn new(flags: &[Flag]) -> Self {
        let mut project = Self {
            files: Files::from([(
                "mise.toml",
                "[tools]\ngleam = \"1.19.2\"\nerlang = \"28.1\"\nrebar = \"3.25.0\"\n".into(),
            )]),
            flags: flags.iter().copied().collect(),
            record: None,
            pending: false,
            managed_output: true,
            managed_setting: true,
            edits: BTreeSet::new(),
        };
        project.configure();
        project
    }

    fn configure(&mut self) {
        let on = |flag, text| if self.flags.contains(&flag) { text } else { "" };
        let text = format!(
            "name = \"demo\"\nversion = \"1.0.0\"\n\n[tools.trellis.ci]\n\
             workflows = [\"pr\", \"prepare\"{}]\n{}{}",
            on(Flag::PublishSelected, ", \"publish\""),
            on(Flag::BaseSetting, "base = \"trunk\"\n"),
            on(
                Flag::BrokenSetting,
                "\n[tools.trellis.ci.qualify]\nworkflow = \"missing.yml\"\n"
            ),
        );
        self.files.insert("gleam.toml", text);
    }

    /// Returns the workflows without the values that other tools can update.
    fn baseline(&self) -> Files {
        let normal = |line: &str| {
            if line.contains("uses: ") {
                line.split('@').next().unwrap().to_string()
            } else if line.starts_with(VERSION_KEY) {
                VERSION_KEY.to_string()
            } else {
                line.to_string()
            }
        };
        WORKFLOWS
            .into_iter()
            .filter_map(|path| Some((path, self.files.get(path)?)))
            .map(|(path, text)| {
                (
                    path,
                    text.lines().map(normal).collect::<Vec<_>>().join("\n"),
                )
            })
            .collect()
    }

    /// Returns `None` if the action changes nothing.
    fn act(&self, action: Action) -> Option<Self> {
        let mut next = self.clone();
        match action {
            Action::Edit(path, edit) => {
                let mut lines: Vec<String> =
                    self.files.get(path)?.lines().map(Into::into).collect();
                for line in &mut lines {
                    if let Some(new) = change(line, edit).filter(|new| new != line) {
                        next.edits.insert((edit, path, new.clone()));
                        *line = new;
                    }
                }
                next.files.insert(path, lines.join("\n") + "\n");
            }
            Action::Delete(path) => {
                next.files.remove(path)?;
                next.edits.retain(|edit| edit.1 != path);
            }
            Action::Toggle(flag) => {
                if !next.flags.remove(&flag) {
                    next.flags.insert(flag);
                }
                next.configure();
            }
            Action::RemoveManagedOutput => next.managed_output = false,
            Action::StaleManagedSetting => next.managed_setting = false,
            Action::Sync(_) => unreachable!("sync is not a user edit"),
        }
        (next != *self).then_some(next)
    }

    fn sync_check_passes(&self, trellis: &Trellis) -> bool {
        !self.pending
            && self.managed_output
            && self.managed_setting
            && self.files["mise.toml"].contains(&trellis.pin())
            && self.record == Some(self.baseline())
    }
}

fn change(line: &str, edit: Edit) -> Option<String> {
    match edit {
        Edit::ActionPin => {
            let (action, _) = line.split_once("actions/checkout@")?;
            Some(format!("{action}actions/checkout@{} # v8", "b".repeat(40)))
        }
        Edit::LowerVersion => line
            .starts_with(VERSION_KEY)
            .then(|| format!("{VERSION_KEY}\"0.0.1\"")),
        Edit::RaiseVersion => line
            .starts_with(VERSION_KEY)
            .then(|| format!("{VERSION_KEY}\"999.0.0\"")),
        Edit::Other => (line.contains("runs-on:") && !line.ends_with("# edited"))
            .then(|| format!("{line} # edited")),
    }
}

/// Follows the steps in the spec.
fn sync(trellis: &mut Trellis, project: &Project, interrupt: Interrupt) -> (Project, Outcome) {
    let mut next = project.clone();
    if project.flags.contains(&Flag::ReleaseModule)
        && !project.flags.contains(&Flag::PublishSelected)
    {
        return (next, Outcome::BadConfig);
    }
    let baseline = project.baseline();
    let recorded = project.record.clone().unwrap_or_default();
    let changed: Vec<&str> = baseline
        .iter()
        .filter(|(path, text)| recorded.get(*path) != Some(text))
        .map(|(path, _)| *path)
        .collect();
    let check = trellis.run(&project.files, true);
    if !matches!(check.code, 0 | 1) {
        return (next, Outcome::ToolError);
    }
    if !changed.is_empty() {
        let edited: Vec<&str> = changed
            .into_iter()
            .filter(|path| check.stdout.contains(path))
            .collect();
        if !edited.is_empty() {
            return (next, Outcome::ManualEdit(edited));
        }
    }
    if project.sync_check_passes(trellis) && check.code == 0 {
        return (next, Outcome::Done);
    }
    next.record = Some(baseline);
    next.pending = true;
    let pin = trellis.pin();
    let mise = next.files.get_mut("mise.toml").unwrap();
    if !mise.contains(&pin) {
        mise.push_str(&pin);
    }
    next.managed_output = true;
    next.managed_setting = true;
    if interrupt == Interrupt::AfterPin {
        return (next, Outcome::Interrupted);
    }
    let check = trellis.run(&next.files, true);
    if !matches!(check.code, 0 | 1) {
        return (next, Outcome::ToolError);
    }
    if check.code == 1 {
        let generated = trellis.run(&next.files, false);
        if interrupt == Interrupt::AfterFirstFile {
            let first = WORKFLOWS
                .into_iter()
                .find(|path| generated.files.get(path) != next.files.get(path));
            if let Some(path) = first {
                match generated.files.get(path) {
                    Some(text) => next.files.insert(path, text.clone()),
                    None => next.files.remove(path),
                };
            }
            return (next, Outcome::Interrupted);
        }
        next.files = generated.files;
        if generated.code != 0 {
            return (next, Outcome::Failed);
        }
        match trellis.run(&next.files, true).code {
            0 => {}
            1 => return (next, Outcome::Failed),
            _ => return (next, Outcome::ToolError),
        }
    }
    next.record = Some(next.baseline());
    next.pending = false;
    (next, Outcome::Done)
}

/// Returns the rule that this sync breaks.
fn broken_rule(
    trellis: &mut Trellis,
    before: &Project,
    after: &Project,
    outcome: &Outcome,
) -> Option<&'static str> {
    if (!before.flags.contains(&Flag::ReleaseModule)
        || before.flags.contains(&Flag::PublishSelected))
        && !matches!(trellis.run(&before.files, true).code, 0 | 1)
        && (after != before || *outcome != Outcome::ToolError)
    {
        return Some("a preflight tool error must stop sync before any write");
    }
    let edited = before.edits.iter().any(|edit| edit.0 == Edit::Other);
    if edited && after != before {
        return Some("sync must not write when a workflow has a manual edit");
    }
    let lost = before.edits.iter().any(|(edit, path, line)| {
        *edit == Edit::ActionPin
            && after
                .files
                .get(path)
                .is_some_and(|text| !text.lines().any(|other| other == line))
    });
    if lost {
        return Some("sync must keep an updated action pin");
    }
    match outcome {
        Outcome::ManualEdit(paths) if !edited && !before.pending => {
            let recorded = before.record.as_ref();
            paths
                .iter()
                .any(|path| recorded.is_some_and(|record| record.contains_key(path)))
                .then_some("sync must not report an edit that nobody made")
        }
        Outcome::Failed | Outcome::Interrupted => {
            if after.sync_check_passes(trellis) {
                return Some("sync --check must fail after a failed sync");
            }
            if *outcome == Outcome::Interrupted {
                let check = trellis.run(&after.files, true);
                let recoverable = check.code == 0
                    || (check.code == 1 && trellis.run(&after.files, false).code == 0);
                if recoverable {
                    let (recovered, result) = sync(trellis, after, Interrupt::Never);
                    if result != Outcome::Done
                        || recovered.pending
                        || !recovered.sync_check_passes(trellis)
                    {
                        return Some("a recoverable interrupted sync must complete on retry");
                    }
                }
            }
            None
        }
        Outcome::Done => {
            let again = sync(trellis, after, Interrupt::Never);
            (!after.managed_output
                || !after.managed_setting
                || !after.sync_check_passes(trellis)
                || again != (after.clone(), Outcome::Done))
                .then_some("a second sync must be clean")
        }
        _ => None,
    }
}

fn actions() -> Vec<Action> {
    let mut actions = Vec::new();
    for path in [PR, PREPARE, PUBLISH] {
        for edit in [
            Edit::ActionPin,
            Edit::LowerVersion,
            Edit::RaiseVersion,
            Edit::Other,
        ] {
            actions.push(Action::Edit(path, edit));
        }
        actions.push(Action::Delete(path));
    }
    actions.extend(
        [
            Flag::ReleaseModule,
            Flag::PublishSelected,
            Flag::BaseSetting,
            Flag::BrokenSetting,
        ]
        .map(Action::Toggle),
    );
    actions.extend([Action::RemoveManagedOutput, Action::StaleManagedSetting]);
    actions.extend(
        [
            Interrupt::Never,
            Interrupt::AfterPin,
            Interrupt::AfterFirstFile,
        ]
        .map(Action::Sync),
    );
    actions
}

#[test]
#[ignore = "requires mise and the pinned Trellis; run just prove-trellis-sync"]
fn every_short_sequence_follows_the_rules() {
    let mut trellis = Trellis::new("sync-rules");
    let both = [Flag::ReleaseModule, Flag::PublishSelected];
    let mut unrecorded = Project::new(&both);
    unrecorded.files = trellis.run(&unrecorded.files, false).files;
    let (synced, outcome) = sync(&mut trellis, &unrecorded, Interrupt::Never);
    assert_eq!(outcome, Outcome::Done);
    let broken = synced.act(Action::Toggle(Flag::BrokenSetting)).unwrap();
    assert_eq!(
        sync(&mut trellis, &broken, Interrupt::Never),
        (broken, Outcome::ToolError)
    );
    for action in [Action::RemoveManagedOutput, Action::StaleManagedSetting] {
        let stale = synced.act(action).unwrap();
        let (repaired, outcome) = sync(&mut trellis, &stale, Interrupt::Never);
        assert_eq!(outcome, Outcome::Done);
        assert!(repaired.managed_output && repaired.managed_setting);
        assert!(repaired.sync_check_passes(&trellis));
        assert_eq!(
            sync(&mut trellis, &repaired, Interrupt::Never),
            (repaired, Outcome::Done)
        );
    }
    for interrupt in [Interrupt::AfterPin, Interrupt::AfterFirstFile] {
        let (interrupted, outcome) = sync(&mut trellis, &Project::new(&both), interrupt);
        assert_eq!(outcome, Outcome::Interrupted);
        assert!(interrupted.pending);
        let (recovered, outcome) = sync(&mut trellis, &interrupted, Interrupt::Never);
        assert_eq!(outcome, Outcome::Done);
        assert!(!recovered.pending && recovered.sync_check_passes(&trellis));
    }
    let (extra_workflow, outcome) = sync(
        &mut trellis,
        &Project::new(&[Flag::PublishSelected]),
        Interrupt::Never,
    );
    assert_eq!(outcome, Outcome::Done);

    let mut queue: VecDeque<_> = [
        ("new project", Project::new(&both)),
        ("workflows without a record", unrecorded),
        ("synced project", synced),
        ("synced project without the release module", extra_workflow),
    ]
    .into_iter()
    .map(|(start, project)| (start, project, Vec::new()))
    .collect();
    let mut seen: HashSet<Project> = queue.iter().map(|entry| entry.1.clone()).collect();
    let actions = actions();
    // The shortest sequences come first, so the first failure is a short example.
    while let Some((start, project, steps)) = queue.pop_front() {
        for action in &actions {
            let mut steps = steps.clone();
            steps.push(*action);
            let next = if let Action::Sync(interrupt) = action {
                let (mut next, outcome) = sync(&mut trellis, &project, *interrupt);
                if let Some(rule) = broken_rule(&mut trellis, &project, &next, &outcome) {
                    panic!("{rule}\nstart: {start}\nactions: {steps:#?}\nresult: {outcome:?}");
                }
                let files = &next.files;
                next.edits.retain(|(_, path, line)| {
                    files
                        .get(path)
                        .is_some_and(|text| text.lines().any(|other| other == line))
                });
                next
            } else if let Some(next) = project.act(*action) {
                next
            } else {
                continue;
            };
            if steps.len() < MAX_ACTIONS && seen.insert(next.clone()) {
                queue.push_back((start, next, steps));
            }
        }
    }
}

/// Returns edits of one line: no line, more text, other numbers and other commit hashes.
fn line_edits(line: &str) -> Vec<Option<String>> {
    let mut edits = vec![None, Some(format!("{line} # edited"))];
    let mut start = 0;
    while let Some(offset) = line[start..].find(|c: char| c.is_ascii_digit()) {
        let from = start + offset;
        let length = line[from..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(line.len() - from);
        let to = from + length;
        if let Ok(number) = line[from..to].parse::<u64>() {
            for other in [number.checked_add(1), number.checked_sub(1)] {
                edits.extend(
                    other.map(|other| Some(format!("{}{other}{}", &line[..from], &line[to..]))),
                );
            }
        }
        start = to;
    }
    for word in line.split(|c: char| !c.is_ascii_hexdigit()) {
        if word.len() == 40 {
            edits.push(Some(line.replace(word, &"b".repeat(40))));
        }
    }
    edits
}

#[test]
#[ignore = "requires mise and the pinned Trellis; run just prove-trellis-sync"]
fn trellis_keeps_every_edit_that_its_check_accepts() {
    let mut trellis = Trellis::new("line-edits");
    for pinned in [false, true] {
        let mut project = Project::new(&[Flag::PublishSelected]);
        if pinned {
            let pin = trellis.pin();
            project.files.get_mut("mise.toml").unwrap().push_str(&pin);
        }
        let files = trellis.run(&project.files, false).files;
        let mut accepted = 0;
        for path in [PR, PREPARE, PUBLISH] {
            let lines: Vec<&str> = files[path].lines().collect();
            for (index, line) in lines.iter().enumerate() {
                for edit in line_edits(line) {
                    let mut text: Vec<&str> = lines.clone();
                    match &edit {
                        Some(new) => text[index] = new,
                        None => {
                            text.remove(index);
                        }
                    }
                    let mut edited = files.clone();
                    edited.insert(path, text.join("\n") + "\n");
                    if trellis.run(&edited, true).code != 0 {
                        continue;
                    }
                    accepted += 1;
                    let after = trellis.run(&edited, false);
                    // The spec permits Trellis to replace this value.
                    assert!(
                        line.starts_with(VERSION_KEY) || (after.code == 0 && after.files == edited),
                        "Trellis accepts this edit, then discards it: {path}: {line} -> {edit:?}"
                    );
                }
            }
        }
        assert!(accepted > 0, "the test must include accepted edits");
    }
}
