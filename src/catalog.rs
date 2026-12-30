use crate::{ManifestError, ModuleManifest};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigBinding {
    ModuleSection(&'static str),
    EnabledDependency(&'static str),
    HumanMerge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModuleAsset {
    pub output_path: &'static str,
    /// Keep the reviewed M2 bytes for doctor checks. Render plans use `template()`.
    pub contents: &'static [u8],
}

impl ModuleAsset {
    #[must_use]
    pub fn template(&self) -> &'static [u8] {
        match self.output_path {
            ".github/workflows/ci.yml" => include_bytes!("../modules/ci/assets/ci.yml.tmpl"),
            ".github/actions/setup-rust/action.yml" => {
                include_bytes!("../modules/ci/assets/setup-rust-action.yml.tmpl")
            }
            ".github/rulesets/main.json" => {
                include_bytes!("../modules/ruleset/assets/main.json.tmpl")
            }
            ".github/workflows/acme-release-check.yml" => include_bytes!(
                "../modules/github-release-execution/assets/acme-release-check.yml.tmpl"
            ),
            ".github/workflows/acme-release-build.yml" => include_bytes!(
                "../modules/github-release-execution/assets/acme-release-build.yml.tmpl"
            ),
            _ => self.contents,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BuiltinModule {
    pub manifest_toml: &'static str,
    pub binding: ConfigBinding,
    pub assets: &'static [ModuleAsset],
    /// Former output paths permit cleanup of matching ownership entries only.
    pub retired_paths: &'static [&'static str],
}

impl BuiltinModule {
    pub fn manifest(&self) -> Result<ModuleManifest, ManifestError> {
        ModuleManifest::from_toml(self.manifest_toml)
    }
}

macro_rules! issue_tool {
    ($file:literal) => {
        ModuleAsset {
            output_path: concat!(".github/acme/", $file),
            contents: include_bytes!(concat!("../scripts/", $file)),
        }
    };
}

const MODULES: [BuiltinModule; 8] = [
    BuiltinModule {
        manifest_toml: include_str!("../modules/toolchain/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.toolchain"),
        retired_paths: &[],
        assets: &[],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/ci/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.ci"),
        retired_paths: &[],
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/ci.yml",
                contents: include_bytes!("../modules/ci/assets/ci.yml"),
            },
            ModuleAsset {
                output_path: ".github/actions/setup-rust/action.yml",
                contents: include_bytes!("../modules/ci/assets/setup-rust-action.yml"),
            },
        ],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/ruleset/module.toml"),
        binding: ConfigBinding::HumanMerge,
        retired_paths: &[],
        assets: &[ModuleAsset {
            output_path: ".github/rulesets/main.json",
            contents: include_bytes!("../modules/ruleset/assets/main.json"),
        }],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/issue-forms/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.issue_forms"),
        retired_paths: &[],
        assets: &[
            ModuleAsset {
                output_path: ".github/ISSUE_TEMPLATE/idea.yml",
                contents: include_bytes!("../modules/issue-forms/assets/idea.yml"),
            },
            ModuleAsset {
                output_path: ".github/ISSUE_TEMPLATE/bug.yml",
                contents: include_bytes!("../modules/issue-forms/assets/bug.yml"),
            },
            ModuleAsset {
                output_path: ".github/ISSUE_TEMPLATE/spec-request.yml",
                contents: include_bytes!("../modules/issue-forms/assets/spec-request.yml"),
            },
            ModuleAsset {
                output_path: ".github/ISSUE_TEMPLATE/tracking.yml",
                contents: include_bytes!("../modules/issue-forms/assets/tracking.yml"),
            },
        ],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/github-release-execution/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.release"),
        retired_paths: &[],
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/acme-release.yml",
                contents: include_bytes!(
                    "../modules/github-release-execution/assets/acme-release.yml"
                ),
            },
            ModuleAsset {
                output_path: ".github/acme/release.py",
                contents: include_bytes!("../modules/github-release-execution/assets/release.py"),
            },
            ModuleAsset {
                output_path: ".github/workflows/acme-release-check.yml",
                contents: include_bytes!(
                    "../modules/github-release-execution/assets/acme-release-check.yml"
                ),
            },
            ModuleAsset {
                output_path: ".github/workflows/acme-release-build.yml",
                contents: include_bytes!(
                    "../modules/github-release-execution/assets/acme-release-build.yml"
                ),
            },
            ModuleAsset {
                output_path: ".github/workflows/acme-release-status.yml",
                contents: include_bytes!(
                    "../modules/github-release-execution/assets/acme-release-status.yml"
                ),
            },
            ModuleAsset {
                output_path: "dist-workspace.toml",
                contents: include_bytes!(
                    "../modules/github-release-execution/assets/dist-workspace-coordinated.toml"
                ),
            },
        ],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/release-intent/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.release_intent"),
        retired_paths: &[".github/acme/prepare-release.py"],
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/changelog-check.yml",
                contents: include_bytes!(
                    "../modules/release-intent/assets/changelog-check-changie.yml.tmpl"
                ),
            },
            ModuleAsset {
                output_path: ".github/workflows/release-intent.yml",
                contents: include_bytes!(
                    "../modules/release-intent/assets/release-intent-changie.yml.tmpl"
                ),
            },
        ],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/issue-management/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.issue_management"),
        retired_paths: &[],
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/issue-management.yml",
                contents: include_bytes!("../modules/issue-management/assets/workflow.yml.tmpl"),
            },
            ModuleAsset {
                output_path: ".github/acme/issue_management/settings.json",
                contents: b"@@ACME_ISSUE_SETTINGS@@\n",
            },
            issue_tool!("issue-management.py"),
            issue_tool!("issue_management/inventory.py"),
            issue_tool!("issue_management/evidence.py"),
            issue_tool!("issue_management/reasoning.py"),
            issue_tool!("issue_management/executor.py"),
            issue_tool!("issue_management/reconcile.py"),
            issue_tool!("issue_management/runtime.py"),
            issue_tool!("issue_management/github.py"),
            issue_tool!("issue_management/task.txt"),
        ],
    },
    BuiltinModule {
        manifest_toml: include_str!("../modules/spec-handoff/module.toml"),
        binding: ConfigBinding::ModuleSection("modules.spec_handoff"),
        retired_paths: &[],
        assets: &[
            ModuleAsset {
                output_path: ".github/workflows/acme-spec-handoff.yml",
                contents: include_bytes!("../modules/spec-handoff/assets/workflow.yml.tmpl"),
            },
            ModuleAsset {
                output_path: ".github/acme/spec-handoff.py",
                contents: include_bytes!("../modules/spec-handoff/assets/spec-handoff.py"),
            },
        ],
    },
];

#[must_use]
pub const fn builtin_modules() -> &'static [BuiltinModule] {
    &MODULES
}
