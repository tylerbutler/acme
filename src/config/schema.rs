use super::{FactoryDocument, Schema};
use schemars::generate::SchemaSettings;
use serde_json::json;

pub(super) fn generate() -> Schema {
    let mut schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<FactoryDocument>()
        .to_value();
    schema["properties"]["acme"]["allOf"] = json!([{
        "if": {"required": ["modules"], "properties": {"modules": {"anyOf": [
            {"required": ["intake"], "properties": {"intake": {"required": ["enabled"], "properties": {"enabled": {"const": true}}}}},
            {"required": ["build_cloud"], "properties": {"build_cloud": {"required": ["enabled"], "properties": {"enabled": {"const": true}}}}}
        ]}}},
        "then": {
            "required": ["budget"],
            "properties": {"budget": {
                "properties": {
                    "enforce_monthly": {"const": false},
                    "enforce_ai_credits": {"const": true},
                    "max_ai_credits_per_run": {"minimum": 1},
                    "reason": {"pattern": "\\S"}
                }
            }}
        }
    }, {
        "if": {"required": ["modules"], "properties": {"modules": {
            "required": ["release"], "properties": {"release": {
                "required": ["enabled", "implementation"],
                "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo_dist"}}
            }}
        }}},
        "then": {"properties": {
            "profile": {"enum": ["cli", "library"]},
            "languages": {"const": ["rust"]},
            "github": {"properties": {"ruleset": {"properties": {"bypass_actors": {"maxItems": 0}}}}}
        }}
    }, {
        "if": {"required": ["modules"], "properties": {"modules": {
            "required": ["release", "release_intent"],
            "properties": {
                "release": {"required": ["enabled", "implementation"], "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo_dist"}}},
                "release_intent": {"required": ["enabled", "implementation"], "properties": {"enabled": {"const": true}, "implementation": {"const": "changie"}}}
            }
        }}},
        "then": {"properties": {"modules": {"properties": {"release": {"properties": {"cargo_dist": {"properties": {"release_label": {"pattern": "^[^,]*$"}}}}}}}}}
    }]);
    Schema::try_from(schema).expect("valid augmented v1 schema")
}
