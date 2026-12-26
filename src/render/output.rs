use super::{CiStep, PlannedOutput, TemplateInputs, final_byte_plan};
use crate::FactoryConfig;
use crate::config::{
    BypassActorConfig, BypassActorType, BypassMode, CiImplementation, CiProjectCheck,
    CiReusableWorkflowCall, GleamCiConfig, RequiredStatusCheckConfig, RulesetTargetRef,
    RustCoordinatedReleaseConfig, TrellisHexReleaseConfig,
};
use crate::presets::{LibraryInputs, Preset};
use std::fmt::{self, Write as _};
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub struct RenderError(String);

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

/// Render M2-only CLI configurations; library presets, enabled agents, and enabled release-intent need root-aware APIs.
pub fn render_to_directory(config: &FactoryConfig, destination: &Path) -> Result<(), RenderError> {
    if let Ok(preset @ (Preset::RustLibrary | Preset::GleamLibrary | Preset::Mixed)) =
        crate::presets::select(config)
    {
        let name = match preset {
            Preset::RustLibrary => "Rust",
            Preset::GleamLibrary => "Gleam",
            Preset::Mixed => "Mixed-language",
            Preset::RustCli => unreachable!(),
        };
        return Err(RenderError(format!(
            "{name} library rendering requires an explicit repository root; use render_to_directory_with_compiled_inputs"
        )));
    }
    if config
        .modules
        .release_intent
        .as_ref()
        .is_some_and(|module| module.enabled)
    {
        return Err(RenderError(
            "enabled release_intent rendering requires an explicit repository root; use render_to_directory_with_compiled_inputs"
                .to_owned(),
        ));
    }
    render_to_directory_with_compiled_inputs(config, Path::new("."), destination, None)
}

/// Render the full inventory from captured, validated review bytes. Never compile.
///
/// `repository` supplies authored prerequisites. Paths resolve against the process
/// working directory. Enabled agents require `compiled_inputs`; supplied inputs
/// are always validated before creating the destination.
pub fn render_to_directory_with_compiled_inputs(
    config: &FactoryConfig,
    repository: &Path,
    destination: &Path,
    compiled_inputs: Option<&Path>,
) -> Result<(), RenderError> {
    let plan = final_byte_plan(
        config,
        repository,
        compiled_inputs,
        &std::collections::BTreeMap::new(),
    )
    .map_err(|error| RenderError(error.to_string()))?;
    let destination =
        std::path::absolute(destination).map_err(|error| io_error(destination, &error))?;
    if destination
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(RenderError(
            "render destination must not contain parent (..) components".to_owned(),
        ));
    }
    let destination = super::resolve_os_root_alias(&destination);
    check_ancestors(&destination)?;
    match fs::read_dir(&destination) {
        Ok(mut entries) => {
            if let Some(entry) = entries.next() {
                entry.map_err(|error| io_error(&destination, &error))?;
                return Err(RenderError(format!(
                    "refusing nonempty render destination {}; use sync to update a project",
                    destination.display()
                )));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error(&destination, &error)),
    }

    create_directories(&destination)?;
    for output in plan.outputs {
        let path = destination.join(output.path);
        create_directories(path.parent().expect("planned output has a parent"))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| io_error(&path, &error))?;
        file.write_all(&output.contents)
            .map_err(|error| io_error(&path, &error))?;
    }
    Ok(())
}

