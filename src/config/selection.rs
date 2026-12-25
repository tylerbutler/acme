use super::DisabledModuleConfig;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

#[derive(Debug, Default, Eq, PartialEq)]
pub enum Module<T> {
    #[default]
    Absent,
    Disabled,
    Configured(T),
}

pub trait ModuleSettings {
    fn enabled(&self) -> bool;
    fn set_enabled(&mut self, enabled: bool);
    fn has_retained_settings(&self) -> bool {
        true
    }
}

impl<T: ModuleSettings> Module<T> {
    pub fn enabled(&self) -> bool {
        self.as_ref().is_some_and(ModuleSettings::enabled)
    }

    pub fn disable(&mut self) {
        if let Some(config) = self.as_mut() {
            config.set_enabled(false);
            if !config.has_retained_settings() {
                *self = Self::Disabled;
            }
        }
    }

    pub fn active(&self) -> Option<&T> {
        self.as_ref().filter(|config| config.enabled())
    }
}

impl<T> Module<T> {
    pub const fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    pub const fn as_ref(&self) -> Option<&T> {
        match self {
            Self::Configured(config) => Some(config),
            Self::Absent | Self::Disabled => None,
        }
    }

    pub const fn as_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Configured(config) => Some(config),
            Self::Absent | Self::Disabled => None,
        }
    }
}

impl<T: ModuleSettings> From<T> for Module<T> {
    fn from(config: T) -> Self {
        if !config.enabled() && !config.has_retained_settings() {
            Self::Disabled
        } else {
            Self::Configured(config)
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Module<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        if let Some(table) = value.as_table()
            && table.len() == 1
            && table.get("enabled").and_then(toml::Value::as_bool) == Some(false)
        {
            return Ok(Self::Disabled);
        }
        T::deserialize(value)
            .map(Self::Configured)
            .map_err(D::Error::custom)
    }
}

impl<T: Serialize> Serialize for Module<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Configured(config) => config.serialize(serializer),
            Self::Disabled => DisabledModuleConfig { enabled: false }.serialize(serializer),
            Self::Absent => Err(serde::ser::Error::custom("omit absent modules")),
        }
    }
}

impl<T: JsonSchema> JsonSchema for Module<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Module_{}", T::schema_name()).into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [
                {
                    "type": "object",
                    "required": ["enabled"],
                    "properties": {"enabled": {"const": false}},
                    "additionalProperties": false
                },
                generator.subschema_for::<T>()
            ]
        })
    }
}
