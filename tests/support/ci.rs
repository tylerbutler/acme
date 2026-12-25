#![allow(dead_code)]

use super::config_types::{
    CiImplementation, CiManagement, CiModuleConfig, CiSettings, ExistingCiConfig,
    ExistingCiManagement, GeneratedCiConfig, GeneratedCiManagement, GleamCiImplementation,
    GleamGeneratedCiConfig, RustCiImplementation, RustGeneratedCiConfig, TrellisCiImplementation,
    TrellisGeneratedCiConfig,
};

pub fn management(ci: &mut CiModuleConfig, management: CiManagement) {
    match management {
        CiManagement::Existing => {
            ci.settings = CiSettings::Existing(ExistingCiConfig {
                enabled: ci.enabled(),
                management: ExistingCiManagement::Existing,
                required_checks: ci.required_checks().clone(),
                commands: ci.commands().clone(),
                step_names: ci.step_names().clone(),
            });
        }
        CiManagement::Generated if ci.management() == CiManagement::Existing => {
            implementation(ci, CiImplementation::Rust);
        }
        CiManagement::Generated => {}
    }
}

pub fn implementation(ci: &mut CiModuleConfig, implementation: CiImplementation) {
    macro_rules! generated {
        ($config:ident, $tag:ident, $field:ident, $options:expr) => {
            $config {
                enabled: ci.enabled(),
                management: GeneratedCiManagement::Generated,
                implementation: $tag::Selected,
                required_checks: ci.required_checks().clone(),
                commands: ci.commands().clone(),
                step_names: ci.step_names().clone(),
                project_checks: ci.project_checks().to_vec(),
                workflows: ci.workflows().to_vec(),
                $field: $options,
            }
        };
    }
    ci.settings = CiSettings::Generated(match implementation {
        CiImplementation::Rust => GeneratedCiConfig::Rust(generated!(
            RustGeneratedCiConfig,
            RustCiImplementation,
            rust,
            ci.rust().cloned()
        )),
        CiImplementation::Gleam => GeneratedCiConfig::Gleam(generated!(
            GleamGeneratedCiConfig,
            GleamCiImplementation,
            gleam,
            ci.gleam().cloned()
        )),
        CiImplementation::TrellisWorkspace => GeneratedCiConfig::TrellisWorkspace(generated!(
            TrellisGeneratedCiConfig,
            TrellisCiImplementation,
            trellis_workspace,
            ci.gleam().cloned()
        )),
    });
}
