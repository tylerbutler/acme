import base64
import copy
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import struct
import subprocess
import tomllib
import unittest
import uuid
import zipfile
from contextlib import chdir
from pathlib import Path
from unittest.mock import patch


ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location(
    "release_execution", ROOT / "modules/github-release-execution/assets/release.py")
release = importlib.util.module_from_spec(SPEC)
manifest = tomllib.loads((ROOT / "modules/github-release-execution/module.toml").read_text())
source = Path(SPEC.origin).read_text().replace(
    "__ACME_DIST_VERSION__", manifest["dependencies"]["cargo-dist"].removeprefix("="))
exec(compile(source, SPEC.origin, "exec"), release.__dict__)
REPOSITORY = "owner/project"
PREFIX = "repos/" + REPOSITORY
HEAD = "b" * 40
NOW = "2026-12-21T00:00:00Z"

class V2Settings(unittest.TestCase):
    def test_release_settings_use_schema_two_and_the_fixed_label(self):
        document = {"acme": {
            "schema_version": 2, "version": "0.13.0",
            "modules": {"release": {"enabled": True, "implementation": "cargo_dist"}},
        }, "modules": {"release": "foreign-private-marker"}}
        config, label, options = release.active_settings(document)
        self.assertEqual(label, "release")
        self.assertNotIn("automatic_handoff_enabled", options)
        self.assertEqual(config["schema_version"], 2)
        for invalid in [
            {"acme": {**document["acme"], "schema_version": 0}},
            {"acme": {**document["acme"], "schema_version": 1}},
            document["acme"],
        ]:
            with self.assertRaises(release.ReleaseError):
                release.active_settings(invalid)

    def test_retired_settings_and_missing_or_moving_pins_are_rejected(self):
        base = {"schema_version": 2, "version": "0.13.0",
                "modules": {"release": {"enabled": True, "implementation": "cargo_dist"}}}
        for key, value in [("profile", "cli"), ("languages", ["rust"]),
                           ("bootstrap", {}), ("toolchain", {})]:
            with self.subTest(key=key), self.assertRaises(release.ReleaseError):
                release.active_settings({"acme": {**base, key: value}})
        for pin in (None, "", "HEAD", "latest", "0.13.0-01"):
            config = {**base}
            if pin is None:
                del config["version"]
            else:
                config["version"] = pin
            with self.subTest(pin=pin), self.assertRaises(release.ReleaseError):
                release.active_settings({"acme": config})
        for key, value in [("cargo_dist", {}), ("release_label", "ship"),
                           ("automatic_handoff_enabled", True)]:
            config = copy.deepcopy(base)
            config["modules"]["release"][key] = value
            with self.subTest(key=key), self.assertRaises(release.ReleaseError):
                release.active_settings({"acme": config})

    def test_homebrew_publisher_settings_accept_independent_macos_selection(self):
        app = {"homebrew_publisher": "github-app", "app_id_secret": "TAP_APP_ID",
               "app_private_key_secret": "TAP_APP_KEY"}
        for options in ({"homebrew_publisher": "cargo-dist"}, app,
                        {**app, "macos_builder": "zigbuild"}):
            document = {"acme": {"schema_version": 2, "version": "0.13.0",
                                "modules": {"release": {"enabled": True,
                                                       "implementation": "cargo_dist",
                                                       "cargo_dist": options}}}}
            with self.subTest(options=options):
                _, label, selected = release.active_settings(document)
                self.assertEqual(label, "release")
                self.assertEqual(selected["cargo_dist"], options)

    def test_homebrew_publisher_settings_reject_invalid_combinations(self):
        app = {"homebrew_publisher": "github-app", "app_id_secret": "TAP_APP_ID",
               "app_private_key_secret": "TAP_APP_KEY"}
        invalid = [{}, [], {"homebrew_publisher": "other"},
                   {"macos_builder": "other"}, {"macos_builder": None},
                   {"homebrew_publisher": "github-app"},
                   {"homebrew_publisher": "cargo-dist", "app_id_secret": "TAP_APP_ID"},
                   {"macos_builder": "zigbuild", "app_private_key_secret": "TAP_APP_KEY"},
                   {**app, "unknown": True}]
        for key in ("app_id_secret", "app_private_key_secret"):
            invalid.append({name: value for name, value in app.items() if name != key})
            invalid.extend({**app, key: value} for value in (
                "", None, 123, "GITHUB_APP", "bad-name", "1APP"))
        for options in invalid:
            document = {"acme": {"schema_version": 2, "version": "0.13.0",
                                "modules": {"release": {"enabled": True,
                                                       "implementation": "cargo_dist",
                                                       "cargo_dist": options}}}}
            with self.subTest(options=options), self.assertRaises(release.ReleaseError):
                release.active_settings(document)


def lockfile(version):
    return ('version = 4\n\n[[package]]\nname = "package-name"\n'
            f'version = "{version}"\n')


def zipped(name, value):
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as archive:
        archive.writestr(name, json.dumps(value))
    return output.getvalue()


class FakeGitHub:
    def __init__(self):
        self.responses, self.writes, self.requests = {}, [], []

    def request(self, method, endpoint, data=None, raw=False):
        self.requests.append((method, endpoint))
        if method != "GET":
            self.writes.append((method, endpoint, data))
        value = self.responses.get((method, endpoint), release.APIError("not found", 404))
        if isinstance(value, Exception):
            raise value
        if callable(value):
            return value(data)
        return copy.deepcopy(value)

    def get(self, endpoint, value):
        self.responses[("GET", PREFIX + endpoint)] = value

    def collection(self, endpoint, value, key=None):
        for start in range(0, len(value) + 1, 100):
            sep = "&" if "?" in endpoint else "?"
            batch = value[start:start + 100]
            self.get(f"{endpoint}{sep}per_page=100&page={start // 100 + 1}",
                     {key: batch} if key else batch)
            if len(batch) < 100:
                break


