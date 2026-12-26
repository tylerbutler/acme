use acme::FactoryConfig;

/// Typed settings deliberately serialize without the shared-document wrapper.
#[must_use]
#[allow(dead_code)]
pub fn document(config: &FactoryConfig) -> String {
    toml::to_string(&std::collections::BTreeMap::from([("acme", config)])).unwrap()
}

#[must_use]
#[allow(dead_code)]
pub fn with_settings(source: &str, additions: &str) -> String {
    fn merge(target: &mut toml::Value, additions: toml::Value) {
        if let (Some(target), Some(additions)) = (target.as_table_mut(), additions.as_table()) {
            for (key, value) in additions {
                if let Some(existing) = target.get_mut(key) {
                    merge(existing, value.clone());
                } else {
                    target.insert(key.clone(), value.clone());
                }
            }
        } else {
            *target = additions;
        }
    }
    let mut target: toml::Value = toml::from_str(source).unwrap();
    merge(&mut target, toml::from_str(additions).unwrap());
    toml::to_string(&target).unwrap()
}

/// Foreign content exercises syntax that cannot survive a typed-config rewrite.
#[must_use]
#[allow(dead_code)]
pub fn with_foreign(source: &str) -> String {
    format!(
        "# Another tool's reviewed settings\r\n\
         schema_version = -19\n\
         repository = 'foreign/repository'\n\
         modules = ['foreign-only-marker']\n\
         toolchain = {{ channel = 'foreign-only-marker' }}\n\
         private = {{ \"$__toml_private_datetime\" = 'foreign-only-marker' }}\n\
         \"quoted.key\" = {{ nested = [1, 2, 3] }}\n\
         foreign.dotted = 'retain spelling'\n\
         \n{source}\n\
         # Keep comments, ordering, literal strings, and dates.\n\
         [another_tool]\n\
         date = 2026-12-14\n\
         time = 01:23:45\n\
         timestamp = 2026-12-14T01:23:45Z\n\
         unknown = {{ anything = true }}\n\
         [[another_tool.jobs]]\n\
         name = 'foreign-only-marker'\n"
    )
}
