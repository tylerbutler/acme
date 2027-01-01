use super::{Schema, SchemaGenerator};
use schemars::JsonSchema;
use serde_json::json;
use std::collections::BTreeSet;

pub(super) fn agent_secret_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({
        "type": "string", "minLength": 1, "maxLength": 255,
        "pattern": "^[A-Za-z_][A-Za-z0-9_]*$",
        "not": {"pattern": "^[Gg][Ii][Tt][Hh][Uu][Bb]_"}
    })
}

pub(super) fn issue_inference_secret_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = agent_secret_schema(generator);
    let signing_key: String = "ACME_ISSUE_JOURNAL_KEY"
        .chars()
        .map(|character| match character {
            '_' => "_".to_owned(),
            letter => format!("[{letter}{}]", letter.to_ascii_lowercase()),
        })
        .collect();
    schema.insert(
        "not".into(),
        json!({"pattern": format!("^([Gg][Ii][Tt][Hh][Uu][Bb]_|{signing_key}$)")}),
    );
    schema
}

pub(super) fn release_secret_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({
        "type": "string", "pattern": "^[A-Z][A-Z0-9_]*$",
        "not": {"pattern": "^GITHUB_"}
    })
}

pub(super) fn close_flattened_variants(schema: &mut Schema) {
    let Some(properties) = schema
        .get("properties")
        .and_then(|v| v.as_object())
        .cloned()
    else {
        return;
    };
    let Some(variants) = schema.get_mut("oneOf").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let variant_fields: BTreeSet<_> = variants
        .iter()
        .filter_map(|v| v["properties"].as_object())
        .flat_map(|v| v.keys().cloned())
        .collect();
    for variant in variants {
        let fields = variant["properties"]
            .as_object_mut()
            .expect("derived variant properties");
        for (name, field) in &properties {
            if !variant_fields.contains(name) {
                fields.insert(name.clone(), field.clone());
            }
        }
        variant["additionalProperties"] = json!(false);
    }
}

pub(super) fn changie_title_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = String::json_schema(generator);
    schema.insert("minLength".into(), json!(1));
    schema.insert(
        "pattern".into(),
        json!("^(?:[^{}\\x00-\\x1f\\x7f]|\\{version\\})+$"),
    );
    schema.insert("not".into(), json!({"pattern": "\\$\\{\\{"}));
    schema
}

pub(super) fn versions_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = Vec::<String>::json_schema(generator);
    schema.insert("uniqueItems".into(), json!(true));
    schema.insert(
        "items".into(),
        json!({
            "type": "string", "minLength": 1, "pattern": "^[A-Za-z0-9._-]+$"
        }),
    );
    schema
}

pub(super) fn coordinated_release_schema(schema: &mut Schema) {
    schema.insert("allOf".into(), json!([{
        "if": {"required": ["crates_io"], "properties": {"crates_io": {"const": false}}},
        "then": {"required": ["cargo_dist"]}
    }, {
        "if": {"required": ["cargo_dist"], "properties": {"cargo_dist": {"const": "generated"}}},
        "then": {"required": ["binary", "include"], "properties": {"include": {"minItems": 1}}},
        "else": {"not": {"anyOf": [{"required": ["binary"]}, {"required": ["include"]}]}}
    }]));
}

pub(super) fn cargo_dist_release_schema(schema: &mut Schema) {
    schema.insert(
        "anyOf".into(),
        json!([
            {"required": ["macos_builder"]},
            {"required": ["homebrew_publisher"]}
        ]),
    );
    schema.insert("allOf".into(), json!([{
        "if": {"required": ["homebrew_publisher"], "properties": {"homebrew_publisher": {"const": "github-app"}}},
        "then": {"required": ["app_id_secret", "app_private_key_secret"]},
        "else": {"not": {"anyOf": [{"required": ["app_id_secret"]}, {"required": ["app_private_key_secret"]}]}}
    }]));
}
