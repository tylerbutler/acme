use super::{
    CiImplementation, CiManagement, CiProjectCheck, CiReusableWorkflowCall, GleamCiConfig,
    RequiredCheck, RustCiConfig,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de::Error};

#[derive(Clone, Debug, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CiModuleConfig {
    pub settings: CiSettings,
}

impl<'de> Deserialize<'de> for CiModuleConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        let management = value
            .get("management")
            .map(|v| CiManagement::deserialize(v.clone()))
            .transpose()
            .map_err(D::Error::custom)?
            .unwrap_or_default();
        let settings = match management {
            CiManagement::Existing => CiSettings::Existing(
                ExistingCiConfig::deserialize(value).map_err(D::Error::custom)?,
            ),
            CiManagement::Generated => {
                let implementation = value.get("implementation").ok_or_else(|| {
                    D::Error::custom("acme.modules.ci.implementation is required for generated CI")
                })?;
                let implementation = CiImplementation::deserialize(implementation.clone())
                    .map_err(D::Error::custom)?;
                CiSettings::Generated(match implementation {
                    CiImplementation::Rust => GeneratedCiConfig::Rust(
                        RustGeneratedCiConfig::deserialize(value).map_err(D::Error::custom)?,
                    ),
                    CiImplementation::Gleam => GeneratedCiConfig::Gleam(
                        GleamGeneratedCiConfig::deserialize(value).map_err(D::Error::custom)?,
                    ),
                    CiImplementation::TrellisWorkspace => GeneratedCiConfig::TrellisWorkspace(
                        TrellisGeneratedCiConfig::deserialize(value).map_err(D::Error::custom)?,
                    ),
                })
            }
        };
        Ok(Self { settings })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CiSettings {
    Existing(ExistingCiConfig),
    Generated(GeneratedCiConfig),
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(untagged)]
pub enum GeneratedCiConfig {
    Rust(RustGeneratedCiConfig),
    Gleam(GleamGeneratedCiConfig),
    TrellisWorkspace(TrellisGeneratedCiConfig),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExistingCiManagement {
    Existing,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GeneratedCiManagement {
    #[default]
    Generated,
}

#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExistingCiConfig {
    pub enabled: bool,
    pub management: ExistingCiManagement,
    #[schemars(length(min = 1))]
    #[schemars(extend("uniqueItems" = true))]
    pub required_checks: Vec<RequiredCheck>,
    #[schemars(length(max = 0))]
    pub commands: Vec<String>,
    #[schemars(length(max = 0))]
    pub step_names: Vec<String>,
}

macro_rules! generated_ci_config {
    ($($config:ident, $implementation:ident, $name:literal, $field:ident: $options:ty => $schema:literal),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
        pub enum $implementation {
            #[serde(rename = $name)]
            Selected,
        }

        #[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
        #[serde(deny_unknown_fields)]
        pub struct $config {
            pub enabled: bool,
            #[serde(default)]
            pub management: GeneratedCiManagement,
            pub implementation: $implementation,
            #[schemars(length(min = 1, max = 1))]
            #[schemars(extend("uniqueItems" = true))]
            pub required_checks: Vec<RequiredCheck>,
            pub commands: Vec<String>,
            pub step_names: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            pub project_checks: Vec<CiProjectCheck>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            pub workflows: Vec<CiReusableWorkflowCall>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            #[schemars(with = $schema)]
            pub $field: Option<$options>,
        }
    )+};
}

generated_ci_config!(
    RustGeneratedCiConfig, RustCiImplementation, "rust", rust: RustCiConfig => "RustCiConfig",
    GleamGeneratedCiConfig, GleamCiImplementation, "gleam", gleam: GleamCiConfig => "GleamCiConfig",
    TrellisGeneratedCiConfig, TrellisCiImplementation, "trellis_workspace", trellis_workspace: GleamCiConfig => "GleamCiConfig",
);

impl CiModuleConfig {
    #[must_use]
    pub const fn enabled(&self) -> bool {
        match &self.settings {
            CiSettings::Existing(config) => config.enabled,
            CiSettings::Generated(GeneratedCiConfig::Rust(config)) => config.enabled,
            CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => config.enabled,
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => config.enabled,
        }
    }

    pub const fn enabled_mut(&mut self) -> &mut bool {
        match &mut self.settings {
            CiSettings::Existing(config) => &mut config.enabled,
            CiSettings::Generated(GeneratedCiConfig::Rust(config)) => &mut config.enabled,
            CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => &mut config.enabled,
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => {
                &mut config.enabled
            }
        }
    }

    #[must_use]
    pub const fn management(&self) -> CiManagement {
        match self.settings {
            CiSettings::Existing(_) => CiManagement::Existing,
            CiSettings::Generated(_) => CiManagement::Generated,
        }
    }

    #[must_use]
    pub const fn implementation(&self) -> Option<CiImplementation> {
        match self.settings {
            CiSettings::Existing(_) => None,
            CiSettings::Generated(GeneratedCiConfig::Rust(_)) => Some(CiImplementation::Rust),
            CiSettings::Generated(GeneratedCiConfig::Gleam(_)) => Some(CiImplementation::Gleam),
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(_)) => {
                Some(CiImplementation::TrellisWorkspace)
            }
        }
    }

    #[must_use]
    pub const fn rust(&self) -> Option<&RustCiConfig> {
        match &self.settings {
            CiSettings::Generated(GeneratedCiConfig::Rust(config)) => config.rust.as_ref(),
            _ => None,
        }
    }

    #[must_use]
    pub const fn gleam(&self) -> Option<&GleamCiConfig> {
        match &self.settings {
            CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => config.gleam.as_ref(),
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => {
                config.trellis_workspace.as_ref()
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn project_checks(&self) -> &[CiProjectCheck] {
        match &self.settings {
            CiSettings::Generated(GeneratedCiConfig::Rust(config)) => &config.project_checks,
            CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => &config.project_checks,
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => {
                &config.project_checks
            }
            CiSettings::Existing(_) => &[],
        }
    }

    #[must_use]
    pub fn workflows(&self) -> &[CiReusableWorkflowCall] {
        match &self.settings {
            CiSettings::Generated(GeneratedCiConfig::Rust(config)) => &config.workflows,
            CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => &config.workflows,
            CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => &config.workflows,
            CiSettings::Existing(_) => &[],
        }
    }
}

macro_rules! shared_ci_fields {
    ($($get:ident, $get_mut:ident: $field:ty),+ $(,)?) => {$(
        impl CiModuleConfig {
            #[must_use]
            pub const fn $get(&self) -> &$field {
                match &self.settings {
                    CiSettings::Existing(config) => &config.$get,
                    CiSettings::Generated(GeneratedCiConfig::Rust(config)) => &config.$get,
                    CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => &config.$get,
                    CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => &config.$get,
                }
            }
            pub const fn $get_mut(&mut self) -> &mut $field {
                match &mut self.settings {
                    CiSettings::Existing(config) => &mut config.$get,
                    CiSettings::Generated(GeneratedCiConfig::Rust(config)) => &mut config.$get,
                    CiSettings::Generated(GeneratedCiConfig::Gleam(config)) => &mut config.$get,
                    CiSettings::Generated(GeneratedCiConfig::TrellisWorkspace(config)) => &mut config.$get,
                }
            }
        }
    )+};
}

shared_ci_fields!(
    required_checks, required_checks_mut: Vec<RequiredCheck>,
    commands, commands_mut: Vec<String>,
    step_names, step_names_mut: Vec<String>,
);
