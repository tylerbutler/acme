use crate::config::CopilotCodeReviewConfig;
use serde_json::{Value, json};

#[must_use]
pub fn review_ruleset(reviewer: &CopilotCodeReviewConfig) -> Value {
    json!({
        "name": "acme-review",
        "target": "branch",
        "enforcement": "active",
        "bypass_actors": [],
        "conditions": {
            "ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}
        },
        "rules": [{
            "type": "copilot_code_review",
            "parameters": {
                "review_draft_pull_requests": reviewer.review_drafts,
                "review_on_push": reviewer.review_on_push
            }
        }]
    })
}

#[must_use]
pub fn review_ruleset_bytes(reviewer: &CopilotCodeReviewConfig) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(&review_ruleset(reviewer))
        .expect("review ruleset contains only JSON values");
    bytes.push(b'\n');
    bytes
}
