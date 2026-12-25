use super::{FactoryDocument, Schema};
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

pub(super) fn generate() -> Schema {
    let mut schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<FactoryDocument>()
        .to_value();
    let owned = &mut schema["properties"]["acme"];
    owned["allOf"] = json!([{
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
            "profile": {"const": "cli"},
            "languages": {"const": ["rust"]},
            "github": {"properties": {"ruleset": {"properties": {"bypass_actors": {"maxItems": 0}}}}}
        }}
    }]);
    owned["allOf"].as_array_mut().expect("owned constraints").push(json!({
        "if": {"required": ["modules"], "properties": {"modules": {
            "required": ["release", "release_intent"],
            "properties": {
                "release": {"required": ["enabled", "implementation"], "properties": {"enabled": {"const": true}, "implementation": {"const": "cargo_dist"}}},
                "release_intent": {"required": ["enabled", "implementation"], "properties": {"enabled": {"const": true}, "implementation": {"const": "changie"}}}
            }
        }}},
        "then": {"properties": {"modules": {"properties": {"release": {"properties": {"cargo_dist": {"properties": {"release_label": {"pattern": "^[^,]*$"}}}}}}}}}
    }));
    let definitions = &mut schema["definitions"];
    augment_agents(definitions);
    augment_ci(definitions);
    augment_release(definitions);
    Schema::try_from(schema).expect("valid augmented v1 schema")
}

fn augment_agents(definitions: &mut Value) {
    for name in ["EngineConfig", "BuildCloudEngineConfig"] {
        definitions[name]["properties"]["inference_token_secret"] = agent_secret();
    }
    let intake = &mut definitions["IntakeModuleConfig"]["properties"]["roles"];
    intake["minItems"] = json!(1);
    intake["maxItems"] = json!(50);
    intake["items"] =
        json!({"enum": ["admin", "maintainer", "maintain", "write", "triage", "read"]});
    let build = &mut definitions["BuildCloudModuleConfig"]["properties"];
    build["assignment_token_secret"] = agent_secret();
    for field in ["max_repositories", "max_pull_requests"] {
        build[field]["minimum"] = json!(1);
        build[field]["maximum"] = json!(1);
    }
    build["target_minutes"]["minimum"] = json!(1);
    build["target_minutes"]["maximum"] = json!(59);
}

fn augment_ci(definitions: &mut Value) {
    let ci = &mut definitions["CiModuleConfig"];
    ci["properties"]["required_checks"]["minItems"] = json!(1);
    ci["properties"]["required_checks"]["uniqueItems"] = json!(true);
    ci["allOf"] = json!([
        {
            "if": {"required": ["management"], "properties": {"management": {"const": "existing"}}},
            "then": {
                "properties": {"commands": {"maxItems": 0}, "step_names": {"maxItems": 0}},
                "not": {"anyOf": [
                    {"required": ["implementation"]}, {"required": ["rust"]}, {"required": ["gleam"]},
                    {"required": ["trellis_workspace"]}, {"required": ["project_checks"]}, {"required": ["workflows"]}
                ]}
            },
            "else": {
                "required": ["implementation"],
                "properties": {"required_checks": {"maxItems": 1}}
            }
        },
        variant_options("implementation", "rust", &["gleam", "trellis_workspace"]),
        variant_options("implementation", "gleam", &["rust", "trellis_workspace"]),
        variant_options("implementation", "trellis_workspace", &["rust", "gleam"])
    ]);
    definitions["RustCiConfig"]["properties"]["msrv"]["pattern"] =
        json!("^(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)(?:\\.(0|[1-9][0-9]*))?$");
    for field in ["erlang_versions", "node_versions"] {
        let versions = &mut definitions["GleamCiConfig"]["properties"][field];
        versions["uniqueItems"] = json!(true);
        versions["items"]["minLength"] = json!(1);
        versions["items"]["pattern"] = json!("^[A-Za-z0-9._-]+$");
    }
}

