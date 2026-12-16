use acme::FactoryConfig;

/// Typed settings deliberately serialize without the shared-document wrapper.
#[must_use]
pub fn document(config: &FactoryConfig) -> String {
    toml::to_string(&std::collections::BTreeMap::from([("acme", config)])).unwrap()
}

/// Foreign content exercises syntax that cannot survive a typed-config rewrite.
#[must_use]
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
