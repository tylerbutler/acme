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

pub fn run(path: &Path, all: bool, details: bool, module: Option<&str>) -> Result<(), String> {
    let config = FactoryConfig::load(path).map_err(|error| error.to_string())?;
    let manifests = acme::render::configured_modules(&config).map_err(|error| error.to_string())?;
    let color = io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::env::var_os("TERM").is_none_or(|value| value != "dumb");
    let count = manifests.iter().filter(|m| m.name != "ruleset").count();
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
    for &(group, name, label) in LAYOUT {
        let key = label.to_ascii_lowercase().replace([' ', '-'], "_");
        if module.is_some_and(|filter| {
            filter != name && !filter.replace([' ', '-'], "_").eq_ignore_ascii_case(&key)
        }) {
            continue;
        }
        let manifest = manifests.iter().find(|manifest| manifest.name == name);
        if manifest.is_none() && !all && module.is_none() {
            continue;
        }
        if section.is_empty() {
            let _ = writeln!(text, "\n  {:29}{:27}OUTPUT", "INPUT", "MODULE");
        }
        if section != group {
            section = group;
            let _ = writeln!(text, "\n{section}");
        }
        if let Some(manifest) = manifest {
            let row = Row::new(&config.modules, manifest)?;
            row.write(&mut text, label, color);
            if details || module.is_some() {
                row.write_details(&mut text, manifest, &key);
                for (tool, version) in acme::manifest::resolve_dependencies(&config, [manifest])? {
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
    if let Some(name) = module
        && section.is_empty()
    {
        return Err(format!(
            "unknown module {name:?}; use acme map --all to list modules"
        ));
    }
    print!("{text}\nConfigured state · Not verified against GitHub\n");
    Ok(())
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
                    row.output = "Assignment off".into();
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
            self.output = "Staged only".into();
        }
        if !enabled {
            self.trigger.push_str(" (workflow off)");
            self.output = "Workflow off".into();
        }
    }

    fn release(&mut self, modules: &ModulesConfig) {
        match modules.release.implementation().expect("selected release") {
            ReleaseImplementation::CargoDist => {
                self.actor = Actor::Automation("cargo-dist");
                if !modules.release.automatic_handoff_enabled() {
                    self.output.push_str(" off");
                }
            }
            ReleaseImplementation::RustCoordinated => {
                self.actor = Actor::Automation("Coordinated Rust");
                self.output = "Rust publication".into();
            }
            ReleaseImplementation::TrellisHex => {
                self.actor = Actor::Automation("Trellis Hex");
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
