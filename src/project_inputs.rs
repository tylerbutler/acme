use crate::config::CiImplementation;
use crate::presets::{self, LibraryInputs};
use crate::render::SyncError;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct RustProjectInputs {
    pub has_library: bool,
    pub binary_targets: Vec<PathBuf>,
    pub toolchain: LibraryInputs,
}

pub fn read_rust_project_inputs(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<RustProjectInputs, SyncError> {
    let (has_library, binary_targets, toolchain) =
        presets::preflight_native_rust_with_settings(root, settings)?;
    Ok(RustProjectInputs {
        has_library,
        binary_targets,
        toolchain,
    })
}

pub fn preflight_rust_ci(
    root: &Path,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<RustProjectInputs, SyncError> {
    read_rust_project_inputs(root, settings)
}

pub fn preflight_gleam_ci(
    root: &Path,
    implementation: CiImplementation,
    settings: &BTreeMap<String, Vec<u8>>,
) -> Result<(), SyncError> {
    if implementation == CiImplementation::Rust {
        return Err(SyncError("Gleam CI requires a Gleam implementation".into()));
    }
    presets::preflight_gleam_generated_with_settings(root, implementation, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Project(PathBuf);

    impl Project {
        fn rust(binary: bool) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "acme-native-inputs-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("src")).unwrap();
            fs::write(
                root.join("Cargo.toml"),
                "[package]\nname = \"native\"\nversion = \"0.1.0\"\n\
                 edition = \"2024\"\nrust-version = \"1.88\"\n",
            )
            .unwrap();
            fs::write(
                root.join("Cargo.lock"),
                "version = 4\n\n[[package]]\nname = \"native\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
            fs::write(root.join("src/lib.rs"), "pub fn native() {}\n").unwrap();
            fs::write(
                root.join("rust-toolchain.toml"),
                "[toolchain]\nchannel = \"1.90\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
            )
            .unwrap();
            if binary {
                fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
            }
            Self(root)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn rust_inputs_preserve_library_and_binary_targets() {
        let project = Project::rust(true);
        let inputs = read_rust_project_inputs(&project.0, &BTreeMap::new()).unwrap();
        assert!(inputs.has_library);
        assert_eq!(inputs.binary_targets, vec![PathBuf::from("src/main.rs")]);
        assert_eq!(inputs.toolchain.channel, "1.90");
    }

    #[test]
    fn mixed_rust_inputs_preserve_inferred_library_examples() {
        let project = Project::rust(true);
        let manifest = project.0.join("Cargo.toml");
        let contents = fs::read_to_string(&manifest).unwrap();
        fs::write(
            manifest,
            format!("{contents}\n[[example]]\nname = \"demo\"\n"),
        )
        .unwrap();
        fs::create_dir(project.0.join("examples")).unwrap();
        fs::write(project.0.join("examples/demo.rs"), "fn main() {}\n").unwrap();
        let inputs = preflight_rust_ci(&project.0, &BTreeMap::new()).unwrap();
        assert!(inputs.has_library);
        assert_eq!(inputs.binary_targets, vec![PathBuf::from("src/main.rs")]);
    }

    #[test]
    fn generated_rust_cli_leaves_cargo_compatibility_to_cargo() {
        let project = Project::rust(true);
        fs::remove_file(project.0.join("src/lib.rs")).unwrap();
        fs::remove_file(project.0.join("Cargo.lock")).unwrap();
        fs::write(
            project.0.join("Cargo.toml"),
            "[package]\nname = \"native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let inputs = preflight_rust_ci(&project.0, &BTreeMap::new()).unwrap();
        assert!(!inputs.has_library);
        assert_eq!(inputs.binary_targets, vec![PathBuf::from("src/main.rs")]);
        assert_eq!(inputs.toolchain.channel, "1.90");
    }

    #[test]
    fn generated_rust_ci_preserves_explicit_library_targets() {
        let project = Project::rust(false);
        fs::rename(
            project.0.join("src/lib.rs"),
            project.0.join("src/native.rs"),
        )
        .unwrap();
        fs::write(
            project.0.join("Cargo.toml"),
            "[package]\nname = \"native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [lib]\npath = \"src/native.rs\"\n",
        )
        .unwrap();
        let inputs = preflight_rust_ci(&project.0, &BTreeMap::new()).unwrap();
        assert!(inputs.has_library);
        assert!(inputs.binary_targets.is_empty());
    }

    #[test]
    fn rust_ci_uses_native_toolchain_without_fallback() {
        let project = Project::rust(true);
        fs::remove_file(project.0.join("rust-toolchain.toml")).unwrap();
        let error = preflight_rust_ci(&project.0, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("rust-toolchain.toml"), "{error}");
    }

    #[test]
    fn library_inferred_targets_keep_the_missing_toolchain_diagnostic() {
        let project = Project::rust(false);
        let manifest = project.0.join("Cargo.toml");
        let contents = fs::read_to_string(&manifest).unwrap();
        fs::write(
            manifest,
            format!("{contents}\n[[example]]\nname = \"demo\"\n"),
        )
        .unwrap();
        fs::create_dir(project.0.join("examples")).unwrap();
        fs::write(project.0.join("examples/demo.rs"), "fn main() {}\n").unwrap();
        fs::remove_file(project.0.join("rust-toolchain.toml")).unwrap();
        let error = preflight_rust_ci(&project.0, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("rust-toolchain.toml"), "{error}");
    }

    #[test]
    fn native_prerequisites_read_planned_settings() {
        let project = Project::rust(false);
        let settings = BTreeMap::from([(
            "rust-toolchain.toml".to_owned(),
            b"[toolchain]\nchannel = \"1.91\"\ncomponents = [\"rustfmt\", \"clippy\"]\n".to_vec(),
        )]);
        let inputs = preflight_rust_ci(&project.0, &settings).unwrap();
        assert_eq!(inputs.toolchain.channel, "1.91");
        assert!(inputs.binary_targets.is_empty());
        assert!(
            fs::read_to_string(project.0.join("rust-toolchain.toml"))
                .unwrap()
                .contains("1.90")
        );
    }

    #[cfg(unix)]
    #[test]
    fn native_prerequisites_reject_symlinks() {
        let project = Project::rust(true);
        let manifest = project.0.join("Cargo.toml");
        fs::rename(&manifest, project.0.join("authored.toml")).unwrap();
        std::os::unix::fs::symlink("authored.toml", &manifest).unwrap();
        assert!(read_rust_project_inputs(&project.0, &BTreeMap::new()).is_err());
    }

    #[test]
    fn selected_gleam_ci_does_not_require_rust_manifests() {
        let project = Project::rust(false);
        for path in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
            fs::remove_file(project.0.join(path)).unwrap();
        }
        fs::write(project.0.join("gleam.toml"), "name = \"native\"\n").unwrap();
        preflight_gleam_ci(
            &project.0,
            crate::config::CiImplementation::Gleam,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(!project.0.join("Cargo.toml").exists());
    }

    #[test]
    fn native_rust_inputs_keep_bounded_workspace_rejection() {
        let project = Project::rust(true);
        let manifest = project.0.join("Cargo.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(manifest, format!("{text}\n[workspace]\n")).unwrap();
        assert!(read_rust_project_inputs(&project.0, &BTreeMap::new()).is_err());
    }

    #[test]
    fn native_inputs_require_a_real_project_root() {
        assert!(
            preflight_rust_ci(Path::new("/nonexistent-acme-native-root"), &BTreeMap::new())
                .is_err()
        );
    }
}
