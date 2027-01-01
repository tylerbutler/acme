pub fn historical(pin: &str) -> String {
    let input = include_str!("../fixtures/factory-v2-no-agents.toml").replace("0.12.0", pin);
    format!(
        "{input}\n\
         [acme.modules.release_intent]\nenabled = false\nimplementation = 'changie'\n\
         runs_on = '{}'\n\
         [acme.modules.issue_management]\nenabled = false\nreport_issue = 123\n\
         schedule = {{ day = 1, hour = 2, minute = 3 }}\n{}",
        if pin == "0.14.0" {
            "ubuntu-22.04"
        } else {
            "ubuntu-24.04"
        },
        if matches!(pin, "0.14.0" | "0.15.0") {
            "[acme.modules.issue_management.coverage]\n'docs/specs/0001-example.md' = 12\n"
        } else {
            ""
        },
    )
}
