use super::{FactoryDocument, Schema};
use schemars::generate::SchemaSettings;
use serde_json::json;

pub(super) fn generate() -> Schema {
    let mut schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<FactoryDocument>()
        .to_value();
    schema["properties"]["acme"]["allOf"] = json!([{
        "if": {"required": ["modules"], "properties": {"modules": {
            "required": ["release"], "properties": {"release": {
                "required": ["enabled", "implementation"],
                "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo_dist"}}
            }}
        }}},
        "then": {"properties": {
            "github": {"properties": {"ruleset": {"properties": {"bypass_actors": {"maxItems": 0}}}}}
        }}
    }]);
    Schema::try_from(schema).expect("valid augmented schema 2")
}