fn augment_release(definitions: &mut Value) {
    definitions["ReleaseModuleConfig"]["oneOf"] = json!([
        required_variant("cargo_dist", &["rust_coordinated", "trellis_hex"]),
        required_variant("rust_coordinated", &["cargo_dist", "trellis_hex"]),
        required_variant("trellis_hex", &["cargo_dist", "rust_coordinated"])
    ]);
    definitions["RustCoordinatedReleaseConfig"]["allOf"] = json!([{
        "if": {"required": ["crates_io"], "properties": {"crates_io": {"const": false}}},
        "then": {"required": ["cargo_dist"]}
    }, {
        "if": {"required": ["cargo_dist"], "properties": {"cargo_dist": {"const": "generated"}}},
        "then": {"required": ["binary", "include"], "properties": {"include": {"minItems": 1}}},
        "else": {"not": {"anyOf": [{"required": ["binary"]}, {"required": ["include"]}]}}
    }]);
    definitions["ReleaseIntentModuleConfig"]["oneOf"] = json!([
        required_variant("changie", &["trellis"]),
        required_variant("trellis", &["changie"])
    ]);
    for name in ["ReleaseIntentModuleConfig", "TrellisHexReleaseConfig"] {
        for field in ["app_id_secret", "app_private_key_secret"] {
            definitions[name]["properties"][field] = release_secret();
        }
    }
    definitions["TrellisHexReleaseConfig"]["properties"]["hex_api_key_secret"] = release_secret();
    definitions["RustCoordinatedReleaseConfig"]["properties"]["crates_io_token_secret"] =
        release_secret();
    let management = &mut definitions["IssueManagementConfig"];
    let required = management["required"]
        .as_array_mut()
        .expect("required fields");
    required.push(json!("report_issue"));
    management["properties"]["coverage"]["propertyNames"] = json!({
        "pattern": "^docs/specs/[A-Za-z0-9][A-Za-z0-9_.-]*\\.md$", "maxLength": 300
    });
    let changie = &mut definitions["ChangieReleaseIntentConfig"]["properties"];
    changie["version_files"]["minItems"] = json!(1);
    changie["version_files"]["items"]["pattern"] =
        json!("^[A-Za-z0-9._-][A-Za-z0-9._/-]*\\.toml:[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+)*$");
    changie["version_files"]["items"]["not"] = json!({"anyOf": [
        {"pattern": "(^|/)\\.\\.?(/|:)|//|/:"}, {"pattern": "\\$\\{\\{"}
    ]});
    changie["pr_title_template"]["minLength"] = json!(1);
    changie["pr_title_template"]["pattern"] = json!("^(?:[^{}\\x00-\\x1f\\x7f]|\\{version\\})+$");
    changie["pr_title_template"]["not"] = json!({"pattern": "\\$\\{\\{"});
    changie["missing_entry_hint"]["pattern"] = json!("^[^\\x00-\\x1f\\x7f]*$");
    changie["missing_entry_hint"]["not"] = json!({"pattern": "\\$\\{\\{"});
    for field in ["base_branch", "release_branch"] {
        let branch = &mut definitions["TrellisReleaseIntentConfig"]["properties"][field];
        branch["pattern"] = json!("^[^~^:?*\\\\[\\x00-\\x20\\x7f]+$");
        branch["not"] = json!({"anyOf": [
            {"const": "@"},
            {"pattern": "(^/|/$|\\.$|\\.\\.|@\\{|//|(^|/)\\.|(^|/)[^/]*\\.lock(/|$))"},
            {"pattern": "\\$\\{\\{"}
        ]});
    }
}

fn agent_secret() -> Value {
    json!({
        "type": "string", "minLength": 1, "maxLength": 255,
        "pattern": "^[A-Za-z_][A-Za-z0-9_]*$",
        "not": {"pattern": "^[Gg][Ii][Tt][Hh][Uu][Bb]_"}
    })
}

fn release_secret() -> Value {
    json!({"type": "string", "pattern": "^[A-Z][A-Z0-9_]*$", "not": {"pattern": "^GITHUB_"}})
}

fn required_variant(implementation: &str, others: &[&str]) -> Value {
    json!({
        "required": ["implementation", implementation],
        "properties": {"implementation": {"const": implementation}},
        "not": {"anyOf": others.iter().map(|field| json!({"required": [field]})).collect::<Vec<_>>()}
    })
}

fn variant_options(selector: &str, implementation: &str, others: &[&str]) -> Value {
    json!({
        "if": {"required": [selector], "properties": {selector: {"const": implementation}}},
        "then": {"not": {"anyOf": others.iter().map(|field| json!({"required": [field]})).collect::<Vec<_>>()}}
    })
}
