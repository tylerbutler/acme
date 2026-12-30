use super::release_intent::repository_secrets;
use super::{DoctorReport, GitHubTransport, push};
use crate::FactoryConfig;

pub(super) fn check_remote(
    config: &FactoryConfig,
    github: &impl GitHubTransport,
    prefix: &str,
    report: &mut DoctorReport,
) {
    let Some(module) = config.modules.issue_management.active() else {
        return;
    };
    let id = "github.issue-management.secret-names";
    let Some(names) = repository_secrets(github, prefix, id, report) else {
        return;
    };
    let name = module.inference_token_secret();
    let present = names.contains(&name.to_ascii_uppercase());
    push(
        report,
        "github.issue-management.secret.inference",
        present,
        format!("configured repository secret name {name} is present"),
        if present {
            "name is present; token access and inference permission remain unverified"
        } else {
            "configured repository secret name is absent"
        },
        "Ask the owner to add the secret or select another name. Do not expose its value.",
    );
}
