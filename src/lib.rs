mod action_pins;
pub mod agent_catalog;
pub mod catalog;
pub mod config;
#[cfg(test)]
use config as config_types;
#[cfg(test)]
#[path = "../tests/support/ci.rs"]
mod ci_fixture;
pub mod doctor;
pub mod external;
pub mod labels;
pub mod manifest;
pub mod preparation;
mod presets;
mod project_inputs;
mod release;
pub(crate) mod release_intent;
pub mod render;
mod settings;
mod toolchain;
mod trellis;
pub mod upgrades;

pub use catalog::{BuiltinModule, ConfigBinding, ModuleAsset, builtin_modules};
pub use config::{ConfigError, CoordinatorConfig, FactoryConfig};
pub use doctor::{
    Check, DoctorReport, GitHubError, GitHubMethod, GitHubTransport, UnverifiedCheck,
    checkout_repository, run_doctor, run_doctor_fix, run_doctor_fix_with_compiled_inputs,
    run_doctor_with_compiled_inputs, supports_doctor_fix,
};
pub use manifest::{LabelDefinition, ManifestError, ModuleManifest};
