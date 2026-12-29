use super::release_intent::{push_secret, repository_secrets};
use super::{DoctorReport, GitHubTransport, UnverifiedCheck, push, split_repository};
use crate::FactoryConfig;
use std::path::Path;

pub(super) fn check(
    config: &FactoryConfig,
    root: &Path,
    github: &impl GitHubTransport,
    report: &mut DoctorReport,
) {
    let prerequisites =
        crate::release_intent::preflight_trellis(root, &std::collections::BTreeMap::new());
    push(
        report,
        "local.trellis.prerequisites",
        prerequisites.is_ok(),
        "a [tools.trellis] table and an exact mise pin",
        prerequisites
            .err()
            .unwrap_or_else(|| "validated authored prerequisites".into()),
        "Correct gleam.toml or the root mise config.",
    );
    let record = crate::external::verify(config, root);
    push(
        report,
        "local.trellis.external-files",
        record.is_ok(),
        "generated workflows match the record",
        record.map_or_else(|error| error.to_string(), |()| "matches".into()),
        "Review the generated workflows, then run acme sync with the pinned Trellis.",
    );
    report.unverified.push(UnverifiedCheck {
        id: "unverified.trellis.execution".to_owned(),
        detail: "Doctor does not run Trellis or verify workflow runs.".to_owned(),
    });
    let Some((owner, repository)) = split_repository(&config.repository) else {
        return;
    };
    let names = crate::trellis::secrets(root, &crate::trellis::definitions(config));
    if names.is_empty() {
        return;
    }
    let prefix = format!("repos/{owner}/{repository}");
    let id = "github.trellis.secret-names";
    if let Some(present) = repository_secrets(github, &prefix, id, report) {
        for name in names {
            push_secret(
                report,
                &format!("github.trellis.secret.{name}"),
                &present,
                &name,
            );
        }
    }
}
