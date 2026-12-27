use super::{Actor, Entry, Handoff, Row};
use sealmap_mermaid::{Direction, EdgeStyle, Flowchart, Ident, NodeShape, escape_text};
use std::collections::BTreeMap;
use std::fmt::Write;

pub(super) fn render(entries: &[Entry<'_>], details: bool, focused: bool) -> String {
    let direction = if entries.len() <= 2 && !details {
        Direction::LR
    } else {
        Direction::TB
    };
    let mut graph = Diagram {
        chart: Flowchart::new(direction),
        classes: BTreeMap::new(),
    };
    let mut connected = BTreeMap::new();
    for entry in entries {
        let key = entry.key.as_str();
        let Some((manifest, row)) = &entry.active else {
            graph.node(key, &format!("{} [off]", entry.label), "off");
            continue;
        };
        let (implementation, _, _) = row.actor.description();
        let mut title = match key {
            "merge" => "Human merge".to_owned(),
            "spec" => "Spec<br/>Human approval".to_owned(),
            "build_cloud" if !focused => format!("{}<br/>{}", entry.label, row.output),
            "ci" if implementation == "Existing CI" => implementation.to_owned(),
            "issue_forms" if !details => entry.label.to_owned(),
            _ => format!("{}<br/>{implementation}", entry.label),
        };
        let class = match row.actor {
            Actor::Automation(_) => "automation",
            Actor::Copilot => "agent",
            Actor::Human => "human",
        };
        if let Handoff::Inactive(reason) = row.handoff {
            title = format!("{}<br/>{implementation}<br/>{reason}", entry.label);
        }
        if details {
            // Keep branch names as text. Only the diagram can add line breaks.
            let trigger = row
                .trigger
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let _ = write!(title, "<br/>Trigger: {trigger}<br/>Gate: {}", manifest.gate);
        }
        if matches!(row.handoff, Handoff::Inactive(_)) {
            graph.node(key, &title, "off");
        } else {
            graph.node(key, &title, class);
            if focused {
                graph.single(key, row);
            } else {
                connected.insert(key, row);
            }
        }
    }
    if entries.is_empty() {
        graph.node("empty", "No enabled modules", "off");
    }
    graph.handoffs(&connected);
    graph.finish()
}

struct Diagram {
    chart: Flowchart,
    classes: BTreeMap<&'static str, Vec<String>>,
}

impl Diagram {
    fn node(&mut self, id: &str, label: &str, class: &'static str) {
        let shape = match class {
            "human" => NodeShape::Rhombus,
            "artifact" => NodeShape::Stadium,
            _ => NodeShape::Rect,
        };
        let id = Ident::new(id);
        self.classes.entry(class).or_default().push(id.to_string());
        self.chart.node(id, label, shape);
    }

    fn link(&mut self, from: &str, to: &str, label: Option<&str>) {
        self.chart
            .edge(&Ident::new(from), &Ident::new(to), EdgeStyle::Solid, label);
    }

    fn single(&mut self, key: &str, row: &Row) {
        self.node("input", &row.input, "artifact");
        self.node("output", &row.output, "artifact");
        self.link("input", key, None);
        self.link(key, "output", None);
    }

    // A required capability does not imply a workflow trigger.
    fn handoffs(&mut self, rows: &BTreeMap<&str, &Row>) {
        if ["issue_forms", "intake", "spec"]
            .iter()
            .any(|key| rows.contains_key(key))
        {
            self.node("issue", "Issue", "artifact");
        }
        if rows.contains_key("issue_forms") {
            self.link("issue_forms", "issue", None);
        }
        if let Some(row) = rows.get("intake") {
            self.link("issue", "intake", Some(&row.input));
            self.chart.edge(
                &Ident::new("intake"),
                &Ident::new("issue"),
                EdgeStyle::Dotted,
                Some(&row.output),
            );
        }
        if let Some(row) = rows.get("issue_management") {
            self.single("issue_management", row);
        }
        if let Some(row) = rows.get("spec") {
            self.link("issue", "spec", None);
            if let Some(build) = rows.get("build_cloud") {
                self.link("spec", "build_cloud", Some(&build.input));
                self.node("builder", "Copilot builder", "agent");
                self.link("build_cloud", "builder", None);
                self.link("builder", "pr", None);
            } else {
                self.node("scope", &row.output, "artifact");
                self.link("spec", "scope", None);
            }
        }
        if let Some(ci) = rows.get("ci") {
            self.node("pr", "Pull request", "artifact");
            self.link("pr", "ci", None);
            if rows.contains_key("merge") {
                self.link("ci", "merge", Some("Required checks pass"));
                if rows.contains_key("build_cloud") {
                    self.link("pr", "merge", Some("Human review"));
                }
                self.node("main", "main", "artifact");
                self.link("merge", "main", None);
            } else {
                self.node("checks", &ci.output, "artifact");
                self.link("ci", "checks", None);
            }
        }
        self.release(rows);
    }

    fn release(&mut self, rows: &BTreeMap<&str, &Row>) {
        if let Some(intent) = rows.get("release_intent") {
            if rows.contains_key("merge") && !matches!(intent.handoff, Handoff::ManualIntent) {
                self.link("main", "release_intent", Some(&intent.input));
            } else {
                self.node("changes", &intent.input, "artifact");
                self.link("changes", "release_intent", None);
            }
            self.node("release_pr", &intent.output, "artifact");
            self.link("release_intent", "release_pr", None);
        }
        if let Some(release) = rows.get("release") {
            if matches!(release.handoff, Handoff::ReleaseRevision) {
                self.node("revision", &release.input, "artifact");
                self.link("revision", "release", None);
            } else {
                if !rows.contains_key("release_intent") {
                    self.node("release_pr", "Release PR", "artifact");
                }
                self.node("release_merge", "Human merge of qualifying PR", "human");
                self.link("release_pr", "release_merge", None);
                self.link("release_merge", "release", None);
            }
        }
    }

    fn finish(self) -> String {
        let mut source = self.chart.render();
        // The writer escapes semicolons, including those that end our HTML entities.
        for entity in ["&amp;", "&lt;", "&gt;"] {
            source = source.replace(&escape_text(entity), entity);
        }
        source.push_str("  accDescr: Configured state. Not verified against GitHub.\n");
        for (class, style) in [
            ("automation", "fill:#ddf4ff,stroke:#0969da"),
            ("agent", "fill:#fbefff,stroke:#8250df"),
            ("human", "fill:#fff8c5,stroke:#9a6700"),
            ("artifact", "fill:#dafbe1,stroke:#1a7f37"),
            ("off", "fill:#f6f8fa,stroke:#57606a,stroke-dasharray:5 5"),
        ] {
            if let Some(ids) = self.classes.get(class) {
                let _ = writeln!(source, "  classDef {class} {style},color:#24292f");
                let _ = writeln!(source, "  class {} {class}", ids.join(","));
            }
        }
        source
    }
}
