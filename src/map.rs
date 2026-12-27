mod mermaid;

use crate::cli::MapFormat;
use acme::config::{CiImplementation, CiManagement, ModulesConfig, ReleaseImplementation};
use acme::manifest::ModuleMap;
use acme::{FactoryConfig, ModuleManifest};
use clap::builder::styling::{AnsiColor, Style};
use std::fmt::Write;
use std::io::{self, IsTerminal};
use std::path::Path;

// Use the order of work, not the order in which the planner resolves dependencies.
const LAYOUT: &[(&str, &str, &str)] = &[
    ("Issues", "issue-forms", "Issue forms"),
    ("Issues", "intake", "Intake"),
    ("Issues", "issue-management", "Issue management"),
    ("Issues", "spec", "Spec"),
    ("Issues", "build_cloud", "Build-cloud"),
    ("Development", "build_local", "Build-local"),
    ("Development", "ci", "CI"),
    ("Development", "review", "Review"),
    ("Development", "holdout", "Holdout"),
    ("Development", "merge", "Merge"),
    ("Release", "release_intent", "Release intent"),
    ("Release", "github-release-execution", "Release"),
    ("Operations", "ops", "Ops"),
];

struct Entry<'a> {
    group: &'static str,
    label: &'static str,
    key: String,
    active: Option<(&'a ModuleManifest, Row)>,
}

pub fn run(
    path: &Path,
    format: MapFormat,
    all: bool,
    details: bool,
    module: Option<&str>,
) -> Result<(), String> {
    let config = FactoryConfig::load(path).map_err(|error| error.to_string())?;
    let manifests = acme::render::configured_modules(&config).map_err(|error| error.to_string())?;
    let mut entries = Vec::new();
    for &(group, name, label) in LAYOUT {
        let key = match name {
            "github-release-execution" => "release".to_owned(),
            _ => name.replace('-', "_"),
        };
        if module.is_some_and(|filter| {
            filter != name && !filter.replace([' ', '-'], "_").eq_ignore_ascii_case(&key)
        }) {
            continue;
        }
        let active = match manifests.iter().find(|manifest| manifest.name == name) {
            Some(manifest) => Some((manifest, Row::new(&config.modules, manifest)?)),
            None if all || module.is_some() => None,
            None => continue,
        };
        entries.push(Entry {
            group,
            label,
            key,
            active,
        });
    }
    if let Some(name) = module
        && entries.is_empty()
    {
        return Err(format!(
            "unknown module {name:?}; use acme map --all to list modules"
        ));
    }
    let details = details || module.is_some();
    match format {
        MapFormat::Text => {
            let count = manifests.iter().filter(|m| m.name != "ruleset").count();
            print!("{}", text(&config, &entries, count, details)?);
        }
        MapFormat::Mermaid => print!("{}", mermaid::render(&entries, details, module.is_some())),
    }
    Ok(())
}