pub(super) fn render_output(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<u8>, RenderError> {
    if let Some(rendered) = render_specialized_output(output, preset, library_inputs)? {
        return Ok(rendered);
    }
    let substitutions = output_substitutions(output, preset, library_inputs)?;
    let pin_substitutions = crate::action_pins::substitutions().map_err(RenderError)?;
    let template_bytes = resolve_template_bytes(output);
    let template = std::str::from_utf8(template_bytes)
        .map_err(|error| RenderError(format!("invalid template for {}: {error}", output.path)))?;
    let template = template.replace("\r\n", "\n").replace('\r', "\n");
    let mut remaining = template.as_str();
    let mut rendered = String::new();
    while let Some((before, after)) = remaining.split_once("@@ACME_") {
        rendered.push_str(before);
        let (key, rest) = after.split_once("@@").ok_or_else(|| {
            RenderError(format!(
                "unclosed placeholder in template for {}",
                output.path
            ))
        })?;
        let value = substitutions
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
            .or_else(|| {
                pin_substitutions
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.as_str())
            })
            .ok_or_else(|| RenderError(format!("unknown placeholder {key} in {}", output.path)))?;
        rendered.push_str(value);
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn render_specialized_output(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Option<Vec<u8>>, RenderError> {
    match &output.inputs {
        TemplateInputs::Labels { labels } => {
            let value = serde_json::to_value(labels)
                .map_err(|error| RenderError(format!("cannot render labels: {error}")))?;
            let mut bytes = serde_json::to_vec_pretty(&value)
                .map_err(|error| RenderError(format!("cannot render labels: {error}")))?;
            bytes.push(b'\n');
            Ok(Some(bytes))
        }
        TemplateInputs::IssueFormPolicy {
            blank_issues_enabled,
        } => Ok(Some(
            format!("blank_issues_enabled: {blank_issues_enabled}\n").into_bytes(),
        )),
        TemplateInputs::Release { repository, label } => Ok(Some(render_release(
            output.template,
            repository,
            label.as_str(),
            output
                .tool_versions
                .get("cargo-dist")
                .ok_or_else(|| RenderError("missing resolved cargo-dist dependency".into()))?,
        )?)),
        TemplateInputs::ReleaseCoordinated { repository, config } => match output.path {
            ".github/workflows/acme-release.yml" => {
                Ok(Some(render_rust_coordinated_workflow(repository, config)?))
            }
            ".github/acme/release.py" => {
                Ok(Some(render_rust_coordinated_helper(repository, config)))
            }
            _ => Err(RenderError(format!(
                "unexpected path {} for rust_coordinated release",
                output.path
            ))),
        },
        TemplateInputs::ReleaseTrellisHex { repository, config } => match output.path {
            ".github/workflows/acme-release.yml" => {
                Ok(Some(render_trellis_hex_workflow(repository, config)?))
            }
            ".github/acme/release.py" => Ok(Some(render_trellis_hex_helper(repository, config))),
            _ => Err(RenderError(format!(
                "unexpected path {} for trellis_hex release",
                output.path
            ))),
        },
        TemplateInputs::ReleaseDist {
            binary,
            include,
            targets,
        } => Ok(Some(render_release_dist(
            output.template,
            binary.as_str(),
            include,
            targets,
        )?)),
        TemplateInputs::Ci {
            required_check,
            steps,
            preparation_config_path,
            implementation,
            msrv,
            gleam,
            project_checks,
            workflows,
        } if *implementation != CiImplementation::Rust
            || msrv.is_some()
            || !project_checks.is_empty()
            || !workflows.is_empty() =>
        {
            let steps = preparation_steps(steps, preparation_config_path.as_deref());
            Ok(Some(render_ci_workflow(
                required_check,
                &steps,
                *implementation,
                msrv.as_deref(),
                gleam.as_ref(),
                project_checks,
                workflows,
                preset,
                library_inputs,
            )?))
        }
        _ => Ok(None),
    }
}

fn resolve_template_bytes(output: &PlannedOutput) -> &[u8] {
    match (&output.inputs, output.path) {
        (
            TemplateInputs::ReleaseIntent {
                config:
                    crate::config::ReleaseIntentModuleConfig {
                        settings: crate::config::ReleaseIntentSettings::Trellis { .. },
                        ..
                    },
                ..
            },
            ".github/workflows/changelog-check.yml",
        ) => {
            &include_bytes!("../../modules/release-intent/assets/changelog-check-trellis.yml.tmpl")
                [..]
        }
        (
            TemplateInputs::ReleaseIntent {
                config:
                    crate::config::ReleaseIntentModuleConfig {
                        settings: crate::config::ReleaseIntentSettings::Trellis { .. },
                        ..
                    },
                ..
            },
            ".github/workflows/release-intent.yml",
        ) => {
            &include_bytes!("../../modules/release-intent/assets/release-intent-trellis.yml.tmpl")[..]
        }
        _ => output.template,
    }
}

fn render_release(
    template: &[u8],
    repository: &str,
    label: &str,
    dist_version: &semver::Version,
) -> Result<Vec<u8>, RenderError> {
    let template = std::str::from_utf8(template)
        .map_err(|error| RenderError(format!("invalid release template: {error}")))?;
    // Use one pass to prevent the renderer from treating inserted data as a token.
    let mut rendered = String::new();
    let mut remaining = template;
    while let Some((before, after)) = remaining.split_once("__ACME_") {
        rendered.push_str(before);
        let (key, rest) = after
            .split_once("__")
            .ok_or_else(|| RenderError("unclosed release placeholder".to_owned()))?;
        rendered.push_str(&match key {
            "REPOSITORY" => json_string(repository),
            "RELEASE_LABEL" => json_string(label),
            "DIST_VERSION" => dist_version.to_string(),
            _ => return Err(RenderError(format!("unknown release placeholder {key}"))),
        });
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn render_rust_coordinated_workflow(
    repository: &str,
    config: &RustCoordinatedReleaseConfig,
) -> Result<Vec<u8>, RenderError> {
    let pins = crate::action_pins::substitutions().map_err(RenderError)?;
    let checkout = action_pin(pins, "PIN_ACTIONS_CHECKOUT")?;
    let rust_toolchain = action_pin(pins, "PIN_DTOLNAY_RUST_TOOLCHAIN")?;
    let rust_cache = action_pin(pins, "PIN_SWATINEM_RUST_CACHE")?;

    let mut yaml = String::from(
        "name: Release\n\non:\n  pull_request:\n    types: [closed]\n\npermissions:\n  contents: read\n  pull-requests: read\n\njobs:\n  verify:\n    name: Verify approved Rust release\n    if: github.event_name == 'pull_request' && github.event.action == 'closed'\n    runs-on: ubuntu-latest\n    outputs:\n      commit_sha: ${{ steps.approval.outputs.commit_sha }}\n    steps:\n",
    );
    let _ = writeln!(yaml, "      - uses: {checkout}");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(
        yaml,
        "          ref: ${{{{ github.event.repository.default_branch }}}}"
    );
    let _ = writeln!(yaml, "          persist-credentials: false");
    let _ = writeln!(yaml, "      - id: approval");
    let _ = writeln!(
        yaml,
        "        if: github.event.pull_request.merged == true && contains(github.event.pull_request.labels.*.name, 'release')"
    );
    let _ = writeln!(yaml, "        env:");
    let _ = writeln!(yaml, "          GH_TOKEN: ${{{{ secrets.GITHUB_TOKEN }}}}");
    let _ = writeln!(yaml, "        run: python3 .github/acme/release.py --check");
    let _ = writeln!(
        yaml,
        "\n  publish:\n    name: Publish Rust release\n    needs: [verify]\n    if: needs.verify.outputs.commit_sha != ''\n    runs-on: ubuntu-latest\n    permissions:\n      contents: write\n      pull-requests: read\n    outputs:\n      tag: ${{{{ steps.release.outputs.tag }}}}\n      commit_sha: ${{{{ steps.release.outputs.commit_sha }}}}\n    steps:"
    );
    let _ = writeln!(yaml, "      - uses: {checkout}");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(
        yaml,
        "          ref: ${{{{ needs.verify.outputs.commit_sha }}}}"
    );
    let _ = writeln!(yaml, "          fetch-depth: 0");
    let _ = writeln!(yaml, "      - uses: {rust_toolchain}");
    let _ = writeln!(yaml, "      - uses: {rust_cache}");
    let _ = writeln!(yaml, "      - id: release");
    let _ = writeln!(yaml, "        name: Execute coordinated Rust release");
    let _ = writeln!(yaml, "        env:");
    let _ = writeln!(
        yaml,
        "          ACME_REPOSITORY: {}",
        yaml_scalar(repository)
    );
    let _ = writeln!(
        yaml,
        "          ACME_COMMIT_SHA: ${{{{ needs.verify.outputs.commit_sha }}}}"
    );
    let _ = writeln!(yaml, "          GH_TOKEN: ${{{{ secrets.GITHUB_TOKEN }}}}");
    if let Some(secret) = config
        .crates_io_token_secret
        .as_deref()
        .filter(|_| config.crates_io)
    {
        let _ = writeln!(
            yaml,
            "          CARGO_REGISTRY_TOKEN: ${{{{ secrets.{secret} }}}}"
        );
    }
    let _ = writeln!(yaml, "        run: python3 .github/acme/release.py");

    if let Some(post_publish) = config.post_publish_workflow.as_deref() {
        let _ = writeln!(yaml, "\n  post-publish:");
        let _ = writeln!(yaml, "    name: Post-publish");
        let _ = writeln!(yaml, "    needs: [publish]");
        let _ = writeln!(yaml, "    permissions:");
        let _ = writeln!(yaml, "      contents: write");
        let _ = writeln!(yaml, "    uses: {post_publish}");
        let _ = writeln!(yaml, "    with:");
        let _ = writeln!(yaml, "      tag: ${{{{ needs.publish.outputs.tag }}}}");
        let _ = writeln!(
            yaml,
            "      commit_sha: ${{{{ needs.publish.outputs.commit_sha }}}}"
        );
    }

    Ok(yaml.into_bytes())
}

fn render_rust_coordinated_helper(
    repository: &str,
    config: &RustCoordinatedReleaseConfig,
) -> Vec<u8> {
    let crates_io = if config.crates_io { "True" } else { "False" };
    let cargo_dist = if config.cargo_dist.is_some() {
        "True"
    } else {
        "False"
    };
    let repo_json = json_string(repository);
    let mut script = format!(
        r#"#!/usr/bin/env python3
"""Managed coordinated Rust release helper generated by acme."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.request
from pathlib import Path
from typing import Protocol

REPOSITORY = {repo_json}
CRATES_IO = {crates_io}
CARGO_DIST = {cargo_dist}
"#
    );
    script.push_str(RUST_COORDINATED_HELPER_BODY);
    script.into_bytes()
}

const RUST_COORDINATED_HELPER_BODY: &str = r#"

class ReleaseError(RuntimeError):
    """Fail closed when release state conflicts or publication fails."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ReleaseError(message)


def mapping(value: object) -> dict:
    require(isinstance(value, dict), "missing or invalid PR or repository evidence")
    return value


def approved_pr(pr: dict, repo: dict, number: int) -> str:
    require(type(pr.get("number")) is int and pr["number"] == number, "PR identity mismatch")
    require(pr.get("merged") is True and pr.get("state") == "closed", "release PR is not merged")
    labels = pr.get("labels")
    require(isinstance(labels, list) and any(
        isinstance(label, dict) and label.get("name") == "release" for label in labels
    ), "PR does not carry the release label")
    base, head = mapping(pr.get("base")), mapping(pr.get("head"))
    require(mapping(base.get("repo")).get("id") == repo["id"]
            and mapping(head.get("repo")).get("id") == repo["id"]
            and base.get("ref") == repo["default_branch"],
            "release PR must use this repository and its default branch")
    merger = mapping(pr.get("merged_by"))
    require(merger.get("type") == "User" and type(merger.get("id")) is int
            and merger["id"] > 0, "release PR must be merged by a GitHub human account")
    revision = pr.get("merge_commit_sha")
    require(isinstance(revision, str) and re.fullmatch(r"[0-9a-f]{40}", revision),
            "invalid approved merge commit SHA")
    return revision


def github_json(endpoint: str) -> dict:
    result = subprocess.run(
        ["gh", "api", "--hostname", "github.com", "--method", "GET", endpoint],
        check=True, text=True, capture_output=True,
    )
    return mapping(json.loads(result.stdout))


def resolve_approved_commit() -> str:
    require(os.environ.get("GITHUB_EVENT_NAME") == "pull_request",
            "publication requires a closed release PR event")
    event_path = os.environ.get("GITHUB_EVENT_PATH")
    require(bool(event_path), "missing PR event evidence")
    event = mapping(json.loads(Path(event_path).read_text(encoding="utf-8")))
    require(event.get("action") == "closed", "publication requires a closed release PR event")
    number = event.get("number")
    require(type(number) is int and number > 0, "missing PR identity")
    require(os.environ.get("GITHUB_REPOSITORY") == REPOSITORY, "workflow repository mismatch")
    prefix = "repos/" + REPOSITORY
    repo = github_json(prefix)
    require(repo.get("full_name") == REPOSITORY and type(repo.get("id")) is int
            and repo["id"] > 0 and isinstance(repo.get("default_branch"), str)
            and bool(repo["default_branch"]), "authenticated repository identity mismatch")
    event_repo = mapping(event.get("repository"))
    require(event_repo.get("id") == repo["id"] and event_repo.get("full_name") == REPOSITORY,
            "event repository identity mismatch")
    event_sha = approved_pr(mapping(event.get("pull_request")), repo, number)
    revision = approved_pr(github_json(prefix + "/pulls/" + str(number)), repo, number)
    require(revision == event_sha, "event and authenticated PR merge commits conflict")
    return revision


class RustReleaseAdapter(Protocol):
    def get_tag_sha(self, tag: str) -> str | None: ...
    def create_tag(self, tag: str, commit_sha: str) -> None: ...
    def crate_version_exists(self, crate: str, version: str) -> bool: ...
    def publish_crate(self, crate: str, version: str) -> None: ...
    def publish_cargo_dist(self, tag: str, commit_sha: str) -> None: ...


class SubprocessRustReleaseAdapter:
    """Execute git, crates.io, and cargo-dist operations via pinned CLI tools."""

    def _run(self, cmd: list[str], *, check: bool = True) -> subprocess.CompletedProcess[str]:
        return subprocess.run(cmd, check=check, text=True, capture_output=True)

    def get_tag_sha(self, tag: str) -> str | None:
        res = self._run(["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"], check=False)
        return res.stdout.strip() if res.returncode == 0 else None

    def create_tag(self, tag: str, commit_sha: str) -> None:
        self._run(["git", "tag", "-a", tag, commit_sha, "-m", f"Release {tag}"])
        self._run(["git", "push", "origin", f"refs/tags/{tag}"])

    def crate_version_exists(self, crate: str, version: str) -> bool:
        req = urllib.request.Request(
            f"https://crates.io/api/v1/crates/{crate}/{version}",
            headers={"User-Agent": f"acme-release ({REPOSITORY})"},
        )
        try:
            with urllib.request.urlopen(req, timeout=15) as resp:
                return resp.status == 200
        except urllib.error.HTTPError as err:
            if err.code == 404:
                return False
            raise ReleaseError(f"crates.io lookup failed for {crate}@{version}: HTTP {err.code}") from err

    def publish_crate(self, crate: str, version: str) -> None:
        if not os.environ.get("CARGO_REGISTRY_TOKEN"):
            raise ReleaseError("CARGO_REGISTRY_TOKEN is required to publish to crates.io")
        self._run(["cargo", "publish", "--locked", "-p", crate])

    def publish_cargo_dist(self, tag: str, commit_sha: str) -> None:
        self._run(["dist", "build", "--artifacts=all"])
        self._run(["gh", "release", "create", tag, "--target", commit_sha, "--generate-notes"])


def execute_coordinated_release(
    *,
    crate: str,
    version: str,
    commit_sha: str,
    adapter: RustReleaseAdapter,
    crates_io: bool = CRATES_IO,
    cargo_dist: bool = CARGO_DIST,
) -> list[str]:
    """Run ordered tag -> crates.io -> cargo-dist publication with idempotent retry."""
    tag = f"v{version}"
    actions: list[str] = []
    existing_sha = adapter.get_tag_sha(tag)
    if existing_sha is not None and existing_sha != commit_sha:
        raise ReleaseError(
            f"tag {tag} already points to {existing_sha}, refusing to publish {commit_sha}"
        )
    if existing_sha is None:
        adapter.create_tag(tag, commit_sha)
        actions.append(f"tag:{tag}")
    else:
        actions.append(f"tag-verified:{tag}")

    if crates_io:
        if adapter.crate_version_exists(crate, version):
            actions.append(f"crates-io-skip:{crate}@{version}")
        else:
            adapter.publish_crate(crate, version)
            actions.append(f"crates-io-publish:{crate}@{version}")

    if cargo_dist:
        adapter.publish_cargo_dist(tag, commit_sha)
        actions.append(f"cargo-dist:{tag}")

    return actions


def load_root_crate(root: Path) -> tuple[str, str]:
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    package = manifest.get("package") or {}
    name = package.get("name")
    version = package.get("version")
    if not isinstance(name, str) or not isinstance(version, str):
        raise ReleaseError("Cargo.toml must declare literal package.name and package.version")
    return name, version


def main() -> int:
    try:
        require(sys.argv[1:] in ([], ["--check"]), "unsupported release arguments")
        commit_sha = resolve_approved_commit()
        github_output = os.environ.get("GITHUB_OUTPUT")
        if sys.argv[1:] == ["--check"]:
            if github_output:
                with open(github_output, "a", encoding="utf-8") as out:
                    out.write(f"commit_sha={commit_sha}\n")
            print(json.dumps({"repository": REPOSITORY, "commit_sha": commit_sha}))
            return 0
        require(os.environ.get("ACME_COMMIT_SHA") == commit_sha,
                "publication commit conflicts with approved release PR")
        checkout_sha = subprocess.run(
            ["git", "rev-parse", "HEAD"], check=True, text=True, capture_output=True,
        ).stdout.strip()
        require(checkout_sha == commit_sha, "checkout is not the approved release merge commit")
        crate, version = load_root_crate(Path.cwd())
        actions = execute_coordinated_release(
            crate=crate,
            version=version,
            commit_sha=commit_sha,
            adapter=SubprocessRustReleaseAdapter(),
        )
    except (OSError, ValueError, subprocess.CalledProcessError, ReleaseError) as err:
        print(f"release failed: {err}", file=sys.stderr)
        return 1
    if github_output:
        with open(github_output, "a", encoding="utf-8") as out:
            out.write(f"tag=v{version}\ncommit_sha={commit_sha}\n")
    print(json.dumps({"repository": REPOSITORY, "tag": f"v{version}", "actions": actions}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
"#;

fn render_trellis_hex_workflow(
    repository: &str,
    config: &TrellisHexReleaseConfig,
) -> Result<Vec<u8>, RenderError> {
    let pins = crate::action_pins::substitutions().map_err(RenderError)?;
    let checkout = action_pin(pins, "PIN_ACTIONS_CHECKOUT")?;
    let mise = action_pin(pins, "PIN_JDX_MISE_ACTION")?;
    let app_token = action_pin(pins, "PIN_ACTIONS_CREATE_GITHUB_APP_TOKEN")?;

    let mut yaml = String::from(
        "name: Release\n\non:\n  workflow_dispatch:\n  push:\n    branches:\n      - main\n\npermissions:\n  contents: write\n  pull-requests: write\n\njobs:\n",
    );
    if let Some(qualify) = config.qualification_workflow.as_deref() {
        let _ = writeln!(yaml, "  qualify:");
        let _ = writeln!(yaml, "    name: Qualify release commit");
        let _ = writeln!(yaml, "    uses: {qualify}");
        let _ = writeln!(yaml, "    with:");
        let _ = writeln!(yaml, "      commit_sha: ${{{{ github.sha }}}}");
        let _ = writeln!(yaml);
    }

    let _ = writeln!(yaml, "  publish:");
    let _ = writeln!(yaml, "    name: Publish Trellis Hex release");
    if config.qualification_workflow.is_some() {
        let _ = writeln!(yaml, "    needs: [qualify]");
    }
    let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
    let _ = writeln!(yaml, "    steps:");
    let _ = writeln!(yaml, "      - uses: {checkout}");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(yaml, "          ref: ${{{{ github.sha }}}}");
    let _ = writeln!(yaml, "      - id: app-token");
    let _ = writeln!(yaml, "        uses: {app_token}");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(
        yaml,
        "          app-id: ${{{{ secrets.{} }}}}",
        config.app_id_secret
    );
    let _ = writeln!(
        yaml,
        "          private-key: ${{{{ secrets.{} }}}}",
        config.app_private_key_secret
    );
    let _ = writeln!(yaml, "      - uses: {mise}");
    let _ = writeln!(yaml, "      - name: Execute Trellis Hex release");
    let _ = writeln!(yaml, "        env:");
    let _ = writeln!(
        yaml,
        "          ACME_REPOSITORY: {}",
        yaml_scalar(repository)
    );
    let _ = writeln!(yaml, "          ACME_COMMIT_SHA: ${{{{ github.sha }}}}");
    let _ = writeln!(
        yaml,
        "          HEX_API_KEY: ${{{{ secrets.{} }}}}",
        config.hex_api_key_secret
    );
    let _ = writeln!(
        yaml,
        "          GITHUB_TOKEN: ${{{{ steps.app-token.outputs.token }}}}"
    );
    let _ = writeln!(yaml, "        run: python3 .github/acme/release.py");

    Ok(yaml.into_bytes())
}

fn render_trellis_hex_helper(repository: &str, config: &TrellisHexReleaseConfig) -> Vec<u8> {
    let workspace = if config.workspace { "True" } else { "False" };
    let lockfile_refresh = if config.lockfile_refresh {
        "True"
    } else {
        "False"
    };
    let require_sbom = if config.require_sbom_attestation {
        "True"
    } else {
        "False"
    };
    let repo_json = json_string(repository);
    let mut script = format!(
        r#"#!/usr/bin/env python3
"""Managed Trellis/Hex release helper generated by acme."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tomllib
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol

REPOSITORY = {repo_json}
WORKSPACE = {workspace}
LOCKFILE_REFRESH = {lockfile_refresh}
REQUIRE_SBOM_ATTESTATION = {require_sbom}
"#
    );
    script.push_str(TRELLIS_HEX_HELPER_BODY);
    script.into_bytes()
}

const TRELLIS_HEX_HELPER_BODY: &str = r#"


class ReleaseError(RuntimeError):
    """Fail closed when tags, dependencies, checksums, or SBOM attestations conflict."""


@dataclass(frozen=True)
class WorkspacePackage:
    name: str
    version: str
    dependencies: tuple[str, ...] = ()


class HexReleaseAdapter(Protocol):
    def get_tag_sha(self, tag: str) -> str | None: ...
    def create_tag(self, tag: str, commit_sha: str) -> None: ...
    def hex_version_exists(self, package: str, version: str) -> bool: ...
    def publish_hex(self, package: str, version: str) -> None: ...
    def github_release_exists(self, tag: str) -> bool: ...
    def create_github_release(self, tag: str, commit_sha: str) -> None: ...
    def refresh_lockfile_pr(self, commit_sha: str) -> bool: ...


class SubprocessHexReleaseAdapter:
    """Execute git, Hex, Trellis, and GitHub Release operations via CLI tools."""

    def _run(self, cmd: list[str], *, check: bool = True) -> subprocess.CompletedProcess[str]:
        return subprocess.run(cmd, check=check, text=True, capture_output=True)

    def get_tag_sha(self, tag: str) -> str | None:
        res = self._run(["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"], check=False)
        return res.stdout.strip() if res.returncode == 0 else None

    def create_tag(self, tag: str, commit_sha: str) -> None:
        self._run(["git", "tag", "-a", tag, commit_sha, "-m", f"Release {tag}"])
        self._run(["git", "push", "origin", f"refs/tags/{tag}"])

    def hex_version_exists(self, package: str, version: str) -> bool:
        req = urllib.request.Request(
            f"https://hex.pm/api/packages/{package}/releases/{version}",
            headers={"User-Agent": f"acme-release ({REPOSITORY})"},
        )
        try:
            with urllib.request.urlopen(req, timeout=15) as resp:
                return resp.status == 200
        except urllib.error.HTTPError as err:
            if err.code == 404:
                return False
            raise ReleaseError(f"hex.pm lookup failed for {package}@{version}: HTTP {err.code}") from err

    def publish_hex(self, package: str, version: str) -> None:
        if not os.environ.get("HEX_API_KEY"):
            raise ReleaseError("HEX_API_KEY is required to publish to Hex")
        if WORKSPACE:
            self._run(["trellis", "release", "publish", "--package", package])
        else:
            self._run(["gleam", "publish", "--yes"])

    def github_release_exists(self, tag: str) -> bool:
        res = self._run(["gh", "release", "view", tag], check=False)
        return res.returncode == 0

    def create_github_release(self, tag: str, commit_sha: str) -> None:
        self._run(["gh", "release", "create", tag, "--target", commit_sha, "--generate-notes"])

    def refresh_lockfile_pr(self, commit_sha: str) -> bool:
        res = self._run(["trellis", "lockfile", "refresh-pr", "--commit", commit_sha], check=False)
        return res.returncode == 0


def topological_order(packages: list[WorkspacePackage]) -> list[WorkspacePackage]:
    """Order workspace packages so dependencies always publish before dependents."""
    by_name = {pkg.name: pkg for pkg in packages}
    visited: set[str] = set()
    visiting: set[str] = set()
    ordered: list[WorkspacePackage] = []

    def visit(pkg_name: str) -> None:
        if pkg_name in visited:
            return
        if pkg_name in visiting:
            raise ReleaseError(f"dependency cycle involving {pkg_name}")
        visiting.add(pkg_name)
        pkg = by_name[pkg_name]
        for dep in pkg.dependencies:
            if dep in by_name:
                visit(dep)
        visiting.remove(pkg_name)
        visited.add(pkg_name)
        ordered.append(pkg)

    for pkg in packages:
        visit(pkg.name)
    return ordered


def execute_trellis_hex_release(
    *,
    packages: list[WorkspacePackage],
    commit_sha: str,
    adapter: HexReleaseAdapter,
    workspace: bool = WORKSPACE,
    lockfile_refresh: bool = LOCKFILE_REFRESH,
    max_lockfile_attempts: int = 3,
) -> list[str]:
    """Publish single or workspace Hex packages with per-package tags and retry resumption."""
    ordered = topological_order(packages) if workspace else packages
    actions: list[str] = []

    for pkg in ordered:
        tag = f"{pkg.name}/v{pkg.version}" if workspace else f"v{pkg.version}"
        existing_sha = adapter.get_tag_sha(tag)
        if existing_sha is not None and existing_sha != commit_sha:
            raise ReleaseError(
                f"tag {tag} points to {existing_sha}, refusing to publish {commit_sha}"
            )
        if adapter.hex_version_exists(pkg.name, pkg.version):
            actions.append(f"hex-skip:{pkg.name}@{pkg.version}")
        else:
            adapter.publish_hex(pkg.name, pkg.version)
            actions.append(f"hex-publish:{pkg.name}@{pkg.version}")
        if existing_sha is None:
            adapter.create_tag(tag, commit_sha)
            actions.append(f"tag:{tag}")
        else:
            actions.append(f"tag-verified:{tag}")
        if adapter.github_release_exists(tag):
            actions.append(f"release-verified:{tag}")
        else:
            adapter.create_github_release(tag, commit_sha)
            actions.append(f"release:{tag}")

    if lockfile_refresh:
        for attempt in range(1, max_lockfile_attempts + 1):
            if adapter.refresh_lockfile_pr(commit_sha):
                actions.append(f"lockfile-refresh:attempt-{attempt}")
                break
        else:
            raise ReleaseError("lockfile refresh PR failed after max retries")

    return actions


def verify_native_qualification_and_sbom(
    *,
    merge_commit_sha: str,
    qualified_commit_sha: str,
    archive_bytes: bytes,
    expected_archive_sha256: str,
    sbom_bytes: bytes | None,
    expected_sbom_sha256: str | None,
    original_sbom_attestation_verified: bool,
    require_sbom_attestation: bool = REQUIRE_SBOM_ATTESTATION,
) -> str:
    """Verify exact commit, checksums, and original SBOM attestation without fabricating new SBOMs."""
    if merge_commit_sha != qualified_commit_sha:
        raise ReleaseError(
            f"qualified commit {qualified_commit_sha} does not match merge commit {merge_commit_sha}"
        )
    actual_archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    if actual_archive_sha != expected_archive_sha256:
        raise ReleaseError("native archive SHA-256 mismatch")
    if require_sbom_attestation:
        if sbom_bytes is None or expected_sbom_sha256 is None:
            raise ReleaseError("missing original SBOM artifact for required attestation")
        actual_sbom_sha = hashlib.sha256(sbom_bytes).hexdigest()
        if actual_sbom_sha != expected_sbom_sha256:
            raise ReleaseError("original SBOM SHA-256 mismatch")
        if not original_sbom_attestation_verified:
            raise ReleaseError(
                "original SBOM attestation is unverified; refusing to fabricate a replacement SBOM"
            )
    return actual_archive_sha


def load_packages(root: Path) -> list[WorkspacePackage]:
    if not WORKSPACE:
        manifest = tomllib.loads((root / "gleam.toml").read_text(encoding="utf-8"))
        name = manifest.get("name")
        version = manifest.get("version")
        if not isinstance(name, str) or not isinstance(version, str):
            raise ReleaseError("gleam.toml must declare literal name and version")
        return [WorkspacePackage(name=name, version=version)]
    packages: list[WorkspacePackage] = []
    for path in sorted(root.glob("**/gleam.toml")):
        if ".git" in path.parts or "build" in path.parts:
            continue
        manifest = tomllib.loads(path.read_text(encoding="utf-8"))
        name = manifest.get("name")
        version = manifest.get("version")
        deps = tuple(sorted((manifest.get("dependencies") or {}).keys()))
        if isinstance(name, str) and isinstance(version, str):
            packages.append(WorkspacePackage(name=name, version=version, dependencies=deps))
    if not packages:
        raise ReleaseError("no Gleam workspace packages found")
    return packages


def main() -> int:
    commit_sha = os.environ.get("ACME_COMMIT_SHA", "").strip()
    if not commit_sha:
        print("missing ACME_COMMIT_SHA", file=sys.stderr)
        return 1
    try:
        packages = load_packages(Path.cwd())
        actions = execute_trellis_hex_release(
            packages=packages,
            commit_sha=commit_sha,
            adapter=SubprocessHexReleaseAdapter(),
        )
    except (OSError, subprocess.CalledProcessError, ReleaseError) as err:
        print(f"release failed: {err}", file=sys.stderr)
        return 1
    print(json.dumps({"repository": REPOSITORY, "commit_sha": commit_sha, "actions": actions}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
"#;

fn render_release_dist(
    template: &[u8],
    binary: &str,
    include: &[crate::config::ReleaseIncludePath],
    targets: &[crate::config::ReleaseTarget],
) -> Result<Vec<u8>, RenderError> {
    let template = std::str::from_utf8(template)
        .map_err(|error| RenderError(format!("invalid release dist template: {error}")))?;
    let rendered_include = format!(
        "[{}]",
        include
            .iter()
            .map(|entry| json_string(entry.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let rendered_targets = targets
        .iter()
        .map(|target| format!("  {},", json_string(target.as_str())))
        .collect::<Vec<_>>()
        .join("\n");
    let rendered_binaries = targets
        .iter()
        .map(|target| format!("{} = [{}]", target.as_str(), json_string(binary)))
        .collect::<Vec<_>>()
        .join("\n");
    // Use one pass so inserted values cannot expand into additional placeholders.
    let mut rendered = String::new();
    let mut remaining = template;
    while let Some((before, after)) = remaining.split_once("__ACME_") {
        rendered.push_str(before);
        let (key, rest) = after
            .split_once("__")
            .ok_or_else(|| RenderError("unclosed release dist placeholder".to_owned()))?;
        rendered.push_str(match key {
            "DIST_INCLUDE" => &rendered_include,
            "DIST_TARGETS" => &rendered_targets,
            "DIST_BINARIES" => &rendered_binaries,
            _ => {
                return Err(RenderError(format!(
                    "unknown release dist placeholder {key}"
                )));
            }
        });
        remaining = rest;
    }
    rendered.push_str(remaining);
    Ok(rendered.into_bytes())
}

fn output_substitutions(
    output: &PlannedOutput,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    match &output.inputs {
        TemplateInputs::Static
        | TemplateInputs::Labels { .. }
        | TemplateInputs::IssueFormPolicy { .. }
        | TemplateInputs::Release { .. }
        | TemplateInputs::ReleaseCoordinated { .. }
        | TemplateInputs::ReleaseTrellisHex { .. }
        | TemplateInputs::ReleaseDist { .. } => Ok(Vec::new()),
        TemplateInputs::ReleaseCheck => {
            Ok(vec![("DIST_VERSION", tool_version(output, "cargo-dist")?)])
        }
        TemplateInputs::IssueManagement { repository, config } => {
            let schedule = config.schedule.as_ref().map_or_else(String::new, |s| {
                format!(
                    "  schedule:\n    - cron: '{} {} * * {}'",
                    s.minute, s.hour, s.day
                )
            });
            let settings = serde_json::json!({
                "repository": repository,
                "report_issue": config.report_issue,
                "coverage": config.coverage,
                "schedule": config.schedule,
                "instructions": ["AGENTS.md"],
            });
            Ok(vec![
                ("ISSUE_SETTINGS", settings.to_string()),
                ("ISSUE_REPOSITORY", repository.clone()),
                ("ISSUE_SCHEDULE", schedule),
            ])
        }
        TemplateInputs::Ci {
            required_check,
            steps,
            preparation_config_path,
            ..
        } => {
            let steps = preparation_steps(steps, preparation_config_path.as_deref());
            ci_substitutions(required_check, &steps, preset, library_inputs)
        }
        TemplateInputs::Ruleset {
            name,
            target_ref,
            required_checks,
            bypass_actors,
            required_linear_history,
            dismiss_stale_reviews_on_push,
            required_review_thread_resolution,
            required_approvals,
            require_extra_approval_for_unattributed_changes,
        } => Ok(ruleset_substitutions(
            name,
            *target_ref,
            required_checks,
            bypass_actors,
            *required_linear_history,
            *dismiss_stale_reviews_on_push,
            *required_review_thread_resolution,
            *required_approvals,
            *require_extra_approval_for_unattributed_changes,
        )),
        TemplateInputs::ReleaseIntent {
            config,
            release_label,
            preparation_acme_version,
            preparation_config_path,
        } => {
            let config_argument = if preparation_config_path == "factory/factory.toml" {
                String::new()
            } else {
                format!(" --config {}", shell_argument(preparation_config_path))
            };
            let mut values = release_intent_substitutions(
                config,
                preparation_acme_version.is_some(),
                &config_argument,
            )?;
            let tool = match config.implementation() {
                crate::config::ReleaseIntentImplementation::Changie => "changie",
                crate::config::ReleaseIntentImplementation::Trellis => "trellis",
            };
            values.push(("TOOL_VERSION", tool_version(output, tool)?));
            let snapshot_setup = preparation_setup(
                output,
                preparation_acme_version.as_deref(),
                &config_argument,
            )?;
            values.push(("SNAPSHOT_SETUP", snapshot_setup));
            values.push((
                "RELEASE_LABEL",
                yaml_scalar(
                    release_label
                        .as_ref()
                        .map_or("", crate::config::ReleaseLabel::as_str),
                ),
            ));
            Ok(values)
        }
    }
}

fn tool_version(output: &PlannedOutput, tool: &str) -> Result<String, RenderError> {
    output
        .tool_versions
        .get(tool)
        .ok_or_else(|| RenderError(format!("missing resolved dependency {tool}")))
        .map(ToString::to_string)
}

fn preparation_setup(
    output: &PlannedOutput,
    acme_version: Option<&str>,
    config_argument: &str,
) -> Result<String, RenderError> {
    let Some(_) = acme_version else {
        return Ok(String::new());
    };
    let dist_version = output
        .tool_versions
        .get("cargo-dist")
        .ok_or_else(|| RenderError("missing resolved cargo-dist dependency".into()))?;
    Ok(
        include_str!("../../modules/release-intent/assets/prepare-release-tools.yml.tmpl")
            .replace(
                "@@ACME_PREPARATION_DIST_VERSION@@",
                &yaml_scalar(&dist_version.to_string()),
            )
            .replace("@@ACME_PREPARATION_CONFIG_ARGUMENT@@", config_argument),
    )
}

fn preparation_steps(steps: &[CiStep], config_path: Option<&str>) -> Vec<CiStep> {
    let mut result = Vec::new();
    if let Some(path) = config_path {
        result.push(CiStep {
            name: "Installed release compatibility".to_owned(),
            command: format!(
                "python3 .github/acme/prepare-release.py --config {}",
                shell_argument(path)
            ),
        });
    }
    result.extend_from_slice(steps);
    result
}

fn ci_substitutions(
    required_check: &str,
    steps: &[CiStep],
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    let (toolchain, components) = match preset {
        Preset::RustCli => ("1.85".to_owned(), "rustfmt,clippy".to_owned()),
        Preset::RustLibrary => {
            let inputs = library_inputs.ok_or_else(|| {
                RenderError(
                    "Rust library generated CI requires captured project toolchain inputs"
                        .to_owned(),
                )
            })?;
            (inputs.channel.clone(), inputs.components.join(","))
        }
        Preset::GleamLibrary | Preset::Mixed => {
            return Err(RenderError("Gleam generated CI is unsupported".to_owned()));
        }
    };
    let rendered_steps = steps
        .iter()
        .map(|step| {
            format!(
                "      - name: {}\n        run: {}",
                yaml_scalar(&step.name),
                yaml_scalar(&step.command)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(vec![
        ("CI_CHECK", yaml_scalar(required_check)),
        ("RUST_TOOLCHAIN", yaml_scalar(&toolchain)),
        ("RUST_COMPONENTS", yaml_scalar(&components)),
        ("CI_STEPS", rendered_steps),
    ])
}

fn action_pin<'a>(pins: &'a [(String, String)], key: &str) -> Result<&'a str, RenderError> {
    pins.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
        .ok_or_else(|| RenderError(format!("missing action pin {key}")))
}

fn ci_job_id(prefix: &str, name: &str, index: usize) -> String {
    let slug: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("{prefix}-{index}")
    } else {
        format!("{prefix}-{index}-{trimmed}")
    }
}

#[allow(clippy::too_many_arguments)]
fn render_ci_workflow(
    required_check: &str,
    steps: &[CiStep],
    implementation: CiImplementation,
    msrv: Option<&str>,
    gleam: Option<&GleamCiConfig>,
    project_checks: &[CiProjectCheck],
    workflows: &[CiReusableWorkflowCall],
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
) -> Result<Vec<u8>, RenderError> {
    let pins = crate::action_pins::substitutions().map_err(RenderError)?;
    let checkout = action_pin(pins, "PIN_ACTIONS_CHECKOUT")?;
    let mise = action_pin(pins, "PIN_JDX_MISE_ACTION")?;
    let rust_toolchain = action_pin(pins, "PIN_DTOLNAY_RUST_TOOLCHAIN")?;
    let rust_cache = action_pin(pins, "PIN_SWATINEM_RUST_CACHE")?;

    let mut yaml = String::from(
        "name: CI\n\non:\n  pull_request:\n  merge_group:\n  push:\n    branches:\n      - main\n\npermissions:\n  contents: read\n\njobs:\n",
    );
    let mut gate_needs: Vec<String> = Vec::new();

    match implementation {
        CiImplementation::Rust => append_rust_ci_jobs(
            &mut yaml,
            &mut gate_needs,
            required_check,
            steps,
            msrv,
            project_checks,
            !workflows.is_empty(),
            preset,
            library_inputs,
            checkout,
            rust_toolchain,
            rust_cache,
        )?,
        CiImplementation::Gleam => append_gleam_ci_jobs(
            &mut yaml,
            &mut gate_needs,
            steps,
            gleam,
            project_checks,
            checkout,
            mise,
        ),
        CiImplementation::TrellisWorkspace => append_trellis_workspace_ci_jobs(
            &mut yaml,
            &mut gate_needs,
            steps,
            gleam,
            project_checks,
            checkout,
            mise,
        ),
    }

    for (index, workflow) in workflows.iter().enumerate() {
        let job_id = ci_job_id("workflow", &workflow.name, index);
        let _ = writeln!(yaml, "\n  {job_id}:");
        let _ = writeln!(yaml, "    name: {}", yaml_scalar(&workflow.name));
        let _ = writeln!(yaml, "    uses: {}", workflow.path);
        if let Some(ref_input) = &workflow.ref_input {
            let _ = writeln!(yaml, "    with:");
            let _ = writeln!(yaml, "      {ref_input}: ${{{{ github.sha }}}}");
        }
        gate_needs.push(job_id);
    }

    if !gate_needs.is_empty() {
        let _ = writeln!(yaml, "\n  ci:");
        let _ = writeln!(yaml, "    name: {}", yaml_scalar(required_check));
        let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
        let _ = writeln!(yaml, "    needs: [{}]", gate_needs.join(", "));
        let _ = writeln!(yaml, "    if: always()");
        let _ = writeln!(yaml, "    steps:");
        let _ = writeln!(yaml, "      - name: Required CI gate");
        let _ = writeln!(yaml, "        env:");
        for job_id in &gate_needs {
            let env_key = format!("RESULT_{}", job_id.to_ascii_uppercase().replace('-', "_"));
            let _ = writeln!(
                yaml,
                "          {env_key}: ${{{{ needs.{job_id}.result }}}}"
            );
        }
        let _ = writeln!(yaml, "        run: |");
        for job_id in &gate_needs {
            let env_key = format!("RESULT_{}", job_id.to_ascii_uppercase().replace('-', "_"));
            let _ = writeln!(
                yaml,
                "          if [ \"${env_key}\" != \"success\" ]; then echo \"{job_id} result: ${env_key}\" >&2; exit 1; fi"
            );
        }
    }

    Ok(yaml.into_bytes())
}

fn append_ci_checkout(yaml: &mut String, checkout: &str) {
    let _ = writeln!(yaml, "      - uses: {checkout}");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(yaml, "          persist-credentials: false");
}

#[allow(clippy::too_many_arguments)]
fn append_rust_ci_jobs(
    yaml: &mut String,
    gate_needs: &mut Vec<String>,
    required_check: &str,
    steps: &[CiStep],
    msrv: Option<&str>,
    project_checks: &[CiProjectCheck],
    has_workflows: bool,
    preset: Preset,
    library_inputs: Option<&LibraryInputs>,
    checkout: &str,
    rust_toolchain: &str,
    rust_cache: &str,
) -> Result<(), RenderError> {
    let (toolchain, components) = match preset {
        Preset::RustCli => ("1.85".to_owned(), "rustfmt,clippy".to_owned()),
        Preset::RustLibrary => {
            let inputs = library_inputs.ok_or_else(|| {
                RenderError(
                    "Rust library generated CI requires captured project toolchain inputs"
                        .to_owned(),
                )
            })?;
            (inputs.channel.clone(), inputs.components.join(","))
        }
        Preset::GleamLibrary | Preset::Mixed => {
            return Err(RenderError("Rust CI requires a Rust preset".to_owned()));
        }
    };
    let multi_job = msrv.is_some() || has_workflows;
    let primary_id = if multi_job { "rust" } else { "ci" };
    let primary_name = if multi_job { "Rust" } else { required_check };
    let _ = writeln!(yaml, "  {primary_id}:");
    let _ = writeln!(yaml, "    name: {}", yaml_scalar(primary_name));
    let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
    let _ = writeln!(yaml, "    steps:");
    append_ci_checkout(yaml, checkout);
    let _ = writeln!(yaml, "      - uses: ./.github/actions/setup-rust");
    let _ = writeln!(yaml, "        with:");
    let _ = writeln!(yaml, "          toolchain: {}", yaml_scalar(&toolchain));
    let _ = writeln!(yaml, "          components: {}", yaml_scalar(&components));
    append_ci_command_steps(yaml, steps, project_checks);
    if multi_job {
        gate_needs.push(primary_id.to_owned());
    }
    if let Some(msrv_version) = msrv {
        let _ = writeln!(yaml, "\n  msrv:");
        let _ = writeln!(
            yaml,
            "    name: {}",
            yaml_scalar(&format!("MSRV ({msrv_version})"))
        );
        let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
        let _ = writeln!(yaml, "    steps:");
        append_ci_checkout(yaml, checkout);
        let _ = writeln!(yaml, "      - uses: {rust_toolchain}");
        let _ = writeln!(yaml, "        with:");
        let _ = writeln!(yaml, "          toolchain: {}", yaml_scalar(msrv_version));
        let _ = writeln!(yaml, "      - uses: {rust_cache}");
        let _ = writeln!(yaml, "      - name: Check MSRV");
        let _ = writeln!(yaml, "        run: cargo check --locked --all-targets");
        gate_needs.push("msrv".to_owned());
    }
    Ok(())
}

fn append_gleam_ci_jobs(
    yaml: &mut String,
    gate_needs: &mut Vec<String>,
    steps: &[CiStep],
    gleam: Option<&GleamCiConfig>,
    project_checks: &[CiProjectCheck],
    checkout: &str,
    mise: &str,
) {
    let _ = writeln!(yaml, "  checks:");
    let _ = writeln!(yaml, "    name: Checks");
    let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
    let _ = writeln!(yaml, "    steps:");
    append_ci_checkout(yaml, checkout);
    let _ = writeln!(yaml, "      - uses: {mise}");
    append_ci_command_steps(yaml, steps, project_checks);
    gate_needs.push("checks".to_owned());

    let erlang_versions: Vec<String> = gleam
        .filter(|cfg| !cfg.erlang_versions.is_empty())
        .map_or_else(|| vec!["27".to_owned()], |cfg| cfg.erlang_versions.clone());
    append_mise_matrix_job(
        yaml,
        gate_needs,
        "erlang",
        "Test Erlang (OTP ${{ matrix.otp }})",
        "otp",
        &erlang_versions,
        "MISE_ERLANG_VERSION",
        "Test Erlang",
        "gleam test --target erlang",
        checkout,
        mise,
    );
    if let Some(node_versions) = gleam
        .map(|cfg| &cfg.node_versions)
        .filter(|versions| !versions.is_empty())
    {
        append_mise_matrix_job(
            yaml,
            gate_needs,
            "javascript",
            "Test JavaScript (Node ${{ matrix.node }})",
            "node",
            node_versions,
            "MISE_NODE_VERSION",
            "Test JavaScript",
            "gleam test --target javascript",
            checkout,
            mise,
        );
    }
}

fn append_trellis_workspace_ci_jobs(
    yaml: &mut String,
    gate_needs: &mut Vec<String>,
    steps: &[CiStep],
    gleam: Option<&GleamCiConfig>,
    project_checks: &[CiProjectCheck],
    checkout: &str,
    mise: &str,
) {
    let _ = writeln!(yaml, "  workspace:");
    let _ = writeln!(yaml, "    name: Workspace");
    let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
    let _ = writeln!(yaml, "    steps:");
    append_ci_checkout(yaml, checkout);
    let _ = writeln!(yaml, "      - uses: {mise}");
    append_ci_command_steps(yaml, steps, project_checks);
    gate_needs.push("workspace".to_owned());

    if let Some(erlang_versions) = gleam
        .map(|cfg| &cfg.erlang_versions)
        .filter(|versions| !versions.is_empty())
    {
        append_mise_matrix_job(
            yaml,
            gate_needs,
            "erlang",
            "Test Erlang (OTP ${{ matrix.otp }})",
            "otp",
            erlang_versions,
            "MISE_ERLANG_VERSION",
            "Workspace Erlang tests",
            "trellis run test --target erlang",
            checkout,
            mise,
        );
    }
    if let Some(node_versions) = gleam
        .map(|cfg| &cfg.node_versions)
        .filter(|versions| !versions.is_empty())
    {
        append_mise_matrix_job(
            yaml,
            gate_needs,
            "javascript",
            "Test JavaScript (Node ${{ matrix.node }})",
            "node",
            node_versions,
            "MISE_NODE_VERSION",
            "Workspace JavaScript tests",
            "trellis run test --target javascript",
            checkout,
            mise,
        );
    }
}

fn append_ci_command_steps(yaml: &mut String, steps: &[CiStep], project_checks: &[CiProjectCheck]) {
    for step in steps {
        let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&step.name));
        let _ = writeln!(yaml, "        run: {}", yaml_scalar(&step.command));
    }
    for check in project_checks {
        let _ = writeln!(yaml, "      - name: {}", yaml_scalar(&check.name));
        let _ = writeln!(yaml, "        run: {}", yaml_scalar(&check.command));
    }
}

#[allow(clippy::too_many_arguments)]
fn append_mise_matrix_job(
    yaml: &mut String,
    gate_needs: &mut Vec<String>,
    job_id: &str,
    job_name: &str,
    matrix_key: &str,
    versions: &[String],
    env_var: &str,
    step_name: &str,
    command: &str,
    checkout: &str,
    mise: &str,
) {
    let list = versions
        .iter()
        .map(|v| json_string(v))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(yaml, "\n  {job_id}:");
    let _ = writeln!(yaml, "    name: {job_name}");
    let _ = writeln!(yaml, "    runs-on: ubuntu-latest");
    let _ = writeln!(yaml, "    strategy:");
    let _ = writeln!(yaml, "      fail-fast: false");
    let _ = writeln!(yaml, "      matrix:");
    let _ = writeln!(yaml, "        {matrix_key}: [{list}]");
    let _ = writeln!(yaml, "    steps:");
    append_ci_checkout(yaml, checkout);
    let _ = writeln!(yaml, "      - uses: {mise}");
    let _ = writeln!(yaml, "        env:");
    let _ = writeln!(yaml, "          {env_var}: ${{{{ matrix.{matrix_key} }}}}");
    let _ = writeln!(yaml, "      - name: {step_name}");
    let _ = writeln!(yaml, "        run: {command}");
    gate_needs.push(job_id.to_owned());
}

#[allow(clippy::fn_params_excessive_bools, clippy::too_many_arguments)]
fn ruleset_substitutions(
    name: &str,
    target_ref: RulesetTargetRef,
    required_checks: &[RequiredStatusCheckConfig],
    bypass_actors: &[BypassActorConfig],
    required_linear_history: bool,
    dismiss_stale_reviews_on_push: bool,
    required_review_thread_resolution: bool,
    required_approvals: u32,
    require_extra_approval_for_unattributed_changes: bool,
) -> Vec<(&'static str, String)> {
    let checks = required_checks
        .iter()
        .map(|check| {
            check.integration_id.map_or_else(
                || format!("          {{\"context\": {}}}", json_string(&check.context)),
                |integration_id| {
                    format!(
                        "          {{\"context\": {}, \"integration_id\": {integration_id}}}",
                        json_string(&check.context)
                    )
                },
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    let bypass_actors = if bypass_actors.is_empty() {
        "[]".to_owned()
    } else {
        format!(
            "[\n{}\n  ]",
            bypass_actors
                .iter()
                .map(render_bypass_actor)
                .collect::<Vec<_>>()
                .join(",\n")
        )
    };
    vec![
        ("RULESET_NAME", json_string(name)),
        ("TARGET_REF", json_string(target_ref.as_str())),
        ("BYPASS_ACTORS", bypass_actors),
        (
            "LINEAR_HISTORY",
            if required_linear_history {
                ",\n    {\"type\": \"required_linear_history\"}".to_owned()
            } else {
                String::new()
            },
        ),
        ("REQUIRED_CHECKS", checks),
        (
            "DISMISS_STALE_REVIEWS_ON_PUSH",
            dismiss_stale_reviews_on_push.to_string(),
        ),
        (
            "REQUIRED_REVIEW_THREAD_RESOLUTION",
            required_review_thread_resolution.to_string(),
        ),
        ("REQUIRED_APPROVALS", required_approvals.to_string()),
        (
            "EXTRA_APPROVAL",
            require_extra_approval_for_unattributed_changes.to_string(),
        ),
    ]
}

fn release_intent_substitutions(
    config: &crate::config::ReleaseIntentModuleConfig,
    prepare_external: bool,
    preparation_config_argument: &str,
) -> Result<Vec<(&'static str, String)>, RenderError> {
    let runs_on = match config.runs_on {
        crate::config::ReleaseRunner::Ubuntu2604 => "ubuntu-26.04",
        crate::config::ReleaseRunner::Ubuntu2404 => "ubuntu-24.04",
        crate::config::ReleaseRunner::Ubuntu2204 => "ubuntu-22.04",
    };
    let mut values = vec![
        ("RUNS_ON", yaml_scalar(runs_on)),
        ("APP_ID_SECRET", config.app_id_secret.clone()),
        (
            "APP_PRIVATE_KEY_SECRET",
            config.app_private_key_secret.clone(),
        ),
    ];
    match config.implementation() {
        crate::config::ReleaseIntentImplementation::Changie => {
            let changie = config.changie().ok_or_else(|| {
                RenderError("Changie release intent requires a changie table".to_owned())
            })?;
            values.extend([
                ("BASE_BRANCH", yaml_scalar("main")),
                (
                    "MISSING_HINT",
                    yaml_scalar(changie.missing_entry_hint.as_deref().unwrap_or("")),
                ),
                ("PR_TITLE_TEMPLATE", yaml_scalar(&changie.pr_title_template)),
                (
                    "VERSION_FILES",
                    changie
                        .version_files
                        .iter()
                        .map(|path| format!("            {path}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                (
                    "LOCK_REFRESH",
                    changie_post_batch_command(
                        changie,
                        prepare_external,
                        preparation_config_argument,
                    ),
                ),
            ]);
        }
        crate::config::ReleaseIntentImplementation::Trellis => {
            let trellis = config.trellis().ok_or_else(|| {
                RenderError("Trellis release intent requires a trellis table".to_owned())
            })?;
            values.extend([
                ("BASE_BRANCH", yaml_scalar(&trellis.base_branch)),
                ("RELEASE_BRANCH", yaml_scalar(&trellis.release_branch)),
                (
                    "RELEASE_MODE",
                    yaml_scalar(match trellis.release_mode {
                        crate::config::TrellisReleaseMode::Hex => "hex",
                        crate::config::TrellisReleaseMode::GitOnly => "git_only",
                        crate::config::TrellisReleaseMode::Mixed => "mixed",
                    }),
                ),
            ]);
        }
    }
    Ok(values)
}

fn changie_post_batch_command(
    changie: &crate::config::ChangieReleaseIntentConfig,
    prepare_external: bool,
    preparation_config_argument: &str,
) -> String {
    if prepare_external {
        let mut commands = Vec::new();
        if changie.update_cargo_lock {
            commands.push("cargo update --workspace".to_owned());
        }
        if let Some(command) = &changie.prepare_command {
            // A separate Bash process preserves failure checks inside an AND list.
            commands.push(format!(
                "bash -e -o pipefail -c {}",
                shell_argument(command)
            ));
        }
        commands.push(format!(
            "\"$ACME_PREPARATION_BIN\" prepare-release{preparation_config_argument}"
        ));
        return format!(
            "\n          post-batch-command: {}",
            yaml_scalar(&commands.join(" && "))
        );
    }
    match (
        changie.update_cargo_lock,
        changie.prepare_command.as_deref(),
    ) {
        (true, None) => "\n          post-batch-command: cargo update --workspace".to_owned(),
        (false, None) => String::new(),
        (true, Some(command)) => format!(
            "\n          post-batch-command: {}",
            yaml_scalar(&format!("cargo update --workspace && {command}"))
        ),
        (false, Some(command)) => {
            format!("\n          post-batch-command: {}", yaml_scalar(command))
        }
    }
}

fn shell_argument(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn render_bypass_actor(actor: &BypassActorConfig) -> String {
    let actor_type = match actor.actor_type {
        BypassActorType::Integration => "Integration",
        BypassActorType::RepositoryRole => "RepositoryRole",
        BypassActorType::Team => "Team",
    };
    let bypass_mode = match actor.bypass_mode {
        BypassMode::Always => "always",
        BypassMode::PullRequest => "pull_request",
    };
    format!(
        "    {{\"actor_type\": {}, \"actor_id\": {}, \"bypass_mode\": {}}}",
        json_string(actor_type),
        actor.actor_id,
        json_string(bypass_mode)
    )
}

fn yaml_scalar(value: &str) -> String {
    let reserved = ["true", "false", "null", "yes", "no", "on", "off", "y", "n"];
    if value.starts_with(|character: char| character.is_ascii_alphabetic())
        && value.trim() == value
        && !reserved.contains(&value.to_ascii_lowercase().as_str())
        && !value.contains([':', '#', '\\', '@', '`', '{', '}', '[', ']'])
        && !value.chars().any(needs_unicode_escape)
    {
        value.to_owned()
    } else {
        json_string(value)
    }
}

fn json_string(value: &str) -> String {
    let mut escaped = String::new();
    for character in serde_json::to_string(value)
        .expect("serialize string")
        .chars()
    {
        if needs_unicode_escape(character) {
            write!(escaped, "\\u{:04x}", u32::from(character)).expect("write to string");
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn needs_unicode_escape(character: char) -> bool {
    character.is_control() || matches!(character, '\u{2028}' | '\u{2029}' | '\u{fffe}' | '\u{ffff}')
}

fn check_ancestors(path: &Path) -> Result<(), RenderError> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => {}
            Ok(_) => {
                return Err(RenderError(format!(
                    "render destination component is not a real directory: {}",
                    ancestor.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(ancestor, &error)),
        }
    }
    Ok(())
}

fn create_directories(path: &Path) -> Result<(), RenderError> {
    let mut directory = PathBuf::new();
    for component in path.components() {
        directory.push(component);
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&directory)
                    .map_err(|error| io_error(&directory, &error))?;
                if !metadata.is_dir() || metadata.is_symlink() {
                    return Err(RenderError(format!(
                        "render destination component is not a real directory: {}",
                        directory.display()
                    )));
                }
            }
            Err(error) => return Err(io_error(&directory, &error)),
        }
    }
    Ok(())
}

fn io_error(path: &Path, error: &io::Error) -> RenderError {
    RenderError(format!(
        "render I/O failure at {}: {error}; output may be incomplete",
        path.display()
    ))
}
