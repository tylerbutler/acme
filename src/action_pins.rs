use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const ACTION_PINS_TOML: &str = include_str!("../action-pins.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionPinsFile {
    pins: BTreeMap<String, ActionPin>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionPin {
    action: String,
    sha: String,
    #[serde(rename = "ref")]
    reference: String,
}

static SUBSTITUTIONS: OnceLock<Result<Vec<(String, String)>, String>> = OnceLock::new();

pub fn substitutions() -> Result<&'static [(String, String)], String> {
    SUBSTITUTIONS
        .get_or_init(|| parse_substitutions(ACTION_PINS_TOML))
        .as_deref()
        .map_err(Clone::clone)
}

fn parse_substitutions(input: &str) -> Result<Vec<(String, String)>, String> {
    let parsed: ActionPinsFile =
        toml::from_str(input).map_err(|error| format!("invalid action-pins.toml: {error}"))?;
    let mut values = Vec::with_capacity(parsed.pins.len());
    for (key, pin) in parsed.pins {
        validate_key(&key)?;
        validate_pin(&key, &pin)?;
        let placeholder = format!("PIN_{}", key.to_ascii_uppercase());
        let rendered = format!(
            "{}@{} # ratchet:{}@{}",
            pin.action, pin.sha, pin.action, pin.reference
        );
        values.push((placeholder, rendered));
    }
    Ok(values)
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(format!(
            "action pin key {key:?} must use lowercase ASCII letters, digits, or underscores"
        ));
    }
    Ok(())
}

fn validate_pin(key: &str, pin: &ActionPin) -> Result<(), String> {
    if pin.action.is_empty()
        || !pin.action.contains('/')
        || pin.action.contains('@')
        || pin
            .action
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(format!(
            "action pin {key:?} has invalid action {:?}",
            pin.action
        ));
    }
    if pin.sha.len() != 40
        || !pin
            .sha
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(format!(
            "action pin {key:?} must use a 40-character lowercase hex SHA"
        ));
    }
    if pin.reference.is_empty()
        || pin
            .reference
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(format!(
            "action pin {key:?} has invalid ref {:?}",
            pin.reference
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_substitutions, substitutions};

    #[test]
    fn embedded_action_pins_parse_and_format_ratchet_comments() {
        let pins = substitutions().expect("embedded action-pins.toml should parse");
        assert!(pins.iter().any(|(key, value)| {
            key == "PIN_ACTIONS_CHECKOUT"
                && value.starts_with("actions/checkout@")
                && value.contains(" # ratchet:actions/checkout@")
        }));
    }

    #[test]
    fn rejects_invalid_sha_or_key() {
        let bad_sha = r#"
[pins.checkout]
action = "actions/checkout"
sha = "deadbeef"
ref = "v7"
"#;
        assert!(parse_substitutions(bad_sha).is_err());

        let bad_key = r#"
[pins.BadKey]
action = "actions/checkout"
sha = "3d3c42e5aac5ba805825da76410c181273ba90b1"
ref = "v7"
"#;
        assert!(parse_substitutions(bad_key).is_err());
    }
}