fn text(
    config: &FactoryConfig,
    entries: &[Entry<'_>],
    count: usize,
    details: bool,
) -> Result<String, String> {
    let color = io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::env::var_os("TERM").is_none_or(|value| value != "dumb");
    let languages = config
        .languages
        .iter()
        .map(|lang| match lang.as_str() {
            "rust" => "Rust",
            "gleam" => "Gleam",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("/");
    let profile = if config.profile == "cli" {
        "CLI"
    } else {
        "library"
    };
    let mut text = format!(
        "{}  |  {languages} {profile}  |  {}\n{count} module{} enabled in config\n",
        config.repository.escape_default(),
        config.autonomy.escape_default(),
        if count == 1 { "" } else { "s" }
    );
    let mut section = "";
    for entry in entries {
        let label = entry.label;
        if section.is_empty() {
            let _ = writeln!(text, "\n  {:29}{:27}OUTPUT", "INPUT", "MODULE");
        }
        if section != entry.group {
            section = entry.group;
            let _ = writeln!(text, "\n{section}");
        }
        if let Some((manifest, row)) = &entry.active {
            row.write(&mut text, label, color);
            if details {
                row.write_details(&mut text, manifest, &entry.key);
                for (tool, version) in acme::manifest::resolve_dependencies(config, [*manifest])? {
                    let _ = writeln!(text, "    Tool: {tool} ={version}");
                }
            }
        } else {
            let style = if color {
                Style::new().dimmed()
            } else {
                Style::new()
            };
            let _ = writeln!(text, "{style}  {:29}{label:17}[off]{style:#}", "-");
        }
    }
    text.push_str("\nConfigured state · Not verified against GitHub\n");
    Ok(text)
}

enum Actor {
    Human,
    Copilot,
    Automation(&'static str),
}

impl Actor {
    const fn description(&self) -> (&'static str, &'static str, AnsiColor) {
        match self {
            Self::Human => ("Human", "[human]", AnsiColor::Yellow),
            Self::Copilot => ("Copilot", "[agent]", AnsiColor::Cyan),
            Self::Automation(name) => (name, "[auto]", AnsiColor::Green),
        }
    }
}

struct Row {
    input: String,
    output: String,
    trigger: String,
    actor: Actor,
    handoff: Handoff,
}

enum Handoff {
    Active,
    Inactive(&'static str),
    ManualIntent,
    ReleaseRevision,
}

impl Row {
    fn new(modules: &ModulesConfig, manifest: &ModuleManifest) -> Result<Self, String> {
        let ModuleMap {
            input,
            output,
            trigger,
        } = manifest
            .map
            .as_ref()
            .ok_or_else(|| format!("missing map metadata for {}", manifest.name))?;
        let mut row = Self {
            input: input.clone(),
            output: output.clone(),
            trigger: trigger.clone(),
            actor: Actor::Automation("GitHub"),
            handoff: Handoff::Active,
        };
        match manifest.name.as_str() {
            "spec" | "merge" => row.actor = Actor::Human,
            "issue-management" => {
                row.actor = Actor::Copilot;
                if modules
                    .issue_management
                    .active()
                    .is_some_and(|m| m.schedule.is_some())
                {
                    row.trigger.push_str(" or weekly schedule");
                }
            }
            "intake" => {
                let intake = modules.intake.active().expect("selected intake");
                row.actor = Actor::Copilot;
                let roles = intake.roles.join(", ");
                if intake.roles.len() == 1 {
                    row.input = format!("{input} by {roles}");
                }
                let _ = write!(row.trigger, ": {roles}");
                row.agent_state(intake.workflow_enabled, intake.staged);
            }
            "build_cloud" => {
                let build = modules.build_cloud.active().expect("selected build_cloud");
                row.actor = Actor::Copilot;
                row.agent_state(build.workflow_enabled, build.staged);
                if !build.assignment_enabled {
                    row.pause("Assignment off");
                    row.trigger.push_str(" (assignment off)");
                }
            }
            "ci" if modules.ci.management() == CiManagement::Existing => {
                row.actor = Actor::Automation("Existing CI");
                row.input = "Existing CI revision".into();
                row.trigger = "Defined by the project's existing CI".into();
            }
            "ci" => {
                let implementation = match modules.ci.effective_implementation() {
                    CiImplementation::Rust => "Rust",
                    CiImplementation::Gleam => "Gleam",
                    CiImplementation::TrellisWorkspace => "Trellis",
                };
                row.actor = Actor::Automation(implementation);
                let _ = write!(row.output, " ({implementation})");
            }
            "release_intent" => {
                let intent = modules
                    .release_intent
                    .active()
                    .expect("selected release_intent");
                if let Some(trellis) = intent.trellis() {
                    row.actor = Actor::Automation("Trellis");
                    row.input = "Trellis changes".into();
                    if trellis.base_branch != "main" {
                        row.trigger = format!("Manual run on {}", trellis.base_branch);
                        row.handoff = Handoff::ManualIntent;
                    }
                } else {
                    row.actor = Actor::Automation("Changie");
                }
            }
            "github-release-execution" => row.release(modules),
            _ => {}
        }
        Ok(row)
    }

    fn agent_state(&mut self, enabled: bool, staged: bool) {
        if staged {
            self.trigger.push_str(" (staged)");
            self.pause("Staged only");
        }
        if !enabled {
            self.trigger.push_str(" (workflow off)");
            self.pause("Workflow off");
        }
    }

    fn pause(&mut self, reason: &'static str) {
        self.output = reason.into();
        self.handoff = Handoff::Inactive(reason);
    }

    fn release(&mut self, modules: &ModulesConfig) {
        match modules.release.implementation().expect("selected release") {
            ReleaseImplementation::CargoDist => {
                self.actor = Actor::Automation("cargo-dist");
                if !modules.release.automatic_handoff_enabled() {
                    self.output.push_str(" off");
                    self.handoff = Handoff::Inactive("Automatic handoff off");
                }
            }
            ReleaseImplementation::RustCoordinated => {
                self.actor = Actor::Automation("Coordinated Rust");
                self.output = "Rust publication".into();
            }
            ReleaseImplementation::TrellisHex => {
                self.actor = Actor::Automation("Trellis Hex");
                self.handoff = Handoff::ReleaseRevision;
                self.input = "Release revision".into();
                self.trigger = "Push to main or manual run".into();
                self.output = "Hex publication".into();
            }
        }
    }

    fn write(&self, text: &mut String, label: &str, color: bool) {
        let (_, role, hue) = self.actor.description();
        let style = if color {
            hue.on_default()
        } else {
            Style::new()
        };
        let _ = writeln!(
            text,
            "  {:26} → {style}{label:17}{role:7}{style:#} → {}",
            self.input, self.output
        );
    }

    fn write_details(&self, text: &mut String, manifest: &ModuleManifest, key: &str) {
        let (implementation, _, _) = self.actor.description();
        let _ = writeln!(text, "    {key} | Implementation: {implementation}");
        let _ = writeln!(text, "    Trigger: {}", self.trigger);
        let _ = writeln!(text, "    Gate: {}", manifest.gate);
        let needs = if manifest.needs.is_empty() {
            "none".to_owned()
        } else {
            manifest.needs.join(", ")
        };
        let _ = writeln!(
            text,
            "    Needs: {needs} | Provides: {}",
            manifest.provides.join(", ")
        );
    }
}
