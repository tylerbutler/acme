#![allow(dead_code)]

use super::config_types::{
    CiImplementation, CiManagement, CiModuleConfig, CiSettings, CiStep, ExistingCiConfig,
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
                checks: ci.declared_checks(),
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
                steps: if ci.steps().is_empty() {
                    vec![CiStep {
                        name: "Tests".into(),
                        command: "cargo test --locked".into(),
                    }]
                } else {
                    ci.steps().to_vec()
                },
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

pub fn checks_mut(ci: &mut CiModuleConfig) -> &mut Vec<super::config_types::RequiredCheck> {
    let CiSettings::Existing(existing) = &mut ci.settings else {
        panic!("check declarations belong to existing CI");
    };
    &mut existing.checks
}

pub fn steps(ci: &mut CiModuleConfig, steps: &[(&str, &str)]) {
    *ci.steps_mut().expect("generated CI steps") = steps
        .iter()
        .map(|(name, command)| CiStep {
            name: (*name).into(),
            command: (*command).into(),
        })
        .collect();
}