class HandoffFixture(unittest.TestCase):
    library = False

    def setUp(self):
        self.root = ROOT / "tests" / (".release-execution-" + uuid.uuid4().hex)
        self.root.mkdir()
        self.addCleanup(shutil.rmtree, self.root)
        self.git("init", "--quiet")
        self.git("config", "user.name", "Release Test")
        self.git("config", "user.email", "release@example.invalid")
        self.config = (
            '[acme]\nschema_version=2\nversion="0.13.0"\nrepository="owner/project"\n'
            '[acme.modules.release]\nenabled=true\nimplementation="cargo_dist"\n')
        files = {
            "factory/factory.toml": self.config, "Cargo.toml": self.cargo("1.0.0"),
            "Cargo.lock": lockfile("1.0.0"), "dist-workspace.toml": self.dist_config(),
            "rust-toolchain.toml": '[toolchain]\nchannel="1.85"\n',
            ("src/lib.rs" if self.library else "src/main.rs"): "pub fn answer() {}\n",
            "LICENSE": "Project license\n",
            "CHANGELOG.md": "# Changelog\n\n## 1.0.0\n\nOld changes.\n",
            ".github/workflows/release.yml": "name: Release\n",
        }
        if self.library:
            files[".github/workflows/publish-crate.yml"] = (
                "on:\n  workflow_call:\n    inputs:\n      plan:\n        type: string\n"
                "        required: true\njobs:\n  publish:\n    runs-on: ubuntu-latest\n"
                "    steps:\n      - run: cargo publish --locked\n")
        for name, value in files.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(value)
        self.record_external()
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "initial")
        self.parent = self.git("rev-parse", "HEAD")
        (self.root / "Cargo.toml").write_text(self.cargo("1.1.0"))
        (self.root / "Cargo.lock").write_text(lockfile("1.1.0"))
        (self.root / "CHANGELOG.md").write_text(
            "# Changelog\n\n## 1.1.0\n\nReviewed release changes.\n\n## 1.0.0\n\nOld changes.\n")
        self.record_external()
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "release")
        self.revision = self.git("rev-parse", "HEAD")
        self.api = FakeGitHub()
        self.repo = {"id": 7, "full_name": REPOSITORY, "default_branch": "main",
                     "allow_squash_merge": True, "allow_merge_commit": False,
                     "allow_rebase_merge": False}
        self.pr = {
            "number": 42, "merged": True, "state": "closed", "labels": [{"name": "release"}],
            "base": {"ref": "main", "repo": {"id": 7}},
            "head": {"sha": HEAD, "repo": {"id": 7}},
            "merged_by": {"type": "User", "id": 11},
            "merge_commit_sha": self.revision, "html_url": "https://github.com/owner/project/pull/42",
        }
        self.policy = {
            "id": 1, "target": "branch", "enforcement": "active", "bypass_actors": [],
            "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
            "rules": [
                {"type": "deletion"}, {"type": "non_fast_forward"},
                {"type": "pull_request", "parameters": {"allowed_merge_methods": ["squash"]}},
                {"type": "required_status_checks", "parameters": {
                    "required_status_checks": [{"context": "CI", "integration_id": 15368}]}},
            ],
        }
        self.check = {"name": "CI", "id": 55, "app": {"id": 15368, "slug": "github-actions"},
                      "head_sha": HEAD, "status": "completed", "conclusion": "success"}
        tag = "package-name-v1.1.0" if self.library else "v1.1.0"
        self.branch = f"acme-release/pr-42/{tag}/run-99-attempt-1"
        self.origin = {"id": 99, "path": release.HANDOFF_WORKFLOW, "event": "pull_request",
                       "repository": {"id": 7}, "run_attempt": 1, "head_sha": self.revision,
                       "created_at": NOW, "pull_requests": []}
        self.observed = {
            "id": 100, "workflow_id": 5, "path": release.DIST_WORKFLOW,
            "repository": {"id": 7}, "head_repository": {"id": 7},
            "head_sha": self.revision, "head_branch": self.branch, "event": "workflow_dispatch",
            "created_at": "9999-12-31T23:59:59Z", "status": "completed",
            "conclusion": "success", "run_attempt": 1,
            "actor": {"id": 41898282, "login": "github-actions[bot]", "type": "Bot"},
            "html_url": "https://github.com/owner/project/actions/runs/100"}
        self.refresh()

    @staticmethod
    def cargo(version):
        return (f'[package]\nname="package-name"\nversion="{version}"\npublish=false\n'
                'repository="https://github.com/owner/project"\n'
                '[package.metadata.dist]\ndist=true\n[profile.dist]\ninherits="release"\n')

    @staticmethod
    def dist_config():
        return (
            '[workspace]\nmembers=["cargo:."]\n[dist]\ncargo-dist-version="0.34.0"\n'
            'ci="github"\ndispatch-releases=true\ngithub-release="host"\ncache-builds=false\n'
            f'targets={json.dumps(list(release.TARGETS))}\n'
            'include=["LICENSE"]\ninstallers=[]\nsource-tarball=false\n'
            '[dist.github-action-commits]\n'
            '"actions/checkout"="3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7"\n'
            '"actions/upload-artifact"="cf430e030ddbb5b0abf93d22962f4752f3646cd9 '
            '# ratchet:actions/upload-artifact@v7.0.2"\n'
            '"actions/download-artifact"="9000827ccba6bdab643e8b6fd33ac0654aef8333 '
            '# ratchet:actions/download-artifact@v8.0.2"\n')

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, stderr=subprocess.PIPE).decode().strip()

    def record_external(self):
        inputs = {}
        for name in (".cargo/config", ".cargo/config.toml", "Cargo.lock", "Cargo.toml",
                     "dist-workspace.toml", "rust-toolchain.toml"):
            path = self.root / name
            inputs[name] = hashlib.sha256(path.read_bytes()).hexdigest() if path.exists() else None
        record = {"format_version": 1, "tools": [{
            "module": "github-release-execution", "tool": "cargo-dist", "version": "0.34.0",
            "generation_options": ["generate", "--mode", "ci"], "inputs": inputs,
            "outputs": {".github/workflows/release.yml": hashlib.sha256(
                (self.root / ".github/workflows/release.yml").read_bytes()).hexdigest()},
        }]}
        if self.library:
            publisher = ".github/workflows/publish-crate.yml"
            record["tools"][0]["inputs"][publisher] = hashlib.sha256(
                (self.root / publisher).read_bytes()).hexdigest()
            version = tomllib.loads((self.root / "Cargo.toml").read_text())["package"]["version"]
            record["tools"][0]["generation_options"] += ["--tag", "package-name-v" + version]
        (self.root / "factory/external-files.json").write_text(json.dumps(record))

    def refresh(self):
        self.api.get("", self.repo)
        self.api.get("/git/ref/heads/main", {"object": {"type": "commit", "sha": self.revision}})
        self.api.get("/contents/factory/factory.toml?ref=" + self.revision, {
            "type": "file", "encoding": "base64",
            "content": base64.b64encode(self.config.encode()).decode()})
        self.api.get("/pulls/42", self.pr)
        self.api.get("/commits/" + self.revision,
                     {"sha": self.revision, "parents": [{"sha": self.parent}]})
        self.api.get("/compare/" + self.revision + "...main",
                     {"status": "ahead", "merge_base_commit": {"sha": self.revision}})
        self.api.collection("/rulesets?includes_parents=true", [{"id": 1, "enforcement": "active"}])
        self.api.get("/rulesets/1", self.policy)
        self.api.collection("/commits/" + HEAD + "/check-runs?filter=latest",
                            [self.check], "check_runs")
        self.api.collection("/tags", [{"name": "historical-tag"}, {"name": "v1.0.0"}])
        self.api.collection("/releases", [])
        self.api.get("/actions/workflows/release.yml",
                     {"id": 5, "path": release.DIST_WORKFLOW, "state": "active"})
        self.api.get("/actions/runs/99", self.origin)
        self.api.collection("/git/matching-refs/heads/acme-release/pr-42/", [])
        self.set_runs([])
        self.api.get("/git/ref/heads/" + release.encoded(self.branch), {
            "ref": "refs/heads/" + self.branch, "object": {"type": "commit", "sha": self.revision}})

    def set_runs(self, runs):
        endpoint = "/actions/workflows/5/runs?event=workflow_dispatch&branch=" + release.encoded(self.branch)
        self.api.collection(endpoint, runs, "workflow_runs")
        for item in runs:
            self.api.get("/actions/runs/" + str(item["id"]), item)

    def validate(self):
        return release.validate(self.api, self.root, REPOSITORY, 42, "factory/factory.toml", "99")

    def select_homebrew_app(self):
        (self.root / "factory/factory.toml").write_text(
            self.config + '[acme.modules.release.cargo_dist]\n'
            'homebrew_publisher="github-app"\napp_id_secret="TAP_APP_ID"\n'
            'app_private_key_secret="TAP_APP_KEY"\n')
        path = self.root / "dist-workspace.toml"
        path.write_text(path.read_text().replace(
            'installers=[]', 'installers=["homebrew"]\ntap="owner/homebrew-tap"\n'
            'publish-jobs=["./acme-publish-homebrew", "./project-publisher"]'))
        (self.root / ".github/workflows/acme-publish-homebrew.yml").write_text(
            "name: Publish Homebrew Formula\non:\n  workflow_call:\n"
            "    inputs:\n      plan:\n        type: string\n        required: true\n")

    def handoff(self, run_id="99", attempt=1, record=None):
        return release.handoff(self.api, self.root, REPOSITORY, 42, "factory/factory.toml",
                               run_id, attempt, record)

    def write_endpoints(self):
        self.api.responses[("POST", PREFIX + "/git/refs")] = {}
        self.api.responses[("POST", PREFIX + "/actions/workflows/5/dispatches")] = None

    def existing(self, runs=None):
        self.api.collection("/git/matching-refs/heads/acme-release/pr-42/", [{
            "ref": "refs/heads/" + self.branch, "object": {"type": "commit", "sha": self.revision}}])
        evidence = {**self.validate(), "origin_run_attempt": 1, "dist_workflow_id": 5,
                    "candidate_ref": self.branch, "dispatch_started_at": NOW}
        self.api.collection("/actions/runs/99/artifacts", [{
            "id": 10, "name": "acme-handoff-99-1", "expired": False,
            "workflow_run": {"id": 99, "head_sha": self.revision}}], "artifacts")
        self.api.get("/actions/artifacts/10/zip", zipped("acme-handoff.json", evidence))
        self.set_runs([self.observed] if runs is None else runs)

    def publication(self, tap=False):
        if tap:
            path = self.root / "dist-workspace.toml"
            path.write_text(path.read_text().replace('installers=[]', 'installers=["homebrew"]\n'
                            'publish-jobs=["homebrew"]\ntap="owner/homebrew-tap"'))
            self.record_external()
            self.git("add", ".")
            self.git("commit", "--amend", "--quiet", "--no-edit")
            self.revision = self.git("rev-parse", "HEAD")
            self.pr["merge_commit_sha"] = self.revision
            self.origin["head_sha"] = self.revision
            self.observed["head_sha"] = self.revision
            self.refresh()
        self.existing()
        self.api.collection("/actions/runs/100/attempts/1/jobs", [
            {"name": "build-local-artifacts (linux)", "conclusion": "success"},
            {"name": "build-global-artifacts", "conclusion": "success"},
            {"name": "host", "conclusion": "success"},
            {"name": "publish-homebrew-formula", "conclusion": "failure" if tap else "skipped"},
        ], "jobs")
        self.api.get("/git/ref/tags/v1.1.0", {"object": {"type": "commit", "sha": self.revision}})
        self.api.collection("/releases", [{
            "id": 20, "tag_name": "v1.1.0", "draft": False, "prerelease": False,
            "created_at": self.observed["created_at"],
            "published_at": self.observed["created_at"],
            "html_url": "https://github.com/owner/project/releases/tag/v1.1.0"}])
        self.payload = b"release binary bytes, never execute"
        self.plan = {
            "dist_version": "0.34.0", "announcement_tag": "v1.1.0",
            "announcement_is_prerelease": False,
            "releases": [{"app_name": "package-name", "app_version": "1.1.0",
                          "artifacts": ["tool.tar.xz", "tool.tar.xz.sha256"],
                          "hosting": {"github": {"owner": "owner", "repo": "project"}}}],
            "artifacts": {"tool.tar.xz": {"name": "tool.tar.xz", "kind": "executable-zip",
                                        "checksum": "tool.tar.xz.sha256"},
                          "tool.tar.xz.sha256": {"name": "tool.tar.xz.sha256", "kind": "checksum"}}}
        self.manifest = copy.deepcopy(self.plan)
        self.manifest["artifacts"]["tool.tar.xz"]["checksums"] = {"sha256": release.digest(self.payload)}
        self.assets = [
            {"id": 30, "name": "tool.tar.xz", "state": "uploaded", "size": len(self.payload)},
            {"id": 31, "name": "tool.tar.xz.sha256", "state": "uploaded",
             "size": len(self.checksum())},
            {"id": 32, "name": "dist-manifest.json", "state": "uploaded",
             "size": len(json.dumps(self.manifest).encode())}]
        self.api.collection("/releases/20/assets", self.assets)
        self.api.get("/releases/assets/30", self.payload)
        self.api.get("/releases/assets/31", self.checksum())
        self.api.get("/releases/assets/32", json.dumps(self.manifest).encode())
        self.api.collection("/actions/runs/100/artifacts", [{
            "id": 40, "name": "artifacts-plan-dist-manifest", "expired": False,
            "workflow_run": {"id": 100, "head_sha": self.revision}}], "artifacts")
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", self.plan))

    def checksum(self):
        return (release.digest(self.payload) + " *tool.tar.xz\n").encode()

    def observe(self):
        return release.observe(self.api, self.root, REPOSITORY, 100)


