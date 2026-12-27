#![allow(dead_code)]

pub fn step(name: impl Into<String>, command: impl Into<String>) -> toml::Value {
    toml::Value::Table(toml::Table::from_iter([
        ("name".into(), name.into().into()),
        ("command".into(), command.into().into()),
    ]))
}

pub fn steps(ci: &mut toml::Value, steps: &[(&str, &str)]) {
    ci.as_table_mut().unwrap().insert(
        "steps".into(),
        steps
            .iter()
            .map(|(name, command)| step(*name, *command))
            .collect::<Vec<_>>()
            .into(),
    );
}

pub fn existing(ci: &mut toml::Value, checks: toml::Value) {
    *ci = toml::Value::Table(toml::Table::from_iter([
        ("enabled".into(), ci["enabled"].clone()),
        ("management".into(), "existing".into()),
        ("checks".into(), checks),
    ]));
}
