use super::error;
use crate::external::ExternalToolRunner;
use crate::render::{SyncError, read_regular};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Stage(PathBuf);

impl Stage {
    pub(super) fn new(root: &Path, tools: &impl ExternalToolRunner) -> Result<Self, SyncError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temporary = std::env::temp_dir().canonicalize().map_err(error)?;
        for _ in 0..128 {
            let path = temporary.join(format!(
                "acme-trellis-stage-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => {
                    let stage = Self(path);
                    let mut manifests = BTreeSet::new();
                    stage.mirror(root, Path::new(""), &mut manifests)?;
                    fs::create_dir_all(stage.0.join(".github/workflows")).map_err(error)?;
                    stage.initialize_git(root, tools, manifests)?;
                    return Ok(stage);
                }
                Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(error(source)),
            }
        }
        Err(error("cannot allocate private Trellis workspace"))
    }

    pub(super) fn root(&self) -> &Path {
        &self.0
    }

    fn initialize_git(
        &self,
        root: &Path,
        tools: &impl ExternalToolRunner,
        manifests: BTreeSet<PathBuf>,
    ) -> Result<(), SyncError> {
        let discovered = tools
            .run(
                root,
                "git",
                &[
                    "ls-files",
                    "-z",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "--",
                    "*gleam.toml",
                ],
            )
            .map_err(error)?;
        tools
            .run(
                &self.0,
                "git",
                &["init", "--quiet", "--template=", "--initial-branch=acme"],
            )
            .map_err(error)?;
        let exclude = tools
            .run(root, "git", &["rev-parse", "--git-path", "info/exclude"])
            .map_err(error)?;
        let exclude = std::str::from_utf8(&exclude).map_err(error)?.trim_end();
        if let Some(bytes) = read_regular(&root.join(exclude))? {
            let path = self.0.join(".git/info/exclude");
            fs::create_dir_all(path.parent().expect("exclude has a parent")).map_err(error)?;
            fs::write(path, bytes).map_err(error)?;
        }
        for manifest in manifests {
            let path = self
                .0
                .join(manifest.parent().expect("manifest has a parent"))
                .join(".gitignore");
            let mut bytes = read_regular(&path)?.unwrap_or_default();
            if !bytes.is_empty() && !bytes.ends_with(b"\n") {
                bytes.push(b'\n');
            }
            bytes.extend_from_slice(b"/gleam.toml\n!/gleam.toml/\n");
            fs::write(path, bytes).map_err(error)?;
        }
        for path in std::str::from_utf8(&discovered)
            .map_err(error)?
            .split_terminator('\0')
        {
            let relative = Path::new(path);
            if relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            {
                return Err(error("unsafe discovered Trellis manifest path"));
            }
            if relative.file_name().is_none_or(|name| name != "gleam.toml") {
                continue;
            }
            if !self.0.join(relative).is_file() {
                return Err(error(format!("missing staged Trellis manifest: {path}")));
            }
            tools
                .run(
                    &self.0,
                    "git",
                    &["--literal-pathspecs", "add", "--force", "--", path],
                )
                .map_err(error)?;
        }
        Ok(())
    }

    fn mirror(
        &self,
        root: &Path,
        relative: &Path,
        manifests: &mut BTreeSet<PathBuf>,
    ) -> Result<(), SyncError> {
        for entry in fs::read_dir(root.join(relative)).map_err(error)? {
            let entry = entry.map_err(error)?;
            let path = relative.join(entry.file_name());
            let kind = entry.file_type().map_err(error)?;
            if kind.is_dir() {
                if entry.file_name() != ".git" {
                    self.mirror(root, &path, manifests)?;
                }
                continue;
            }
            let input = path.extension().is_some_and(|ext| ext == "toml")
                || path.file_name().is_some_and(|name| {
                    matches!(name.to_str(), Some(".tool-versions" | ".gitignore"))
                })
                || path.starts_with(".github/workflows");
            if kind.is_symlink() && root.join(&path).is_dir() {
                return Err(error(format!(
                    "symlink directory in Trellis inputs: {}",
                    path.display()
                )));
            }
            if input {
                let bytes = read_regular(&root.join(&path))?
                    .ok_or_else(|| error("Trellis input disappeared during staging"))?;
                let target = self.0.join(&path);
                fs::create_dir_all(target.parent().expect("input has a parent")).map_err(error)?;
                fs::write(target, bytes).map_err(error)?;
                if path.file_name().is_some_and(|name| name == "gleam.toml") {
                    manifests.insert(path);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