class LibraryAdapterTests(HandoffFixture):
    library = True

    @staticmethod
    def cargo(version):
        return HandoffFixture.cargo(version).replace("publish=false\n", "")

    @staticmethod
    def dist_config():
        return HandoffFixture.dist_config().replace(
            'github-release="host"', 'github-release="announce"\npr-run-mode="skip"\n'
            'publish-jobs=["./publish-crate"]')

    def commit_revision(self):
        self.git("add", ".")
        self.git("commit", "--amend", "--quiet", "--no-edit")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.revision
        self.origin["head_sha"] = self.revision
        self.observed["head_sha"] = self.revision
        self.refresh()

    def library_plan(self):
        return {"dist_version": "0.34.0", "announcement_tag": "package-name-v1.1.0",
                "announcement_is_prerelease": False,
                "releases": [{"app_name": "package-name", "app_version": "1.1.0",
                              "hosting": {"github": {"owner": "owner", "repo": "project"}}}]}

    def test_check_uses_explicit_package_tag_and_safe_self_repository_call(self):
        generated = self.root / release.DIST_WORKFLOW
        generated.write_text(
            "jobs:\n  publish:\n    uses: $/.github/workflows/publish-crate.yml\n")
        self.record_external()
        def command(args, cwd):
            if args == ["dist", "--version"]:
                return "cargo-dist 0.34.0"
            if args == ["dist", "generate", "--mode", "ci", "--tag", "package-name-v1.1.0", "--check"]:
                return ""
            if args == ["dist", "plan", "--tag", "package-name-v1.1.0", "--output-format=json"]:
                return json.dumps(self.library_plan())
            self.fail(f"unexpected command: {args}")
        self.assertEqual(release.check(self.root, command)["plan"], "success")
        generated.write_text("jobs:\n  publish:\n    uses: $/.github/workflows/other.yml\n")
        self.record_external()
        with self.assertRaisesRegex(release.ReleaseError, "pins"):
            release.check(self.root, command)

    def test_library_wrong_plan_tag_is_rejected(self):
        (self.root / release.DIST_WORKFLOW).write_text(
            "jobs:\n  publish:\n    uses: $/.github/workflows/publish-crate.yml\n")
        self.record_external()
        plan = {**self.library_plan(), "announcement_tag": "v1.1.0"}
        def command(args, cwd):
            return ("cargo-dist 0.34.0" if args == ["dist", "--version"]
                    else json.dumps(plan) if "plan" in args else "")
        with self.assertRaisesRegex(release.ReleaseError, "tag"):
            release.check(self.root, command)

    def test_real_pinned_library_generator_and_non_publishing_plan(self):
        if not shutil.which("dist"):
            self.skipTest("requires pinned cargo-dist on PATH")
        if release.run(["dist", "--version"], self.root) != "cargo-dist 0.34.0":
            self.skipTest("requires cargo-dist 0.34.0 on PATH")
        release.run(["dist", "generate", "--mode", "ci", "--tag", "package-name-v1.1.0"], self.root)
        self.record_external()
        self.assertEqual(release.check(self.root)["plan"], "success")
        self.assertFalse((self.root / "src/main.rs").exists())
        self.assertNotIn(".github/workflows/publish-crate.yml", self.git("diff", "--name-only"))
        if shutil.which("actionlint"):
            release.run([
                "actionlint", "-shellcheck=", "-pyflakes=", "-ignore",
                r'^reusable workflow call "\$/\.github/workflows/publish-crate\.yml" at "uses" is not following the format ',
                release.DIST_WORKFLOW, ".github/workflows/publish-crate.yml"], self.root)

    def test_handoff_keeps_approved_library_merge_after_main_advances(self):
        current = "c" * 40
        self.api.get("/git/ref/heads/main", {"object": {"type": "commit", "sha": current}})
        self.api.get("/contents/factory/factory.toml?ref=" + current, {
            "type": "file", "encoding": "base64",
            "content": base64.b64encode(self.config.encode()).decode()})
        self.write_endpoints()
        result = self.handoff()
        self.assertEqual(result["merge_sha"], self.revision)
        self.assertEqual(result["tag"], "package-name-v1.1.0")
        self.assertEqual(self.api.writes[0][2], {"ref": "refs/heads/" + self.branch,
                                                "sha": self.revision})
        self.assertEqual(self.api.writes[1][2], {
            "ref": self.branch, "inputs": {"tag": "package-name-v1.1.0"}})

    def test_ordinary_library_pr_cannot_dispatch(self):
        self.api.get("/pulls/42", {**self.pr, "labels": []})
        self.assertFalse(self.handoff()["release"])
        self.assertEqual(self.api.writes, [])

    def test_library_disallowed_crates_io_publication_blocks_handoff(self):
        for value in ("false", "[]", '["private-registry"]'):
            (self.root / "Cargo.toml").write_text(self.cargo("1.1.0").replace(
                "[package]\n", f"[package]\npublish={value}\n"))
            self.record_external()
            self.commit_revision()
            with self.assertRaisesRegex(release.ReleaseError, "publication"):
                self.handoff()
            self.assertEqual(self.api.writes, [])

    def test_publisher_drift_and_wrong_snapshot_tag_block_writes(self):
        publisher = self.root / ".github/workflows/publish-crate.yml"
        publisher.write_text(publisher.read_text() + "# drift\n")
        self.commit_revision()
        with self.assertRaisesRegex(release.ReleaseError, "baseline"):
            self.handoff()
        self.assertEqual(self.api.writes, [])
        self.record_external()
        path = self.root / release.EXTERNAL_RECORD
        record = json.loads(path.read_text())
        record["tools"][0]["generation_options"][-1] = "v1.1.0"
        path.write_text(json.dumps(record))
        self.commit_revision()
        with self.assertRaisesRegex(release.ReleaseError, "baseline"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_library_observation_does_not_infer_registry_or_download_success(self):
        self.existing()
        self.api.collection("/actions/runs/100/attempts/1/jobs", [
            {"name": "custom-publish-crate / publish", "conclusion": "success"},
            {"name": "announce", "conclusion": "success"}], "jobs")
        self.api.get("/git/ref/tags/package-name-v1.1.0", {
            "object": {"type": "commit", "sha": self.revision}})
        self.api.collection("/releases", [{
            "id": 20, "tag_name": "package-name-v1.1.0", "draft": False, "prerelease": False,
            "published_at": self.observed["created_at"],
            "html_url": "https://github.com/owner/project/releases/tag/package-name-v1.1.0"}])
        self.api.collection("/releases/20/assets", [])
        self.api.collection("/actions/runs/100/artifacts", [{
            "id": 40, "name": "artifacts-plan-dist-manifest", "expired": False,
            "workflow_run": {"id": 100, "head_sha": self.revision}}], "artifacts")
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", self.library_plan()))
        result = self.observe()
        self.assertEqual(result["github_publication"], "published")
        self.assertEqual(result["registry_publication"], "unverified")
        self.assertEqual(result["publisher_job"], "success")
        self.assertEqual(result["verification"]["outcome"], "unverified")
        self.assertEqual(result["verification"]["binary_downloads"], "not_selected")
        self.assertEqual(self.api.writes, [])
        plan = self.library_plan()
        plan["releases"][0]["app_name"] = "other"
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", plan))
        self.assertEqual(self.observe()["verification"]["outcome"], "failure")


class EligibilityTests(HandoffFixture):
    def test_release_handoff_accepts_the_existing_labels_canonical_case(self):
        self.pr["labels"] = [{"name": "RELEASE"}]
        self.api.get("/pulls/42", self.pr)
        self.assertTrue(self.validate()["release"])
        self.pr["labels"] = [{"name": "release: other"}]
        self.api.get("/pulls/42", self.pr)
        self.assertFalse(self.validate()["release"])

    def test_disabled_module_and_repository_variable_cannot_enable_handoff(self):
        for setting in ("enabled=false\n", ""):
            with self.subTest(setting=setting):
                disabled = self.config.replace("enabled=true\n", setting)
                self.api.get("/contents/factory/factory.toml?ref=" + self.revision, {
                    "type": "file", "encoding": "base64",
                    "content": base64.b64encode(disabled.encode()).decode()})
                with patch.dict(os.environ, {"ACME_GITHUB_RELEASE_ENABLED": "true"}):
                    with self.assertRaisesRegex(release.ReleaseError, "does not select"):
                        self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_merged_disable_blocks_enabled_current_policy(self):
        path = self.root / "factory/factory.toml"
        path.write_text(self.config.replace("enabled=true", "enabled=false"))
        self.git("add", ".")
        self.git("commit", "--amend", "--quiet", "--no-edit")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.revision
        self.refresh()
        with self.assertRaisesRegex(release.ReleaseError, "does not select"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_authenticated_squash_revision_not_current_branch_or_pr_head(self):
        current = "c" * 40
        self.api.get("/git/ref/heads/main", {"object": {"type": "commit", "sha": current}})
        self.api.get("/contents/factory/factory.toml?ref=" + current, {
            "type": "file", "encoding": "base64",
            "content": base64.b64encode(self.config.encode()).decode()})
        result = self.validate()
        self.assertEqual(result["merge_sha"], self.revision)
        self.assertNotEqual(result["merge_sha"], HEAD)
        self.assertEqual(result["current_policy_revision"], current)

    def test_invalid_labeled_candidates_fail_without_writes(self):
        cases = [
            ("merged", False), ("merged_by", {"type": "Bot", "id": 1}),
            ("merge_commit_sha", HEAD),
            ("base", {"ref": "other", "repo": {"id": 7}}),
            ("head", {"sha": HEAD, "repo": {"id": 8}})]
        for key, value in cases:
            with self.subTest(key=key):
                pr = {**self.pr, key: value}
                self.api.get("/pulls/42", pr)
                with self.assertRaises(release.ReleaseError):
                    self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_policy_check_application_and_head_are_required(self):
        for change in ({"head_sha": "a" * 40}, {"app": {"id": 1, "slug": "github-actions"}},
                       {"conclusion": "failure"}):
            self.api.collection("/commits/" + HEAD + "/check-runs?filter=latest",
                                [{**self.check, **change}], "check_runs")
            with self.assertRaisesRegex(release.ReleaseError, "required Actions check"):
                self.validate()

    def test_bypass_actors_omitted_empty_and_non_empty(self):
        for value in (None, [], [{"actor_id": 1}]):
            policy = copy.deepcopy(self.policy)
            if value is None:
                del policy["bypass_actors"]
            else:
                policy["bypass_actors"] = value
            self.api.get("/rulesets/1", policy)
            if value:
                with self.assertRaisesRegex(release.ReleaseError, "bypass"):
                    self.validate()
            else:
                self.assertTrue(self.validate()["release"])
        self.assertFalse(any("protection" in endpoint for _, endpoint in self.api.requests))

    def test_unknown_api_state_fails_closed(self):
        self.api.get("/git/ref/heads/main", release.APIError("visibility unavailable", 403))
        with self.assertRaises(release.APIError):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_release_revision_rejects_unreviewed_cargo_settings_and_nonconcrete_toolchain(self):
        for path, text in (
                (".cargo/config.toml", '[build]\nrustflags=["--cfg=other"]\n'),
                ("rust-toolchain.toml", '[toolchain]\nchannel="stable"\n')):
            with self.subTest(path=path):
                target = self.root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text)
                self.git("add", ".")
                self.git("commit", "--amend", "--quiet", "--no-edit")
                self.revision = self.git("rev-parse", "HEAD")
                self.pr["merge_commit_sha"] = self.revision
                self.refresh()
                with self.assertRaises(release.ReleaseError):
                    self.handoff()
                self.assertEqual(self.api.writes, [])
                if path.startswith(".cargo"):
                    target.unlink()

    def test_stable_versions_and_notes_reject_ambiguous_or_empty_entries(self):
        for version in ("01.2.3", "1.2", "1.2.3-rc1"):
            with self.assertRaises(release.ReleaseError):
                release.stable(version)
        for text in ("## 1.1.0\n", "## 1.1.0\nA\n## 1.1.0\nB\n"):
            with self.assertRaises(release.ReleaseError):
                release.changelog_entry(text, "1.1.0")

    def test_paginated_collections_and_safe_git_paths(self):
        self.api.collection("/tags", [{"name": str(index)} for index in range(101)])
        self.assertEqual(len(release.pages(self.api, PREFIX + "/tags")), 101)
        for path in ("../Cargo.toml", "/Cargo.toml", "a//b", "a\\b"):
            with self.assertRaises(release.ReleaseError):
                release.git_file(self.root, self.revision, path)


class DispatchTests(HandoffFixture):
    def test_non_release_pr_skips_handoff_without_writes(self):
        self.api.get("", {"id": 7, "full_name": REPOSITORY, "default_branch": "main"})
        self.api.get("/pulls/42", {**self.pr, "labels": []})
        result = self.handoff()
        self.assertFalse(result["release"])
        self.assertEqual(self.api.writes, [])

    def test_omitted_rest_merge_settings_require_fresh_repository_evidence(self):
        self.api.get("", {"id": 7, "full_name": REPOSITORY, "default_branch": "main"})
        self.write_endpoints()
        self.api.merge_policy = lambda: self.repo
        self.assertEqual(self.handoff()["merge_sha"], self.revision)
        self.assertEqual(len(self.api.writes), 2)

        self.api.writes.clear()
        policies = iter([self.repo, self.repo, {**self.repo, "allow_rebase_merge": True}])
        self.api.merge_policy = lambda: next(policies)
        with self.assertRaisesRegex(release.ReleaseError, "squash-only"):
            self.handoff()
        self.assertEqual([endpoint for _, endpoint, _ in self.api.writes], [PREFIX + "/git/refs"])

    def test_partial_rest_merge_policy_cannot_be_overruled(self):
        for value in (True, None, 0):
            with self.subTest(value=value):
                partial = {**self.repo, "allow_merge_commit": value}
                del partial["allow_rebase_merge"]
                self.api.get("", partial)
                with self.assertRaisesRegex(release.ReleaseError, "repository merge policy"):
                    self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_graphql_merge_policy_must_be_complete_and_match_the_repository(self):
        partial = self.repo.copy()
        del partial["allow_merge_commit"]
        self.api.get("", partial)
        self.api.merge_policy = release.GitHub(REPOSITORY).merge_policy
        for policy, reason in (
                (partial, "unavailable"),
                ({**self.repo, "id": 8}, "identity"),
                ({**self.repo, "full_name": "other/project"}, "identity"),
                ({**self.repo, "allow_squash_merge": 1}, "unavailable"),
                ({**self.repo, "allow_merge_commit": True}, "squash-only"),
                ({**self.repo, "allow_squash_merge": False}, "squash-only")):
            with self.subTest(policy=policy), patch.object(
                    release, "run", return_value=json.dumps({"data": {"repository": policy}})):
                with self.assertRaisesRegex(release.ReleaseError, reason):
                    self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_failed_or_partial_graphql_query_blocks_handoff(self):
        self.api.get("", {"id": 7, "full_name": REPOSITORY, "default_branch": "main"})
        self.api.merge_policy = release.GitHub(REPOSITORY).merge_policy
        partial = {"errors": [{"message": "denied"}], "data": {"repository": self.repo}}
        for result in (release.ReleaseError("denied"), "not json", json.dumps(partial),
                       '{"data":{"repository":null}}'):
            with self.subTest(result=result), patch.object(release, "run", side_effect=[result]):
                with self.assertRaisesRegex(release.ReleaseError, "repository merge policy unavailable"):
                    self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_unrelated_origin_events_or_identity_block_handoff_before_writes(self):
        self.write_endpoints()
        for field, value in (
                ("event", "pull_request_target"), ("event", "push"),
                ("event", "workflow_dispatch"), ("path", ".github/workflows/other.yml"),
                ("repository", {"id": 8}), ("id", 100), ("run_attempt", 0)):
            with self.subTest(field=field, value=value):
                self.api.writes.clear()
                self.api.get("/actions/runs/99", {**self.origin, field: value})
                with self.assertRaisesRegex(release.ReleaseError, "origin"):
                    self.handoff()
                self.assertEqual(self.api.writes, [])

    def test_external_verification_uses_the_approved_commit_not_the_checkout(self):
        (self.root / release.DIST_WORKFLOW).write_text("uncommitted generated change\n")
        (self.root / "factory/external-files.json").write_text("{}")
        (self.root / "Cargo.toml").write_text("not the approved project\n")
        self.write_endpoints()
        self.assertEqual(self.handoff()["merge_sha"], self.revision)
        self.assertEqual(len(self.api.writes), 2)

    def test_stale_committed_external_outputs_block_all_handoff_writes(self):
        (self.root / release.DIST_WORKFLOW).write_text("changed after validation\n")
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "stale generated file")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.revision
        self.refresh()
        self.write_endpoints()
        with self.assertRaisesRegex(release.ReleaseError, "external-files.json"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_missing_external_baseline_blocks_handoff_before_writes(self):
        (self.root / "factory/external-files.json").unlink()
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "missing baseline")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.revision
        self.refresh()
        self.write_endpoints()
        with self.assertRaisesRegex(release.ReleaseError, "external-files.json"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_exact_merge_ref_and_tag_dispatch_and_no_packaging_writes(self):
        self.write_endpoints()
        records = []
        result = self.handoff(record=lambda value: records.append(copy.deepcopy(value)))
        self.assertEqual(result["handoff"], "awaiting_run_visibility")
        self.assertEqual(self.api.writes, [
            ("POST", PREFIX + "/git/refs", {"ref": "refs/heads/" + self.branch, "sha": self.revision}),
            ("POST", PREFIX + "/actions/workflows/5/dispatches",
             {"ref": self.branch, "inputs": {"tag": "v1.1.0"}})])
        self.assertIn("dispatch_started_at", records[-1])

    def test_policy_is_rechecked_before_each_write(self):
        for stop_at in (2, 3):
            with self.subTest(stop_at=stop_at):
                self.write_endpoints()
                self.api.writes.clear()
                original = release.validate
                calls = []

                def recheck(*args):
                    calls.append(True)
                    if len(calls) == stop_at:
                        raise release.ReleaseError("current automatic handoff disabled")
                    return original(*args)

                with patch.object(release, "validate", side_effect=recheck):
                    with self.assertRaisesRegex(release.ReleaseError, "disabled"):
                        self.handoff()
                self.assertEqual(len(self.api.writes), stop_at - 2)

    def test_lost_ref_or_dispatch_response_never_repeats_mutation(self):
        for endpoint in ("/git/refs", "/actions/workflows/5/dispatches"):
            with self.subTest(endpoint=endpoint):
                self.write_endpoints()
                self.api.writes.clear()
                self.api.responses[("POST", PREFIX + endpoint)] = release.APIError("timeout")
                with self.assertRaisesRegex(release.ReleaseError, "ambiguous"):
                    self.handoff()
                self.assertEqual(len([item for item in self.api.writes
                                      if item[1] == PREFIX + endpoint]), 1)

    def test_existing_run_retries_new_origin_and_attempt_are_read_only(self):
        self.existing()
        self.origin["run_attempt"] = 2
        self.api.get("/actions/runs/99", self.origin)
        result = self.handoff(attempt=2)
        self.assertEqual(result["dist_run_id"], 100)
        self.assertEqual(result["origin_run_attempt"], 1)
        self.assertEqual(self.api.writes, [])
        other = {**self.origin, "id": 101}
        self.api.get("/actions/runs/101", other)
        self.assertEqual(self.handoff(run_id="101")["origin_run_id"], 99)
        self.assertEqual(self.api.writes, [])

    def test_retained_ref_without_visible_run_blocks_retry_and_new_origin(self):
        self.existing([])
        with self.assertRaisesRegex(release.ReleaseError, "ambiguous handoff"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_duplicate_runs_and_candidate_refs_fail_closed(self):
        self.existing([self.observed, {**self.observed, "id": 101}])
        with self.assertRaisesRegex(release.ReleaseError, "ambiguous duplicate"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_existing_tag_or_release_prevents_new_dispatch(self):
        self.api.get("/git/ref/tags/v1.1.0", {"object": {"type": "commit", "sha": self.revision}})
        with self.assertRaisesRegex(release.ReleaseError, "already exists"):
            self.handoff()
        self.assertEqual(self.api.writes, [])

    def test_moved_candidate_ref_is_never_retargeted_or_dispatched(self):
        self.write_endpoints()
        self.api.get("/git/ref/heads/" + release.encoded(self.branch),
                     {"object": {"type": "commit", "sha": HEAD}})
        with self.assertRaisesRegex(release.ReleaseError, "moved"):
            self.handoff()
        self.assertEqual(len(self.api.writes), 1)
        self.assertEqual(self.api.writes[0][1], PREFIX + "/git/refs")


class ObservationTests(HandoffFixture):
    def test_read_only_download_verification_uses_plan_manifest_and_checksums(self):
        self.publication()
        result = self.observe()
        self.assertEqual(result["github_publication"], "published")
        self.assertEqual(result["verification"]["outcome"], "success")
        self.assertEqual(result["verification"]["installation"], "unverified")
        self.assertEqual(result["tap_publication"], "not_selected")
        self.assertEqual(self.api.writes, [])

    def test_partial_homebrew_failure_preserves_github_success_and_recovery(self):
        self.publication(tap=True)
        self.observed["conclusion"] = "failure"
        self.api.get("/actions/runs/100", self.observed)
        result = self.observe()
        self.assertEqual(result["overall"], "failure")
        self.assertEqual(result["build"], "success")
        self.assertEqual(result["github_publication"], "published")
        self.assertEqual(result["tap_publication"], "failure")
        self.assertIn("do not roll back GitHub", " ".join(result["recovery"]))

    def test_homebrew_app_job_reports_tap_outcome_separately(self):
        self.select_homebrew_app()
        self.record_external()
        self.git("add", ".")
        self.git("commit", "--amend", "--quiet", "--no-edit")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.origin["head_sha"] = self.observed["head_sha"] = self.revision
        self.refresh()
        self.publication()
        for conclusion, expected in (("success", "success"), ("failure", "failure"),
                                     ("cancelled", "failure"), (None, "unknown")):
            self.api.collection("/actions/runs/100/attempts/1/jobs", [
                {"name": "custom-acme-publish-homebrew / publish-homebrew-formula",
                 "conclusion": conclusion},
                {"name": "custom-project-publisher / publish", "conclusion": "success"},
                {"name": "custom-acme-publish-homebrew-extra / publish", "conclusion": "failure"},
            ], "jobs")
            with self.subTest(conclusion=conclusion):
                result = self.observe()
                self.assertEqual(result["github_publication"], "published")
                self.assertEqual(result["tap_publication"], expected)
                self.assertEqual(result["custom_publish_jobs"], {"project-publisher": "success"})
                if expected == "failure":
                    self.assertIn("do not roll back GitHub", " ".join(result["recovery"]))
                self.assertEqual(self.api.writes, [])

    def test_checksum_failure_is_post_publication_not_a_gate(self):
        self.publication()
        self.api.get("/releases/assets/30", b"x" * len(self.payload))
        result = self.observe()
        self.assertEqual(result["github_publication"], "published")
        self.assertEqual(result["verification"]["outcome"], "failure")
        self.assertIn("checksum", result["verification"]["detail"])
        self.assertEqual(self.api.writes, [])

    def test_missing_download_is_incomplete_not_unpublished(self):
        self.publication()
        self.api.collection("/releases/20/assets", self.assets[1:])
        result = self.observe()
        self.assertEqual(result["github_publication"], "incomplete")
        self.assertIn("missing release download", result["verification"]["detail"])

    def test_annotated_tag_and_moved_tag(self):
        self.publication()
        self.api.get("/git/ref/tags/v1.1.0", {"object": {"type": "tag", "sha": HEAD}})
        self.api.get("/git/tags/" + HEAD, {"object": {"type": "commit", "sha": self.revision}})
        self.assertEqual(self.observe()["verification"]["outcome"], "success")
        self.api.get("/git/tags/" + HEAD, {"object": {"type": "commit", "sha": HEAD}})
        self.assertEqual(self.observe()["github_publication"], "unknown")

    def test_unrelated_manual_run_or_forged_workflow_identity_never_reports(self):
        self.publication()
        for field, value in (
                ("head_sha", HEAD), ("path", ".github/workflows/evil.yml"),
                ("workflow_id", 9), ("event", "push"), ("head_repository", {"id": 9}),
                ("actor", {"id": 11, "type": "User", "login": "human"})):
            with self.subTest(field=field):
                self.api.get("/actions/runs/100", {**self.observed, field: value})
                with self.assertRaises(release.ReleaseError):
                    release.report(self.api, self.root, REPOSITORY, 100)
                self.assertEqual(self.api.writes, [])

    def test_forged_origin_or_artifact_cannot_authorize_pr_report(self):
        self.publication()
        for field, value in (
                ("path", ".github/workflows/other.yml"), ("event", "pull_request_target"),
                ("event", "push"), ("repository", {"id": 8})):
            with self.subTest(field=field, value=value):
                self.api.get("/actions/runs/99", {**self.origin, field: value})
                with self.assertRaisesRegex(release.ReleaseError, "origin"):
                    release.report(self.api, self.root, REPOSITORY, 100)
                self.assertEqual(self.api.writes, [])

    def test_run_must_not_predate_recorded_dispatch(self):
        self.publication()
        self.api.get("/actions/runs/100", {**self.observed, "created_at": "2000-01-01T00:00:00Z"})
        with self.assertRaisesRegex(release.ReleaseError, "predates"):
            self.observe()

    def test_preexisting_release_is_not_claimed_as_correlated_publication(self):
        self.publication()
        self.api.collection("/releases", [{
            "id": 20, "tag_name": "v1.1.0", "draft": False, "prerelease": False,
            "published_at": "2000-01-01T00:00:00Z", "html_url": "https://github.com/release"}])
        result = self.observe()
        self.assertEqual(result["github_publication"], "unknown")
        self.assertIn("predates", " ".join(result["recovery"]))

    def test_old_release_created_at_and_new_published_at_uses_publication_time(self):
        self.publication()
        published = self.api.responses[("GET", PREFIX + "/releases?per_page=100&page=1")][0]
        published["created_at"] = "2000-01-01T00:00:00Z"
        self.assertEqual(self.observe()["github_publication"], "published")

    def test_observation_after_current_policy_disable_still_checks_the_approved_merge(self):
        self.publication()
        disabled = self.config.replace("enabled=true", "enabled=false")
        self.api.get("/contents/factory/factory.toml?ref=" + self.revision, {
            "type": "file", "encoding": "base64",
            "content": base64.b64encode(disabled.encode()).decode()})
        self.assertEqual(self.observe()["verification"]["outcome"], "success")
        self.assertEqual(self.api.writes, [])

    def test_unavailable_plan_or_download_is_unverified_not_checksum_failure(self):
        self.publication()
        self.api.collection("/actions/runs/100/artifacts", [], "artifacts")
        result = self.observe()
        self.assertEqual(result["verification"]["outcome"], "unverified")
        self.assertEqual(result["github_publication"], "published")
        self.publication()
        self.api.get("/releases/assets/30", release.APIError("unavailable", 403))
        self.assertEqual(self.observe()["verification"]["outcome"], "unverified")

    def test_authenticated_origin_can_have_empty_pr_list_and_advanced_default_head(self):
        self.publication()
        advanced = {**self.origin, "head_sha": HEAD, "pull_requests": []}
        self.api.get("/actions/runs/99", advanced)
        artifact = self.api.responses[("GET", PREFIX + "/actions/runs/99/artifacts?per_page=100&page=1")]
        artifact["artifacts"][0]["workflow_run"]["head_sha"] = HEAD
        self.assertEqual(self.observe()["verification"]["outcome"], "success")

    def test_manifest_github_identity_is_case_insensitive_but_not_cross_repository(self):
        self.publication()
        candidate = release.candidate_from_ref(self.api, REPOSITORY, self.branch)
        for owner, expected in (("OWNER", True), ("other", False)):
            self.plan["releases"][0]["hosting"]["github"]["owner"] = owner
            if expected:
                self.assertTrue(release.manifest_assets(self.plan, candidate))
            else:
                with self.assertRaisesRegex(release.ReleaseError, "repository differs"):
                    release.manifest_assets(self.plan, candidate)

    def test_manifest_download_path_allows_trailing_slash_but_not_another_tag(self):
        self.publication()
        candidate = release.candidate_from_ref(self.api, REPOSITORY, self.branch)
        hosting = self.plan["releases"][0]["hosting"]["github"]
        for suffix in ("", "/"):
            hosting["artifact_download_path"] = "/owner/project/releases/download/v1.1.0" + suffix
            self.assertTrue(release.manifest_assets(self.plan, candidate))
        hosting["artifact_download_path"] = "/owner/project/releases/download/v1.0.0/"
        with self.assertRaisesRegex(release.ReleaseError, "download path differs"):
            release.manifest_assets(self.plan, candidate)

    def test_small_runner_clock_skew_does_not_lose_run_correlation(self):
        self.publication()
        data = self.api.responses[("GET", PREFIX + "/actions/artifacts/10/zip")]
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            evidence = json.loads(archive.read("acme-handoff.json"))
        evidence["dispatch_started_at"] = "9999-12-31T23:59:59Z"
        self.api.get("/actions/artifacts/10/zip", zipped("acme-handoff.json", evidence))
        observed = {**self.observed, "created_at": "9999-12-31T23:59:30Z"}
        self.api.get("/actions/runs/100", observed)
        self.assertEqual(self.observe()["verification"]["outcome"], "success")

    def test_checksumless_auxiliary_download_is_presence_only_not_installation_proof(self):
        self.publication()
        for manifest in (self.plan, self.manifest):
            manifest["releases"][0]["artifacts"].append("extra.txt")
            manifest["artifacts"]["extra.txt"] = {"name": "extra.txt", "kind": "unknown"}
        self.assets.append({"id": 33, "name": "extra.txt", "state": "uploaded", "size": 5})
        data = json.dumps(self.manifest).encode()
        self.assets[2]["size"] = len(data)
        self.api.collection("/releases/20/assets", self.assets)
        self.api.get("/releases/assets/32", data)
        self.api.get("/releases/assets/33", b"extra")
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", self.plan))
        result = self.observe()
        self.assertEqual(result["verification"]["outcome"], "unverified")
        self.assertEqual(result["verification"]["presence_only"], ["extra.txt"])
        self.assertEqual(result["verification"]["installation"], "unverified")

    def test_informational_artifact_is_not_treated_as_a_download(self):
        self.publication()
        self.plan["releases"][0]["artifacts"].append("information")
        self.plan["artifacts"]["information"] = {"kind": "unknown"}
        self.manifest["releases"][0]["artifacts"].append("information")
        self.manifest["artifacts"]["information"] = {"kind": "unknown"}
        data = json.dumps(self.manifest).encode()
        self.assets[2]["size"] = len(data)
        self.api.collection("/releases/20/assets", self.assets)
        self.api.get("/releases/assets/32", data)
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", self.plan))
        self.assertEqual(self.observe()["verification"]["outcome"], "success")

    def test_unified_checksum_binds_selected_download_bytes(self):
        self.publication()
        for manifest in (self.plan, self.manifest):
            manifest["releases"][0]["artifacts"].append("sha256.sum")
            manifest["artifacts"]["sha256.sum"] = {"name": "sha256.sum", "kind": "unified-checksum"}
        self.assets.append({"id": 33, "name": "sha256.sum", "state": "uploaded",
                            "size": len(self.checksum())})
        data = json.dumps(self.manifest).encode()
        self.assets[2]["size"] = len(data)
        self.api.collection("/releases/20/assets", self.assets)
        self.api.get("/releases/assets/32", data)
        self.api.get("/releases/assets/33", self.checksum())
        self.api.get("/actions/artifacts/40/zip", zipped("plan-dist-manifest.json", self.plan))
        self.assertEqual(self.observe()["verification"]["outcome"], "success")
        self.api.get("/releases/assets/33", b"0" * 64 + b" *tool.tar.xz\n")
        self.assertEqual(self.observe()["verification"]["outcome"], "failure")

    def test_status_reobservation_and_report_do_not_publish_or_execute_downloads(self):
        self.publication()
        self.api.collection("/issues/42/comments", [])
        self.api.responses[("POST", PREFIX + "/issues/42/comments")] = {"id": 1}
        with patch.object(release.subprocess, "run", wraps=subprocess.run) as command:
            first = release.report(self.api, self.root, REPOSITORY, 100)
            self.assertTrue(all(call.args[0][0] == "git" for call in command.call_args_list))
        body = self.api.writes[-1][2]["body"]
        self.api.collection("/issues/42/comments", [{
            "id": 1, "body": body, "user": {"login": "github-actions[bot]"}}])
        second = release.report(self.api, self.root, REPOSITORY, 100)
        self.assertEqual(first, second)
        self.assertEqual(len(self.api.writes), 1)
        self.assertEqual(self.api.writes[0][1], PREFIX + "/issues/42/comments")


class SetupTests(HandoffFixture):
    def test_external_snapshot_rejects_crlf_even_when_the_hash_matches(self):
        path = self.root / "rust-toolchain.toml"
        path.write_bytes(b'[toolchain]\r\nchannel="1.85"\r\n')
        self.record_external()
        with self.assertRaisesRegex(release.ReleaseError, "LF.*rust-toolchain.toml"):
            release.verify_external(self.root)

    def test_external_snapshot_rejects_identity_inventory_and_optional_input_changes(self):
        baseline = (self.root / "factory/external-files.json").read_text()
        record = json.loads(baseline)
        changes = [
            {"format_version": True, "tools": record["tools"]},
            {**record, "extra": "not supported"},
            {**record, "tools": []},
            {**record, "tools": [{**record["tools"][0], "version": "0.31.0"}]},
            {**record, "tools": [{**record["tools"][0], "generation_options": ["generate"]}]},
            {**record, "tools": [{**record["tools"][0], "outputs": {"../other": "a" * 64}}]},
        ]
        for invalid in changes:
            with self.subTest(record=invalid):
                (self.root / "factory/external-files.json").write_text(json.dumps(invalid))
                with self.assertRaisesRegex(release.ReleaseError, "external-files.json"):
                    release.verify_external(self.root)
        (self.root / "factory/external-files.json").write_text(baseline)
        (self.root / ".cargo").mkdir()
        (self.root / ".cargo/config.toml").write_text("[net]\nretry=3\n")
        with self.assertRaisesRegex(release.ReleaseError, "external-files.json"):
            release.verify_external(self.root)

    def test_package_metadata_cannot_replace_dist_workspace(self):
        workspace = release.local_dist(self.root)
        self.assertEqual(workspace["source"], "dist-workspace.toml")
        dist = (self.root / "dist-workspace.toml").read_text()
        package = self.cargo("1.1.0").replace("[package.metadata.dist]\ndist=true\n", "")
        package += dist[dist.index("[dist]"):].replace("[dist", "[package.metadata.dist")
        package = package.replace('[package.metadata.dist]\n', '[package.metadata.dist]\ndist=true\n', 1)
        (self.root / "Cargo.toml").write_text(package)
        (self.root / "dist-workspace.toml").unlink()
        with self.assertRaisesRegex(release.ReleaseError, "dist-workspace.toml"):
            release.local_dist(self.root)

    def test_retired_factory_fields_have_actionable_migration_errors(self):
        for field in ("publication_enabled", "dist_config", "targets", "binary", "include"):
            document = {"acme": {"schema_version": 2, "version": "0.13.0",
                                 "modules": {"release": {
                                     "enabled": True, "implementation": "cargo_dist", field: False}}}}
            with self.subTest(field=field), self.assertRaisesRegex(release.ReleaseError, "acme.modules.release accepts only"):
                release.active_settings(document)

    def test_homebrew_formula_without_tap_publication_needs_no_tap(self):
        path = self.root / "dist-workspace.toml"
        path.write_text(path.read_text().replace('installers=[]', 'installers=["homebrew"]'))
        self.assertFalse(release.local_dist(self.root)["tap_selected"])
        path.write_text(path.read_text().replace('installers=["homebrew"]',
                                                'installers=["homebrew"]\npublish-jobs=["homebrew"]'))
        with self.assertRaisesRegex(release.ReleaseError, "Homebrew requires"):
            release.local_dist(self.root)

    def test_homebrew_app_handoff_requires_matching_publisher_selection(self):
        self.select_homebrew_app()
        factory = self.root / "factory/factory.toml"
        workspace = self.root / "dist-workspace.toml"
        configured, dist = factory.read_text(), workspace.read_text()
        for setting, job in ((False, True), (True, False)):
            factory.write_text(configured if setting else self.config)
            workspace.write_text(dist if job else self.dist_config())
            self.record_external()
            self.git("add", ".")
            self.git("commit", "--amend", "--quiet", "--no-edit")
            self.revision = self.git("rev-parse", "HEAD")
            self.pr["merge_commit_sha"] = self.origin["head_sha"] = self.observed["head_sha"] = self.revision
            self.refresh()
            with self.subTest(setting=setting, job=job), \
                    self.assertRaisesRegex(release.ReleaseError, "Homebrew publisher"):
                self.validate()

    def test_snapshot_cli_rejects_output_before_it_can_overwrite_the_baseline(self):
        baseline = self.root / "factory/external-files.json"
        recorded = baseline.read_bytes()
        with chdir(self.root), patch("sys.stderr", new_callable=io.StringIO) as stderr, \
                self.assertRaises(SystemExit) as error:
            release.main(["check-snapshot", "--output", "factory/external-files.json"])
        self.assertEqual(error.exception.code, 2)
        self.assertIn("--output", stderr.getvalue())
        self.assertEqual(baseline.read_bytes(), recorded)

    def test_snapshot_cli_checks_checkout_without_tools_or_refreshing(self):
        baseline = self.root / "factory/external-files.json"
        cargo = self.root / "Cargo.toml"
        recorded, original = baseline.read_bytes(), cargo.read_bytes()
        for case, expected in (("matching", 0), ("changed-input", 1), ("missing-baseline", 1)):
            with self.subTest(case=case):
                baseline.write_bytes(recorded)
                cargo.write_bytes(original)
                if case == "changed-input":
                    cargo.write_bytes(original + b'\n[dependencies]\nserde = "1"\n')
                elif case == "missing-baseline":
                    baseline.unlink()
                with patch.object(release, "run", side_effect=AssertionError("external command")), \
                        patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": "", "GITHUB_OUTPUT": ""}), \
                        patch("sys.stdout", new_callable=io.StringIO) as stdout, \
                        patch("sys.stderr", new_callable=io.StringIO) as stderr:
                    try:
                        result = release.main(["check-snapshot", "--root", str(self.root)])
                    except SystemExit as error:
                        result = error.code
                self.assertEqual(result, expected, stderr.getvalue())
                if expected == 0:
                    self.assertEqual(json.loads(stdout.getvalue())["snapshot"], "success")
                else:
                    self.assertIn("external-files.json", json.loads(stderr.getvalue())["error"])
                if case == "missing-baseline":
                    self.assertFalse(baseline.exists())
                else:
                    self.assertEqual(baseline.read_bytes(), recorded)

    @unittest.skipUnless(shutil.which("dist"), "qualified cargo-dist executable is unavailable")
    def test_real_pinned_generator_and_non_publishing_plan(self):
        expected = f"cargo-dist {release.DIST_VERSION}"
        if release.run(["dist", "--version"], self.root) != expected:
            self.skipTest(f"requires {expected} on PATH")
        before = (self.root / "dist-workspace.toml").read_bytes()
        release.run(["dist", "generate", "--mode", "ci"], self.root)
        self.record_external()
        result = release.check(self.root)
        self.assertEqual(result["generation"], "success")
        self.assertEqual(result["plan"], "success")
        self.assertEqual((self.root / "dist-workspace.toml").read_bytes(), before)
        workflow = self.root / release.DIST_WORKFLOW
        workflow.write_text(workflow.read_text() + "\n# Stale generated file.\n")
        with self.assertRaisesRegex(release.ReleaseError, "external-files.json"):
            release.check(self.root)

    @unittest.skipUnless(shutil.which("dist"), "qualified cargo-dist executable is unavailable")
    def test_real_pinned_homebrew_app_generator_with_optional_zigbuild(self):
        expected = f"cargo-dist {release.DIST_VERSION}"
        if release.run(["dist", "--version"], self.root) != expected:
            self.skipTest(f"requires {expected} on PATH")
        self.select_homebrew_app()
        path = self.root / "dist-workspace.toml"
        original = path.read_text()
        for zigbuild in (False, True):
            with self.subTest(zigbuild=zigbuild):
                settings = original
                if zigbuild:
                    settings = settings.replace(
                        "[dist]\n", '[dist]\nbuild-local-artifacts=false\n'
                        'local-artifacts-jobs=["./acme-release-build"]\n')
                    (self.root / ".github/workflows/acme-release-build.yml").write_text(
                        "name: Build\non:\n  workflow_call:\n")
                    factory = self.root / "factory/factory.toml"
                    factory.write_text(factory.read_text() + 'macos_builder="zigbuild"\n')
                path.write_text(settings)
                release.run(["dist", "generate", "--mode", "ci"], self.root)
                self.record_external()
                result = release.check(self.root)
                self.assertEqual(result["generation"], "success")
                self.assertEqual(result["plan"], "success")
                self.assertTrue(result["tap_selected"])
                generated = (self.root / release.DIST_WORKFLOW).read_text()
                self.assertIn("$/.github/workflows/acme-publish-homebrew.yml", generated)
                self.assertIn("$/.github/workflows/project-publisher.yml", generated)
                if zigbuild:
                    self.assertIn("$/.github/workflows/acme-release-build.yml", generated)
                self.assertEqual(path.read_text(), settings)

    def test_generation_check_is_pinned_non_publishing_and_actionable_when_stale(self):
        (self.root / release.DIST_WORKFLOW).write_text(
            "jobs:\n  plan:\n    steps:\n      - uses: actions/checkout@" + "a" * 40
            + " # ratchet:actions/checkout@v7\n")
        self.record_external()
        calls = []

        def command(args, root):
            calls.append(args)
            return "cargo-dist 0.34.0" if "--version" in args else (
                json.dumps({"dist_version": "0.34.0"}) if "plan" in args else "")

        self.assertEqual(release.check(self.root, command)["generation"], "success")
        self.assertEqual(calls[1], ["dist", "generate", "--mode", "ci", "--check"])
        self.assertIn("plan", calls[2])
        self.assertFalse(any("host" in args or "publish" in args for args in calls))
        with self.assertRaisesRegex(release.ReleaseError, "generate --mode ci.*review and commit"):
            release.check(self.root, lambda args, root: "cargo-dist 0.34.0" if "--version" in args
                          else release.require(False, "stale"))

    def test_custom_jobs_accept_only_their_own_self_repository_calls(self):
        path, original = self.root / "dist-workspace.toml", self.dist_config()
        generated = self.root / release.DIST_WORKFLOW

        def command(args, root):
            return "cargo-dist 0.34.0" if "--version" in args else (
                json.dumps({"dist_version": "0.34.0"}) if "plan" in args else "")

        for key in ("plan-jobs", "global-artifacts-jobs", "host-jobs", "publish-jobs", "post-announce-jobs"):
            with self.subTest(key=key):
                path.write_text(original.replace("installers=[]", f'installers=[]\n{key}=["./publish-tap"]'))
                generated.write_text("jobs:\n  custom:\n    uses: $/.github/workflows/publish-tap.yml\n")
                self.record_external()
                self.assertEqual(release.check(self.root, command)["plan"], "success")
                generated.write_text("jobs:\n  custom:\n    uses: $/.github/workflows/other.yml\n")
                self.record_external()
                with self.assertRaisesRegex(release.ReleaseError, "pins"):
                    release.check(self.root, command)

    def test_status_reports_custom_publish_jobs(self):
        path = self.root / "dist-workspace.toml"
        path.write_text(path.read_text().replace("installers=[]", 'installers=[]\npublish-jobs=["./publish-tap"]'))
        self.record_external()
        self.git("add", ".")
        self.git("commit", "--amend", "--quiet", "--no-edit")
        self.revision = self.git("rev-parse", "HEAD")
        self.pr["merge_commit_sha"] = self.origin["head_sha"] = self.observed["head_sha"] = self.revision
        self.refresh()
        self.publication()
        self.assertEqual(self.observe()["custom_publish_jobs"], {"publish-tap": "unknown"})
        self.api.collection("/actions/runs/100/attempts/1/jobs", [
            {"name": "custom-publish-tap / publish", "conclusion": "failure"}], "jobs")
        self.assertEqual(self.observe()["custom_publish_jobs"], {"publish-tap": "failure"})

    def test_selected_generated_actions_need_complete_sha_pin_coverage(self):
        (self.root / release.DIST_WORKFLOW).write_text("- uses: selected/custom-action@v1\n")
        self.record_external()
        with self.assertRaisesRegex(release.ReleaseError, "complete SHA"):
            release.check(self.root, lambda args, root: "cargo-dist 0.34.0")

    def test_read_only_api_rejects_all_writes_and_roles_do_not_publish(self):
        for role in ("read", "handoff", "report"):
            api = release.GitHub(REPOSITORY, role)
            for endpoint in ("/releases", "/git/tags", "/git/refs/heads/main"):
                with self.subTest(role=role, endpoint=endpoint):
                    with self.assertRaisesRegex(release.ReleaseError, "outside"):
                        api.request("POST", PREFIX + endpoint, {})

    def test_cli_help_has_no_custom_builder_or_publisher(self):
        result = subprocess.run(["python3", str(Path(release.__file__)), "--help"],
                                capture_output=True, text=True, check=True)
        self.assertIn("handoff", result.stdout)
        self.assertIn("status", result.stdout)
        self.assertNotIn("publish,", result.stdout)


if __name__ == "__main__":
    unittest.main()


def mach_o(*commands):
    """Return a 64-bit Mach-O header with the load commands."""
    data = b"".join(struct.pack("<2I", kind, 8 + len(body)) + body for kind, body in commands)
    return struct.pack("<8I", 0xFEEDFACF, 0, 0, 2, len(commands), len(data), 0, 0) + data


def build_version(major, minor, platform=1):
    return 0x32, struct.pack("<4I", platform, major << 16 | minor << 8, 0, 0)


def version_min(major, minor):
    return 0x24, struct.pack("<2I", major << 16 | minor << 8, 0)


MACH_O = mach_o((0x19, b"\x00" * 64), build_version(11, 0))


def zigbuild_plan():
    def archive(target):
        name = f"tool-{target}.tar.xz"
        return name, {"name": name, "kind": "executable-zip", "target_triples": [target],
                      "checksum": name + ".sha256",
                      "assets": [{"name": "LICENSE", "path": "LICENSE", "kind": "unknown"},
                                 {"name": "tool", "path": "tool", "kind": "executable"}]}
    artifacts = dict(archive(target) for target in release.TARGETS)
    include = [{"runner": "macos-15", "targets": ["aarch64-apple-darwin"]},
               {"runner": "ubuntu-22.04", "targets": ["x86_64-unknown-linux-gnu"]},
               {"runner": "macos-15-intel", "targets": ["x86_64-apple-darwin"]}]
    return {"announcement_tag": "v1.1.0", "artifacts": artifacts,
            "ci": {"github": {"artifacts_matrix": {"include": include}}}}


class ZigbuildTests(HandoffFixture):
    def test_factory_accepts_only_an_explicit_macos_builder(self):
        base = {"schema_version": 2, "version": "0.13.0",
                "modules": {"release": {"enabled": True, "implementation": "cargo_dist"}}}
        for builder in ("cargo-dist", "zigbuild"):
            config = copy.deepcopy(base)
            config["modules"]["release"]["cargo_dist"] = {"macos_builder": builder}
            release.active_settings({"acme": config})
        for options in ({}, {"macos_builder": "xcode"}, {"macos_builder": "zigbuild", "x": 1}):
            config = copy.deepcopy(base)
            config["modules"]["release"]["cargo_dist"] = options
            with self.subTest(options=options), self.assertRaises(release.ReleaseError):
                release.active_settings({"acme": config})

    def test_build_matrix_moves_macos_targets_to_zigbuild(self):
        plan = zigbuild_plan()
        native = plan["ci"]["github"]["artifacts_matrix"]["include"][1]
        native["install_dist"] = {"shell": "sh", "run": "curl https://example.com/dist.sh | sh"}
        windows = {"runner": "windows-2022", "targets": ["x86_64-pc-windows-msvc"],
                   "install_dist": {"shell": "pwsh", "run": "irm https://example.com/dist.ps1 | iex"}}
        plan["ci"]["github"]["artifacts_matrix"]["include"].append(windows)
        split = release.build_matrix(plan)
        self.assertEqual(split["macos"], ["aarch64-apple-darwin", "x86_64-apple-darwin"])
        self.assertEqual(split["native"]["include"], [native, windows])
        self.assertEqual(split["tag"], "v1.1.0")
        for tag in (None, "", "v1 $(id)"):
            with self.subTest(tag=tag), self.assertRaisesRegex(release.ReleaseError, "announcement tag"):
                release.build_matrix({**plan, "announcement_tag": tag})
        plan["ci"]["github"]["artifacts_matrix"]["include"][0]["targets"].append("x86_64-apple-darwin")
        with self.assertRaisesRegex(release.ReleaseError, "exactly one target"):
            release.build_matrix(plan)

    def test_package_writes_the_cargo_dist_archive_checksum_and_manifest(self):
        binaries = self.root / "bin"
        binaries.mkdir()
        (binaries / "tool").write_bytes(MACH_O)
        output = self.root / "distrib"
        with chdir(self.root):
            result = release.package_zigbuild(zigbuild_plan(), "aarch64-apple-darwin",
                                              "bin", "distrib")
        archive = output / "tool-aarch64-apple-darwin.tar.xz"
        self.assertEqual(result["sha256"], hashlib.sha256(archive.read_bytes()).hexdigest())
        self.assertEqual((output / "tool-aarch64-apple-darwin.tar.xz.sha256").read_text(),
                         f"{result['sha256']} *tool-aarch64-apple-darwin.tar.xz\n")
        with release.tarfile.open(archive) as tar:
            members = {member.name: member for member in tar.getmembers()}
            self.assertEqual(set(members), {"tool-aarch64-apple-darwin",
                                            "tool-aarch64-apple-darwin/LICENSE",
                                            "tool-aarch64-apple-darwin/tool"})
            self.assertEqual(members["tool-aarch64-apple-darwin/tool"].mode, 0o755)
            self.assertEqual(tar.extractfile("tool-aarch64-apple-darwin/tool").read(), MACH_O)
        manifest = json.loads((output / "aarch64-apple-darwin-dist-manifest.json").read_text())
        self.assertEqual(manifest["artifacts"]["tool-aarch64-apple-darwin.tar.xz"]["checksums"],
                         {"sha256": result["sha256"]})
        self.assertEqual(len(manifest["upload_files"]), 2)

    def test_package_rejects_non_macos_targets_and_binaries(self):
        binaries = self.root / "bin"
        binaries.mkdir()
        (binaries / "tool").write_bytes(b"\x7fELF" + b"\x00" * 60)
        with chdir(self.root):
            with self.assertRaisesRegex(release.ReleaseError, "Mach-O"):
                release.package_zigbuild(zigbuild_plan(), "x86_64-apple-darwin", "bin", "out")
            with self.assertRaisesRegex(release.ReleaseError, "unsupported zigbuild target"):
                release.package_zigbuild(zigbuild_plan(), "x86_64-unknown-linux-gnu", "bin", "out")

    def test_package_rejects_a_newer_or_unknown_minimum_macos_version(self):
        binaries = self.root / "bin"
        binaries.mkdir()
        arm, intel = "aarch64-apple-darwin", "x86_64-apple-darwin"
        cases = (
            (arm, mach_o(build_version(11, 0)), None),
            (intel, mach_o(build_version(10, 12)), None),
            (intel, mach_o(version_min(10, 12)), None),
            (arm, mach_o(build_version(15, 0)), "needs macOS 15.0.*allows 11.0"),
            (arm, mach_o(build_version(11, 1)), "needs macOS 11.1"),
            (intel, mach_o(version_min(10, 13)), "needs macOS 10.13.*allows 10.12"),
            (intel, mach_o(build_version(10, 12), build_version(15, 0)), "needs macOS 15.0"),
            (arm, mach_o(), "no minimum macOS version"),
            (arm, mach_o(build_version(11, 0, platform=2)), "no minimum macOS version"),
            (arm, mach_o(build_version(11, 0))[:-4], "invalid Mach-O load commands"),
            (arm, mach_o((0x32, b"")), "invalid Mach-O load commands"),
            (arm, struct.pack("<10I", 0xFEEDFACF, 0, 0, 2, 9, 8, 0, 0, 0x32, 0), "invalid Mach-O load commands"),
        )
        for target, data, message in cases:
            with self.subTest(target=target, message=message), chdir(self.root):
                (binaries / "tool").write_bytes(data)
                if message is None:
                    release.package_zigbuild(zigbuild_plan(), target, "bin", "out")
                else:
                    with self.assertRaisesRegex(release.ReleaseError, message):
                        release.package_zigbuild(zigbuild_plan(), target, "bin", "out")

    def test_build_workflow_sets_the_minimum_macos_versions_that_packaging_allows(self):
        assets = Path(release.__file__).parent
        for name in ("acme-release-build.yml", "acme-release-build.yml.tmpl"):
            text = (assets / name).read_text()
            for target, version in release.MACOS_MINIMUM.items():
                self.assertIn(f"matrix.target == '{target}' && '{version[0]}.{version[1]}'", text)
            self.assertIn("MACOSX_DEPLOYMENT_TARGET: ", text)

    def test_build_workflow_selects_one_installer_for_each_plan_shell(self):
        assets = Path(release.__file__).parent
        for name in ("acme-release-build.yml", "acme-release-build.yml.tmpl"):
            text = (assets / name).read_text()
            default = re.search(r"defaults:\n  run:\n    shell: (\w+)\n", text).group(1)
            self.assertEqual(default, "bash")
            steps = re.findall(r"      - name: Install dist[^\n]*\n((?:        [^\n]*\n)+)", text)
            self.assertEqual(len(steps), 2)
            for planned, expected in (("pwsh", "pwsh"), ("sh", "bash"), ("bash", "bash")):
                with self.subTest(name=name, planned=planned):
                    selected = []
                    for step in steps:
                        condition = re.search(r"if: matrix\.install_dist\.shell (==|!=) '([^']+)'", step)
                        self.assertIsNotNone(condition)
                        operator, value = condition.groups()
                        matches = planned == value if operator == "==" else planned != value
                        shell = re.search(r"shell: (\w+)\n", step)
                        self.assertIn("run: ${{ matrix.install_dist.run }}\n", step)
                        if matches:
                            selected.append(shell.group(1) if shell else default)
                    self.assertEqual(selected, [expected])

    def test_workflows_install_prebuilt_release_tools(self):
        assets = Path(release.__file__).parent
        for name in ("acme-release-build.yml", "acme-release-check.yml"):
            for suffix in ("", ".tmpl"):
                with self.subTest(name=name + suffix):
                    text = (assets / (name + suffix)).read_text()
                    self.assertNotIn("cargo +stable install", text)
                    self.assertNotIn("ziglang", text)
                    installed = re.findall(r"install_args: (.+)", text)
                    self.assertTrue(installed)
                    for tools in installed:
                        self.assertIn(f"mise exec {tools} -- ", text)

    def test_dist_hook_settings_require_the_owned_build_workflow(self):
        path = self.root / "dist-workspace.toml"
        hooked = path.read_text().replace(
            "installers=[]", 'installers=[]\nbuild-local-artifacts=false\n'
            'local-artifacts-jobs=["./acme-release-build"]')
        path.write_text(hooked)
        with self.assertRaisesRegex(release.ReleaseError, "acme-release-build.yml"):
            release.local_dist(self.root)
        (self.root / release.ZIGBUILD_WORKFLOW).write_text("name: Acme release build\n")
        self.assertTrue(release.local_dist(self.root)["zigbuild"])
        path.write_text(hooked.replace('"./acme-release-build"', '"./other"'))
        with self.assertRaisesRegex(release.ReleaseError, "macos_builder"):
            release.local_dist(self.root)
