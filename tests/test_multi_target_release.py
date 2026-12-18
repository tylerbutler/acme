"""Runtime behavior tests for rendered rust_coordinated and trellis_hex release helpers."""

from __future__ import annotations

import hashlib
import importlib.util
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def load_module(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    # Register before exec_module so Python 3.14 dataclasses resolve cls.__module__.
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


ACME_BIN = ROOT / "target" / "debug" / "acme"


def render_release_helper(
    test_case: unittest.TestCase, config_toml: str, repo_files: dict[str, str]
) -> Path:
    if not ACME_BIN.is_file():
        subprocess.run(
            ["cargo", "build", "--quiet", "--locked", "--bin", "acme"],
            cwd=ROOT,
            check=True,
        )
    temp_dir = tempfile.TemporaryDirectory(prefix="acme-release-py-")
    test_case.addCleanup(temp_dir.cleanup)
    base = Path(temp_dir.name)
    repo_dir = base / "repo"
    dest_dir = base / "dest"
    repo_dir.mkdir()
    for rel, content in repo_files.items():
        full = repo_dir / rel
        full.parent.mkdir(parents=True, exist_ok=True)
        full.write_text(content, encoding="utf-8")
    config_path = base / "factory.toml"
    config_path.write_text(config_toml, encoding="utf-8")
    subprocess.run(
        [
            str(ACME_BIN),
            "render",
            "--config",
            str(config_path),
            "--output",
            str(dest_dir),
        ],
        cwd=repo_dir,
        check=True,
    )
    return dest_dir / ".github" / "acme" / "release.py"


class FakeRustAdapter:
    def __init__(self, tags=None, published=None):
        self.tags = dict(tags or {})
        self.published = set(published or set())
        self.dist_calls = []

    def get_tag_sha(self, tag: str) -> str | None:
        return self.tags.get(tag)

    def create_tag(self, tag: str, commit_sha: str) -> None:
        self.tags[tag] = commit_sha

    def crate_version_exists(self, crate: str, version: str) -> bool:
        return (crate, version) in self.published

    def publish_crate(self, crate: str, version: str) -> None:
        self.published.add((crate, version))

    def publish_cargo_dist(self, tag: str, commit_sha: str) -> None:
        self.dist_calls.append((tag, commit_sha))


class FakeHexAdapter:
    def __init__(self, tags=None, published=None, lockfile_fail_times: int = 0):
        self.tags = dict(tags or {})
        self.published = set(published or set())
        self.releases = []
        self.lockfile_attempts = 0
        self.lockfile_fail_times = lockfile_fail_times

    def get_tag_sha(self, tag: str) -> str | None:
        return self.tags.get(tag)

    def create_tag(self, tag: str, commit_sha: str) -> None:
        self.tags[tag] = commit_sha

    def hex_version_exists(self, package: str, version: str) -> bool:
        return (package, version) in self.published

    def publish_hex(self, package: str, version: str) -> None:
        self.published.add((package, version))

    def github_release_exists(self, tag: str) -> bool:
        return any(existing == tag for existing, _ in self.releases)

    def create_github_release(self, tag: str, commit_sha: str) -> None:
        self.releases.append((tag, commit_sha))

    def refresh_lockfile_pr(self, commit_sha: str) -> bool:
        self.lockfile_attempts += 1
        return self.lockfile_attempts > self.lockfile_fail_times


FACTORY = (ROOT / "tests/fixtures/factory-no-release.toml").read_text(encoding="utf-8")
FIXTURE_PIN = tomllib.loads(FACTORY)["acme"]["toolchain"]["acme"]["target_version"]
with (ROOT / "Cargo.toml").open("rb") as manifest:
    PACKAGE_VERSION = tomllib.load(manifest)["package"]["version"]
BASE_FACTORY = FACTORY.replace(
    f'target_version = "{FIXTURE_PIN}"', f'target_version = "{PACKAGE_VERSION}"', 1
)


class MultiTargetReleaseTests(unittest.TestCase):
    def test_rust_coordinated_tag_conflict_and_idempotent_retry(self):
        config = (
            BASE_FACTORY.replace(
                "[acme.modules.intake]\nenabled = true",
                "[acme.modules.intake]\nenabled = false",
            )
            .replace(
                "[acme.modules.spec]\nenabled = true",
                "[acme.modules.spec]\nenabled = false",
            )
            .replace(
                "[acme.modules.build_cloud]\nenabled = true",
                "[acme.modules.build_cloud]\nenabled = false",
            )
            .replace(
                "[acme.modules.release]\nenabled = false",
                '[acme.modules.release]\nenabled = true\nimplementation = "rust_coordinated"\n\n[acme.modules.release.rust_coordinated]\ncrates_io = true\ncrates_io_token_secret = "CARGO_REGISTRY_TOKEN"\ncargo_dist = "existing"\n',
            )
        )
        helper_path = render_release_helper(
            self,
            config,
            {
                "Cargo.toml": '[package]\nname = "trellis"\nversion = "0.5.0"\n\n[profile.dist]\ninherits = "release"\n',
                "Cargo.lock": 'version = 4\n\n[[package]]\nname = "trellis"\nversion = "0.5.0"\n',
                "rust-toolchain.toml": '[toolchain]\nchannel = "1.85"\n',
                "dist-workspace.toml": "[workspace]\n",
                "CHANGELOG.md": "# Changelog\n\n## 0.5.0\n",
            },
        )
        mod = load_module(helper_path, "rust_coord_helper")

        # Tag conflict must fail closed without publishing to crates.io or cargo-dist.
        conflict_adapter = FakeRustAdapter(tags={"v0.5.0": "deadbeef"})
        with self.assertRaises(mod.ReleaseError):
            mod.execute_coordinated_release(
                crate="trellis",
                version="0.5.0",
                commit_sha="cafebabe",
                adapter=conflict_adapter,
            )
        self.assertEqual(conflict_adapter.published, set())
        self.assertEqual(conflict_adapter.dist_calls, [])

        # Retry after partial publish skips crates.io and completes cargo-dist.
        retry_adapter = FakeRustAdapter(
            tags={"v0.5.0": "cafebabe"},
            published={("trellis", "0.5.0")},
        )
        actions = mod.execute_coordinated_release(
            crate="trellis",
            version="0.5.0",
            commit_sha="cafebabe",
            adapter=retry_adapter,
        )
        self.assertEqual(
            actions,
            [
                "tag-verified:v0.5.0",
                "crates-io-skip:trellis@0.5.0",
                "cargo-dist:v0.5.0",
            ],
        )

    def test_trellis_hex_workspace_topological_order_retry_and_lockfile_refresh(self):
        config = (
            BASE_FACTORY.replace('profile = "cli"', 'profile = "library"')
            .replace('languages = ["rust"]', 'languages = ["gleam"]')
            .replace(
                "[acme.modules.ci]\nenabled = true",
                '[acme.modules.ci]\nenabled = true\nimplementation = "trellis_workspace"',
            )
            .replace(
                "[acme.modules.intake]\nenabled = true",
                "[acme.modules.intake]\nenabled = false",
            )
            .replace(
                "[acme.modules.spec]\nenabled = true",
                "[acme.modules.spec]\nenabled = false",
            )
            .replace(
                "[acme.modules.build_cloud]\nenabled = true",
                "[acme.modules.build_cloud]\nenabled = false",
            )
            .replace(
                "[acme.modules.release]\nenabled = false",
                '[acme.modules.release]\nenabled = true\nimplementation = "trellis_hex"\n\n[acme.modules.release.trellis_hex]\nworkspace = true\nlockfile_refresh = true\nrequire_sbom_attestation = true\n',
            )
        )
        helper_path = render_release_helper(
            self,
            config,
            {
                "gleam.toml": 'name = "lattice"\nversion = "0.2.0"\n\n[tools.trellis]\n',
                "mise.toml": '[tools]\ngleam = "1.15.2"\ntrellis = "0.5.0"\n',
            },
        )
        mod = load_module(helper_path, "trellis_hex_helper")

        pkgs = [
            mod.WorkspacePackage("lattice_ui", "0.2.0", ("lattice_core",)),
            mod.WorkspacePackage("lattice_core", "0.2.0", ()),
        ]
        # Partial failure resumption: lattice_core tag + Hex already succeeded,
        # but its GitHub Release was missing — retry must reconcile the missing Release.
        adapter = FakeHexAdapter(
            tags={"lattice_core/v0.2.0": "abc123"},
            published={("lattice_core", "0.2.0")},
            lockfile_fail_times=1,
        )
        actions = mod.execute_trellis_hex_release(
            packages=pkgs,
            commit_sha="abc123",
            adapter=adapter,
        )
        self.assertEqual(
            actions,
            [
                "hex-skip:lattice_core@0.2.0",
                "tag-verified:lattice_core/v0.2.0",
                "release:lattice_core/v0.2.0",
                "hex-publish:lattice_ui@0.2.0",
                "tag:lattice_ui/v0.2.0",
                "release:lattice_ui/v0.2.0",
                "lockfile-refresh:attempt-2",
            ],
        )

        # Native qualification + original SBOM attestation verification (slate).
        archive = b"precompiled-nif-tarball"
        sbom = b'{"bomFormat":"CycloneDX"}'
        archive_sha = hashlib.sha256(archive).hexdigest()
        sbom_sha = hashlib.sha256(sbom).hexdigest()
        self.assertEqual(
            mod.verify_native_qualification_and_sbom(
                merge_commit_sha="abc123",
                qualified_commit_sha="abc123",
                archive_bytes=archive,
                expected_archive_sha256=archive_sha,
                sbom_bytes=sbom,
                expected_sbom_sha256=sbom_sha,
                original_sbom_attestation_verified=True,
            ),
            archive_sha,
        )
        # Must reject mismatched commit SHA or unverified original SBOM (never fabricate).
        with self.assertRaises(mod.ReleaseError):
            mod.verify_native_qualification_and_sbom(
                merge_commit_sha="abc123",
                qualified_commit_sha="wrong999",
                archive_bytes=archive,
                expected_archive_sha256=archive_sha,
                sbom_bytes=sbom,
                expected_sbom_sha256=sbom_sha,
                original_sbom_attestation_verified=True,
            )
        with self.assertRaises(mod.ReleaseError):
            mod.verify_native_qualification_and_sbom(
                merge_commit_sha="abc123",
                qualified_commit_sha="abc123",
                archive_bytes=archive,
                expected_archive_sha256=archive_sha,
                sbom_bytes=sbom,
                expected_sbom_sha256=sbom_sha,
                original_sbom_attestation_verified=False,
            )


if __name__ == "__main__":
    unittest.main()
