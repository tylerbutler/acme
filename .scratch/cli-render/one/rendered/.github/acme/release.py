#!/usr/bin/env python3
"""Validate, build, and publish reviewed Rust releases without crate publication."""

import argparse
import base64
import hashlib
import io
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tomllib
import urllib.parse
import zipfile
from pathlib import Path, PurePosixPath


DIST_VERSION = "0.32.0"
TARGETS = {
    "x86_64-unknown-linux-gnu": "ubuntu-22.04",
    "aarch64-unknown-linux-gnu": "ubuntu-22.04-arm",
    "x86_64-apple-darwin": "macos-15-intel",
    "aarch64-apple-darwin": "macos-15",
    "x86_64-pc-windows-msvc": "windows-2022",
}
IDENTITY_START = "\n<!-- acme-release-identity\n"
IDENTITY_END = "\n-->"
SHA = re.compile(r"[0-9a-f]{40}")
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
NAME = re.compile(r"[A-Za-z0-9_-]+")


class ReleaseError(RuntimeError):
    pass


class APIError(ReleaseError):
    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


def require(condition, message):
    if not condition:
        raise ReleaseError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return urllib.parse.quote(str(value), safe="")


def stable(value):
    require(isinstance(value, str) and VERSION.fullmatch(value),
            f"unsupported stable version: {value!r}")
    return tuple(map(int, value.split(".")))


def safe_path(value):
    require(isinstance(value, str) and value and "\\" not in value
            and "\x00" not in value and ":" not in value,
            f"unsafe relative path: {value!r}")
    path = PurePosixPath(value)
    require(not path.is_absolute() and all(p not in ("", ".", "..") for p in value.split("/")),
            f"unsafe relative path: {value!r}")
    return path


def no_symlink_parents(path):
    current = Path(path).absolute()
    require(not any(p.is_symlink() for p in (current, *current.parents)),
            f"symlink path is not allowed: {path}")


def regular(root, name):
    path = Path(root)
    no_symlink_parents(path)
    for part in safe_path(name).parts:
        path /= part
        require(not path.is_symlink(), f"symlink is not allowed: {name}")
    require(path.is_file() and stat.S_ISREG(path.stat().st_mode),
            f"regular file required: {name}")
    return path


def run(args, cwd=None, binary=False):
    result = subprocess.run(args, cwd=cwd, capture_output=True, check=False)
    require(result.returncode == 0,
            f"command failed ({args[0]}): {result.stderr.decode(errors='replace').strip()}")
    return result.stdout if binary else result.stdout.decode("utf-8").strip()


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def write_json(path, value):
    path = Path(path)
    no_symlink_parents(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(json_bytes(value))


class GitHub:
    """Use the authenticated gh session for one explicit repository."""

    def __init__(self, repository):
        require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository),
                "repository must be OWNER/REPO")
        self.repository = repository
        self.prefix = "repos/" + repository

    def request(self, method, endpoint, data=None, raw=False):
        require(endpoint == self.prefix or endpoint.startswith(self.prefix + "/"),
                "API endpoint is outside the configured repository")
        if method != "GET":
            require(endpoint.startswith(self.prefix + "/git/")
                    or endpoint.startswith(self.prefix + "/releases"),
                    "write is outside release/tag endpoints")
        args = ["gh", "api", "--hostname", "github.com", "--method", method, endpoint]
        args += ["-H", "Accept: application/octet-stream" if raw
                 else "Accept: application/vnd.github+json",
                 "-H", "X-GitHub-Api-Version: 2022-11-28"]
        if data is not None:
            args += ["--input", "-"]
        result = subprocess.run(args, input=json_bytes(data) if data is not None else None,
                                capture_output=True, check=False)
        if result.returncode:
            text = result.stderr.decode(errors="replace")
            match = re.search(r"\(HTTP (\d+)\)", text)
            raise APIError(text.strip(), int(match[1]) if match else None)
        if raw:
            return result.stdout
        try:
            return json.loads(result.stdout) if result.stdout.strip() else None
        except ValueError as error:
            raise APIError("GitHub returned invalid JSON") from error

    def create_draft(self, candidate, body):
        args = ["gh", "release", "create", candidate["tag"], "--repo", self.repository,
                "--draft", "--verify-tag", "--title", candidate["tag"], "--notes-file", "-"]
        result = subprocess.run(args, input=body.encode(), capture_output=True)
        if result.returncode:
            raise APIError(result.stderr.decode(errors="replace").strip())

    def upload(self, candidate, path):
        result = subprocess.run(
            ["gh", "release", "upload", candidate["tag"], str(path),
             "--repo", self.repository], capture_output=True)
        if result.returncode:
            raise APIError(result.stderr.decode(errors="replace").strip())


def pages(api, endpoint, key=None):
    result = []
    for page in range(1, 10001):
        separator = "&" if "?" in endpoint else "?"
        data = api.request("GET", f"{endpoint}{separator}per_page=100&page={page}")
        values = data.get(key) if key else data
        require(isinstance(values, list), f"invalid paginated API collection: {endpoint}")
        result.extend(values)
        if len(values) < 100:
            return result
    raise ReleaseError("API pagination limit exceeded")


def optional(api, endpoint):
    try:
        return api.request("GET", endpoint)
    except APIError as error:
        if error.status == 404:
            return None
        raise


def git_file(root, revision, name):
    safe_path(name)
    require(SHA.fullmatch(revision), "a full immutable commit SHA is required")
    entry = run(["git", "ls-tree", "-z", revision, "--", name], root, True)
    require(entry and entry.split(b" ", 1)[0] in (b"100644", b"100755"),
            f"regular tracked file required at {revision}: {name}")
    return run(["git", "show", f"{revision}:{name}"], root, True)


def tree_file(root, revision, name):
    return tomllib.loads(git_file(root, revision, name).decode())


def tracked_files(root, revision):
    entries = run(["git", "ls-tree", "-rz", revision], root, True).split(b"\0")
    result = {}
    for entry in entries:
        if not entry:
            continue
        info, path = entry.split(b"\t", 1)
        result[path.decode()] = info.split(b" ", 1)[0].decode()
    return result


def cargo_config_inputs(root, revision, files):
    require(".cargo" not in files, "Cargo config requires a regular .cargo directory")
    legacy = ".cargo/config"
    require(not any(p == legacy or p.startswith(legacy + "/") for p in files),
            "legacy .cargo/config is unsupported")
    path = ".cargo/config.toml"
    if not any(p == path or p.startswith(path + "/") for p in files):
        return []
    try:
        config = tomllib.loads(git_file(root, revision, path).decode())
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise ReleaseError("invalid Cargo config: .cargo/config.toml") from error
    require(set(config) <= {"alias", "build", "net", "target"},
            "unsupported Cargo config table")
    aliases = config.get("alias", {})
    allowed = {"b": "build", "c": "check", "t": "test", "r": "run", "d": "doc"}
    require(isinstance(aliases, dict)
            and all(key in allowed and value == allowed[key] for key, value in aliases.items()),
            "unsupported Cargo config alias")
    build = config.get("build", {})
    require(isinstance(build, dict) and set(build) <= {"jobs"},
            "unsupported Cargo config build setting")
    if "jobs" in build:
        jobs = build["jobs"]
        require(type(jobs) is int and -(2 ** 63) <= jobs < 2 ** 63 and jobs != 0,
                "Cargo config build.jobs must be a nonzero integer")
    net = config.get("net", {})
    require(isinstance(net, dict) and set(net) <= {"retry"},
            "unsupported Cargo config net setting")
    if "retry" in net:
        retry = net["retry"]
        require(type(retry) is int and 0 <= retry < 2 ** 64,
                "Cargo config net.retry must be a nonnegative integer")
    targets = config.get("target", {})
    require(isinstance(targets, dict) and set(targets) <= {"x86_64-unknown-linux-gnu"}
            and all(value == {} for value in targets.values()),
            "unsupported Cargo config target setting")
    return [path]


def binary_entry(cargo, package, selected, files):
    discovered = {}
    if package.get("autobins", True):
        if "src/main.rs" in files:
            discovered[package["name"]] = "src/main.rs"
        for path, mode in sorted(files.items()):
            if not path.startswith("src/bin/"):
                continue
            require(mode in ("100644", "100755"), "symlink or non-regular binary target")
            parts = path.split("/")
            if len(parts) == 3 and parts[-1].endswith(".rs"):
                discovered[parts[-1][:-3]] = path
            elif len(parts) == 4 and parts[-1] == "main.rs":
                discovered[parts[-2]] = path
    for binary in cargo.get("bin", []):
        name = binary.get("name")
        require(isinstance(name, str) and NAME.fullmatch(name), "invalid Cargo binary name")
        if binary.get("required-features"):
            discovered.pop(name, None)
            continue
        discovered[name] = binary.get("path", discovered.get(
            name, "src/main.rs" if name == package["name"] else f"src/bin/{name}.rs"))
    require(selected in discovered, "selected Cargo binary is missing or requires custom features")
    path = discovered[selected]
    require(isinstance(path, str) and path.endswith(".rs") and path in files,
            "selected binary entry point must be a tracked Rust file")
    return path


def active_settings(document):
    config = document.get("acme", document)
    release = config.get("modules", {}).get("release", {})
    require(release.get("enabled") is True
            and release.get("implementation") == "cargo-dist",
            "current configuration does not select cargo-dist release execution")
    require(type(release.get("publication_enabled", False)) is bool,
            "release publication_enabled must be a boolean")
    selected_targets(release)
    label = release.get("release_label")
    require(isinstance(label, str) and label.strip() == label and label,
            "a literal release label is required")
    dist_config_mode = release.get("dist_config")
    require(dist_config_mode in ("generated", "existing"),
            "release dist_config must be generated or existing")
    if dist_config_mode == "generated":
        binary = release.get("binary")
        include = release.get("include")
        require(isinstance(binary, str) and NAME.fullmatch(binary),
                "generated dist_config requires a literal release binary name")
        require(isinstance(include, list) and include
                and all(isinstance(item, str) and item for item in include),
                "generated dist_config requires an explicit nonempty include list")
    else:
        require(release.get("binary") is None and not release.get("include"),
                "existing dist_config must not set binary or include")
    project = config.get("project", config)
    require(project.get("profile") == "cli" and project.get("languages") == ["rust"],
            "release execution requires one Rust CLI project")
    return config, label, release


def selected_targets(config):
    targets = config.get("targets", list(TARGETS))
    require(isinstance(targets, list) and targets
            and all(isinstance(target, str) and target in TARGETS for target in targets)
            and len(set(targets)) == len(targets),
            "release targets must be a nonempty unique subset of supported targets")
    return [target for target in TARGETS if target in targets]


def repository_name(config):
    repository = config.get("repository", {})
    if isinstance(repository, str):
        return repository
    owner, name = repository.get("owner"), repository.get("name")
    return f"{owner}/{name}" if owner and name else repository.get("full_name")


def verify_policy(api, repository, branch, head):
    prefix = "repos/" + repository
    rules = pages(api, prefix + "/rulesets?includes_parents=true")
    required = {}
    protected = False
    no_force_push = False
    no_delete = False
    bypass_actors_visibility = "verified_empty"
    policy = []
    for summary in rules:
        if summary.get("enforcement") != "active":
            continue
        detail = api.request("GET", prefix + "/rulesets/" + str(summary["id"]))
        require(detail.get("enforcement") == "active",
                "active ruleset visibility is unknown; owner policy qualification is required")
        require(detail.get("target") == "branch", "unsupported active ruleset target")
        conditions = detail.get("conditions", {}).get("ref_name", {})
        includes, excludes = conditions.get("include"), conditions.get("exclude")
        require(isinstance(includes, list) and isinstance(excludes, list),
                "ruleset branch visibility is unknown; owner policy qualification is required")
        ref = "refs/heads/" + branch
        require(all(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in includes + excludes),
                "unsupported branch ruleset pattern")
        if any(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in excludes):
            continue
        if not any(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in includes):
            continue
        bypass_actors = detail.get("bypass_actors")
        if bypass_actors is None:
            # GitHub omits bypass_actors for GITHUB_TOKEN; acme doctor enforces bypass policy with admin auth.
            bypass_actors_visibility = "unverified_by_github_token"
        else:
            require(isinstance(bypass_actors, list),
                    "ruleset bypass_actors must be a list when present")
            require(not bypass_actors, "branch ruleset bypass is unsupported")
        require(isinstance(detail.get("rules"), list),
                "ruleset rule visibility is unknown; owner policy qualification is required")
        policy.append(detail)
        kinds = {rule["type"]: rule.get("parameters", {}) for rule in detail["rules"]}
        no_force_push |= "non_fast_forward" in kinds
        no_delete |= "deletion" in kinds
        if "pull_request" in kinds:
            require(kinds["pull_request"].get("allowed_merge_methods") == ["squash"],
                    "PR policy must permit squash only")
            protected = True
        for check in kinds.get("required_status_checks", {}).get("required_status_checks", []):
            require(check.get("integration_id") == 15368 and check.get("context"),
                    "required checks must identify GitHub Actions application 15368")
            required[check["context"]] = check["integration_id"]
    require(protected and required and no_force_push and no_delete,
            "release execution requires fully visible active branch rulesets with PR-only protection, "
            "required checks, and no force/deletion bypass; classic protection is not probed with "
            "GITHUB_TOKEN; owner policy qualification is required before activation")
    runs = pages(api, prefix + "/commits/" + head + "/check-runs?filter=latest", "check_runs")
    observations = []
    for name, app in sorted(required.items()):
        matches = [item for item in runs if item.get("name") == name
                   and item.get("app", {}).get("id") == app
                   and item.get("app", {}).get("slug") == "github-actions"]
        require(len(matches) == 1 and matches[0].get("head_sha") == head
                and matches[0].get("status") == "completed"
                and matches[0].get("conclusion") == "success",
                f"required Actions check is not successful for reviewed head: {name}")
        observations.append({"name": name, "app_id": app, "head_sha": head,
                             "id": matches[0]["id"]})
    return {
        "sha256": digest(json_bytes(policy)),
        "checks": observations,
        "bypass_actors_visibility": bypass_actors_visibility,
    }


def peel_tag(api, repository, tag):
    prefix = "repos/" + repository
    ref = optional(api, prefix + "/git/ref/tags/" + encoded(tag))
    if ref is None:
        return None
    obj = ref["object"]
    seen = set()
    while obj.get("type") == "tag":
        require(obj["sha"] not in seen and len(seen) < 16, "cyclic annotated tag")
        seen.add(obj["sha"])
        obj = api.request("GET", prefix + "/git/tags/" + obj["sha"])["object"]
    require(obj.get("type") == "commit" and SHA.fullmatch(obj.get("sha", "")),
            "tag does not resolve to a commit")
    return obj["sha"]


def identity(body):
    require(isinstance(body, str) and body.count(IDENTITY_START) == 1
            and body.count(IDENTITY_END) == 1, "missing or duplicate release execution identity")
    raw = body.split(IDENTITY_START, 1)[1]
    record, ending = raw.split(IDENTITY_END, 1)
    require(not ending.strip(), "data follows release execution identity")
    try:
        result = json.loads(record)
    except ValueError as error:
        raise ReleaseError("invalid release execution identity") from error
    require(isinstance(result, dict), "invalid release execution identity")
    return result


def valid_release_state(release, tag):
    require(isinstance(release, dict) and type(release.get("draft")) is bool
            and release.get("prerelease") is False
            and type(release.get("id")) is int and release["id"] > 0
            and release.get("tag_name") == tag,
            "unknown or conflicting release draft/prerelease/id/tag state")


def find_release(api, repository, tag):
    releases = pages(api, "repos/" + repository + "/releases")
    require(all(isinstance(item, dict) and isinstance(item.get("tag_name"), str)
                and item["tag_name"] for item in releases), "invalid repository release collection")
    matches = [item for item in releases if item["tag_name"] == tag]
    require(len(matches) <= 1, "duplicate releases for the selected tag; owner recovery required")
    if not matches:
        return None
    valid_release_state(matches[0], tag)
    return matches[0]


def validate(api, root, repository, pr_number, config_path, run_id, gate):
    if gate != "true":
        return {"release": False, "published": False,
                "reason": "rendered publication_enabled is not true; execution is inactive"}
    require(re.fullmatch(r"[1-9][0-9]*", str(run_id)), "originating workflow run ID is required")
    config, label, release_cfg = active_settings(tomllib.loads(regular(root, config_path).read_text()))
    if release_cfg.get("publication_enabled", False) is not True:
        return {"release": False, "published": False, "reason": "publication_enabled is false; execution is inactive"}
    targets = selected_targets(release_cfg)
    require(repository_name(config) == repository, "configured repository does not match transport")
    prefix = "repos/" + repository
    repo = api.request("GET", prefix)
    require(repo.get("full_name") == repository and isinstance(repo.get("id"), int),
            "authenticated repository identity mismatch")
    branch = repo["default_branch"]
    current_ref = api.request("GET", prefix + "/git/ref/heads/" + encoded(branch))
    current_sha = current_ref.get("object", {}).get("sha", "")
    require(SHA.fullmatch(current_sha) and current_ref["object"].get("type") == "commit",
            "cannot resolve current authenticated default-branch configuration")
    current = api.request("GET", prefix + "/contents/"
                          + "/".join(encoded(p) for p in safe_path(config_path).parts)
                          + "?ref=" + current_sha)
    require(current.get("type") == "file" and current.get("encoding") == "base64",
            "current provider configuration must be a regular file")
    try:
        current_bytes = base64.b64decode("".join(current["content"].split()), validate=True)
        current_config, current_label, current_release = active_settings(
            tomllib.loads(current_bytes.decode()))
    except (ValueError, KeyError) as error:
        raise ReleaseError("invalid current default-branch provider configuration") from error
    require(repository_name(current_config) == repository and current_label == label
            and current_release.get("dist_config") == release_cfg.get("dist_config"),
            "current default-branch release provider/label differs")
    if current_release.get("publication_enabled", False) is not True:
        return {"release": False, "published": False,
                "reason": "current default-branch publication_enabled is false; execution is inactive"}
    require(selected_targets(current_release) == targets,
            "current default-branch release targets differ")
    require(os.environ.get("ACME_RELEASE_REPOSITORY", repository) == repository
            and os.environ.get("ACME_RELEASE_LABEL", label) == label,
            "rendered workflow repository/label differs from current provider")
    rendered_targets = os.environ.get("ACME_RELEASE_TARGETS")
    if rendered_targets is not None:
        require(selected_targets({"targets": json.loads(rendered_targets)}) == targets,
                "rendered workflow targets differ from current provider")
    pr = api.request("GET", prefix + "/pulls/" + str(pr_number))
    require(pr.get("number") == pr_number, "PR identity mismatch")
    if label not in [item.get("name") for item in pr.get("labels", [])]:
        return {"release": False, "reason": "PR does not carry the configured release label"}
    require(pr.get("merged") is True and pr.get("state") == "closed",
            "release candidate is not a merged PR")
    require(pr.get("base", {}).get("repo", {}).get("id") == repo["id"]
            and pr["base"]["ref"] == branch
            and pr.get("head", {}).get("repo", {}).get("id") == repo["id"],
            "release PR must use this repository and its protected default branch")
    require(pr.get("merged_by", {}).get("type") == "User"
            and isinstance(pr["merged_by"].get("id"), int),
            "release PR must be merged by a GitHub human account")
    require(repo.get("allow_squash_merge") is True and repo.get("allow_merge_commit") is False
            and repo.get("allow_rebase_merge") is False, "effective repository merge policy must be squash-only")
    revision, head = pr.get("merge_commit_sha", ""), pr.get("head", {}).get("sha", "")
    require(SHA.fullmatch(revision) and SHA.fullmatch(head), "invalid authenticated release revision")
    commit = api.request("GET", prefix + "/commits/" + revision)
    require(commit.get("sha") == revision and len(commit.get("parents", [])) == 1,
            "release revision must have exactly one parent")
    parent = commit["parents"][0]["sha"]
    require(SHA.fullmatch(parent), "invalid parent SHA")
    compare = api.request("GET", prefix + "/compare/" + revision + "..." + encoded(branch))
    require(compare.get("status") in ("ahead", "identical")
            and compare.get("merge_base_commit", {}).get("sha") == revision,
            "release revision is no longer reachable from the default branch")
    policy = verify_policy(api, repository, branch, head)
    authored, merged_label, authored_release = active_settings(tree_file(root, revision, config_path))
    if authored_release.get("publication_enabled", False) is not True:
        return {"release": False, "published": False,
                "reason": "approved merged publication_enabled is false; execution is inactive"}
    require(repository_name(authored) == repository and merged_label == label
            and authored_release.get("dist_config") == release_cfg.get("dist_config"),
            "merged release provider differs from current selection")
    require(selected_targets(authored_release) == targets,
            "merged release targets differ from current selection")
    dist_config_mode = authored_release["dist_config"]
    cargo_bytes = git_file(root, revision, "Cargo.toml")
    cargo = tomllib.loads(cargo_bytes.decode())
    require("workspace" not in cargo and "package" in cargo, "Cargo workspaces are unsupported")
    package = cargo["package"]
    require(NAME.fullmatch(package.get("name", "")), "unsupported root package name")
    require(cargo.get("profile", {}).get("dist", {}).get("inherits") == "release",
            "cargo-dist requires an authored dist profile that inherits release")
    version = package.get("version")
    version_tuple = stable(version)
    old = tree_file(root, parent, "Cargo.toml")["package"]["version"]
    require(version_tuple > stable(old), "root version must increase against the first parent")
    lock_bytes = git_file(root, revision, "Cargo.lock")
    lock = tomllib.loads(lock_bytes.decode())
    roots = [p for p in lock.get("package", []) if p.get("name") == package.get("name")
             and "source" not in p]
    require(len(roots) == 1 and roots[0].get("version") == version,
            "lockfile root package version does not agree")
    paths = ["Cargo.toml", "Cargo.lock", config_path, "rust-toolchain.toml",
             ".github/workflows/acme-release.yml", ".github/acme/release.py"]
    toolchain_doc = tree_file(root, revision, "rust-toolchain.toml")["toolchain"]
    toolchain = toolchain_doc.get("channel", "")
    require(re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?", toolchain),
            "a concrete approved Rust toolchain is required")
    dist_path = "dist-workspace.toml"
    package_dist = package.get("metadata", {}).get("dist", {})
    require(isinstance(package_dist, dict), "package.metadata.dist must be a table")
    if dist_config_mode == "generated":
        require(not package_dist, "generated dist_config forbids [package.metadata.dist] in Cargo.toml")
        dist_document = tree_file(root, revision, dist_path)
        dist = dist_document.get("dist")
        require(isinstance(dist, dict), "generated dist-workspace.toml requires a [dist] table")
        require("workspace" not in dist_document
                or dist_document["workspace"].get("members") == ["cargo:."],
                "unsupported cargo-dist workspace members")
        require(dist.get("auto-includes") is False,
                "generated dist-workspace.toml requires auto-includes = false")
        paths.append(dist_path)
    else:
        try:
            dist_document = tree_file(root, revision, dist_path)
            dist = dist_document["dist"]
            require("workspace" not in dist_document
                    or dist_document["workspace"].get("members") == ["cargo:."],
                    "unsupported cargo-dist workspace members")
            paths.append(dist_path)
        except ReleaseError:
            entry = run(["git", "ls-tree", revision, "--", dist_path], root)
            require(not entry, "invalid dist-workspace.toml")
            dist_path = "Cargo.toml"
            dist = package_dist
        if dist_path == "dist-workspace.toml":
            allowed = {"dist", "binaries", "include", "auto-includes", "features", "all-features",
                       "default-features", "unix-archive", "windows-archive"}
            require(set(package_dist) <= allowed, "unsupported package cargo-dist override")
            dist = {**dist, **package_dist}
    require(dist.get("cargo-dist-version") == DIST_VERSION, "cargo-dist must be pinned to 0.32.0")
    require(isinstance(dist.get("targets"), list)
            and set(dist["targets"]) == set(targets) and len(dist["targets"]) == len(targets),
            "cargo-dist targets differ from selected release targets")
    require(dist.get("unix-archive", ".tar.xz") == ".tar.xz"
            and dist.get("windows-archive", ".zip") == ".zip",
            "cargo-dist archive formats must be tar.xz and zip")
    require(not dist.get("features") and not dist.get("all-features", False)
            and dist.get("default-features", True), "custom Cargo features are unsupported")
    require(not dist.get("build-command") and not dist.get("build-setup")
            and not dist.get("extra-artifacts"), "custom cargo-dist build commands are unsupported")
    require(not dist.get("msvc-crt-static") is False,
            "unsupported cargo-dist MSVC runtime configuration")
    require(not dist.get("ssldotcom-windows-sign") and not dist.get("macos-sign"),
            "application signing is unsupported")
    selected = package_dist.get("binaries", dist.get("binaries"))
    require(package.get("publish") is not False or dist.get("dist") is True,
            "publish=false packages require cargo-dist dist = true")
    require(isinstance(selected, dict), "explicit per-target cargo-dist binary selections are required")
    if isinstance(selected, dict):
        require(set(selected) == set(targets)
                and all(isinstance(v, list) and len(v) == 1 for v in selected.values())
                and len({v[0] for v in selected.values()}) == 1,
                "select one identical binary explicitly for all selected targets")
        selected = next(iter(selected.values()))
    require(isinstance(selected, list) and len(selected) == 1 and NAME.fullmatch(selected[0]),
            "exactly one explicitly selected release binary is required")
    binary = selected[0]
    if dist_config_mode == "generated":
        require(binary == authored_release["binary"],
                "generated dist-workspace.toml binary differs from factory.toml")
        require(dist.get("include") == authored_release["include"],
                "generated dist-workspace.toml include differs from factory.toml")
    files = tracked_files(root, revision)
    paths.extend(cargo_config_inputs(root, revision, files))
    entry = binary_entry(cargo, package, binary, files)
    require(git_file(root, revision, entry).decode().strip(), "selected binary entry point is empty")
    paths.append(entry)
    includes = dist.get("include", [])
    require(isinstance(includes, list) and includes, "explicit reviewed license/include files are required")
    licenses = [p for p in files if "/" not in p and p.lower().startswith(("license", "copying"))]
    if package.get("license-file") is not None:
        licenses.append(package["license-file"])
    require(licenses and set(licenses) <= set(includes),
            "include every project license file and the explicit package license-file")
    require(len(set(PurePosixPath(p).name.lower() for p in includes)) == len(includes),
            "included files have colliding archive names")
    for path in includes:
        safe_path(path)
        lower = path.lower()
        basename = PurePosixPath(lower).name
        require(basename not in (binary.lower(), binary.lower() + ".exe")
                and not any(marker in lower for marker in ("secret", "credential", "token", "id_rsa", "id_ed25519"))
                and PurePosixPath(lower).suffix not in (".rs", ".pem", ".key", ".p12", ".pfx")
                and not lower.startswith(("src/", ".github/", "target/"))
                and not any(p.startswith(".") for p in PurePosixPath(path).parts)
                and git_file(root, revision, path),
                "unsafe, empty, source, executable-colliding, or private included file")
    paths.extend(includes)
    if dist.get("auto-includes", True):
        paths.extend(p for p in files if "/" not in p
                     and re.match(r"(?i)^(readme|license|copying|changelog|releases)([.-]|$)", p))
    changelog = dist.get("changelog", "CHANGELOG.md")
    paths.append(changelog)
    changelog_bytes = git_file(root, revision, changelog)
    previous_notes = git_file(root, parent, changelog)
    require(changelog_bytes != previous_notes, "release PR does not change the changelog")
    notes = changelog_entry(changelog_bytes.decode(), version)
    require(IDENTITY_START not in notes and IDENTITY_END not in notes,
            "release notes contain a reserved execution-identity delimiter")
    try:
        old_notes = changelog_entry(previous_notes.decode(), version)
    except ReleaseError:
        old_notes = None
    require(notes != old_notes, "release PR has a stale changelog entry")
    sources = {path: digest(git_file(root, revision, path)) for path in sorted(set(paths))}
    workflows = run(["git", "ls-tree", "-r", "--name-only", revision, "--", ".github/workflows"], root).splitlines()
    for path in workflows:
        if path == ".github/workflows/acme-release.yml" or not path.endswith((".yml", ".yaml")):
            continue
        text = git_file(root, revision, path).decode()
        require(not re.search(r"(?im)(release-plz|cargo[ -]dist.*(?:host|publish)|"
                              r"gh\s+release\s+(?:create|upload)|"
                              r"softprops/action-gh-release|ncipollo/release-action)", text),
                f"known overlapping publisher requires owner handoff: {path}")
    tag = "v" + version
    tag_target = peel_tag(api, repository, tag)
    require(tag_target in (None, revision), "existing release tag points to another revision")
    release = find_release(api, repository, tag)
    retry = release is not None
    if retry:
        valid_release_state(release, tag)
        ident = identity(release.get("body", ""))
        require(ident.get("repository_id") == repo["id"] and ident.get("pr") == pr_number
                and ident.get("revision") == revision and ident.get("version") == version
                and ident.get("tag") == tag and ident.get("sources") == sources,
                "existing release has a conflicting execution identity")
    tags = pages(api, prefix + "/tags")
    releases = pages(api, prefix + "/releases")
    for item in tags + releases:
        name = item.get("tag_name", item.get("name", ""))
        if isinstance(name, str) and name.startswith("v") and VERSION.fullmatch(name[1:]):
            require(stable(name[1:]) < version_tuple or (name == tag and tag_target == revision)
                    or (retry and release["draft"] is False and tag_target == revision),
                    f"release version is not newer than existing stable state: {name}")
    installers = dist.get("installers", [])
    require(isinstance(installers, list) and set(installers) <= {"shell", "powershell", "homebrew"},
            "unsupported cargo-dist installers")
    return {
        "format": 1, "release": True, "published": bool(release and release.get("draft") is False),
        "repository": repository, "repository_id": repo["id"],
        "pr": pr_number, "pr_url": pr["html_url"], "merger_id": pr["merged_by"]["id"],
        "revision": revision, "reviewed_head": head, "parent": parent,
        "default_branch": branch, "version": version, "tag": tag, "package": package["name"],
        "binary": binary, "config": config_path, "sources": sources, "notes": notes,
        "changelog": changelog, "dist_config": dist_path, "dist_config_mode": dist_config_mode,
        "toolchain": toolchain,
        "include": includes, "installers": installers, "source_tarball": dist.get("source-tarball", True),
        "attest": dist.get("github-attestations", False), "profile": "dist",
        "run_id": str(run_id), "policy": policy, "gate": gate,
        "current_policy_revision": current_sha,
        "publication_enabled": True, "targets": targets,
        "matrix": {"include": [{"target": t, "runner": TARGETS[t]} for t in targets]},
    }


def changelog_entry(text, version):
    headings = list(re.finditer(r"(?m)^##[ \t]+(.+?)\s*$", text))
    matches = []
    for index, heading in enumerate(headings):
        if re.search(r"(?<![A-Za-z0-9.])v?" + re.escape(version) + r"(?![A-Za-z0-9.+-])",
                     heading[1]):
            end = headings[index + 1].start() if index + 1 < len(headings) else len(text)
            body = text[heading.end():end].strip()
            require(body, "release changelog entry is empty")
            matches.append(body)
    require(len(matches) == 1, "missing or ambiguous version entry in changelog")
    return matches[0]


def validate_plan(candidate, manifest):
    targets = selected_targets(candidate)
    require(manifest.get("dist_version") == DIST_VERSION, "unexpected cargo-dist manifest version")
    require(manifest.get("announcement_tag") == candidate["tag"]
            and not manifest.get("announcement_is_prerelease"), "cargo-dist planned the wrong release")
    releases = manifest.get("releases", [])
    require(len(releases) == 1 and releases[0].get("app_name") == candidate["package"]
            and releases[0].get("app_version") == candidate["version"],
            "cargo-dist must plan exactly the selected package and version")
    hosting = releases[0].get("hosting", {})
    github = hosting.get("github", {})
    owner, repository = candidate["repository"].split("/", 1)
    require(not hosting.get("simple") and hosting.get("order") in (None, ["github"])
            and github.get("owner") == owner and github.get("repo") == repository
            and github.get("artifact_base_url") == "https://github.com"
            and github.get("artifact_download_path", "").rstrip("/")
            == f'/{candidate["repository"]}/releases/download/{candidate["tag"]}',
            "cargo-dist hosting/download URLs must use the configured repository and exact tag")
    notes = manifest.get("announcement_changelog")
    require(isinstance(notes, str) and notes.strip() == candidate["notes"].strip(),
            "cargo-dist planned notes differ from the reviewed changelog entry")
    require(manifest.get("github_attestations", False) == candidate["attest"],
            "cargo-dist attestation selection differs")
    artifacts = manifest.get("artifacts", {})
    require(isinstance(artifacts, dict) and artifacts, "cargo-dist plan has no artifacts")
    names = set()
    archives = {}
    found_installers = set()
    sources = []
    for key, artifact in artifacts.items():
        name = artifact.get("name")
        require(name == key and isinstance(name, str)
                and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", name)
                and safe_path(name).name == name and name not in names,
                "unsafe, missing, or duplicate planned artifact name")
        names.add(name)
        kind = artifact.get("kind")
        triples = artifact.get("target_triples", [])
        require(isinstance(triples, list) and all(target in targets for target in triples)
                and len(set(triples)) == len(triples), "invalid cargo-dist artifact targets")
        if kind == "executable-zip":
            require(len(triples) == 1 and triples[0] in targets and triples[0] not in archives,
                    "duplicate or missing archive target")
            target = triples[0]
            suffix = ".zip" if "windows" in target else ".tar.xz"
            require(name == f'{candidate["package"]}-{target}{suffix}',
                    "archive does not use cargo-dist standard package-based name")
            executables = [a for a in artifact.get("assets", []) if a.get("kind") == "executable"]
            expected = candidate["binary"] + (".exe" if "windows" in target else "")
            require(len(executables) == 1
                    and executables[0].get("name") in (candidate["binary"], expected)
                    and executables[0].get("path") == expected,
                    "cargo-dist planned an unselected release binary")
            require(artifact.get("checksum") in artifacts
                    and artifacts[artifact["checksum"]].get("kind") == "checksum"
                    and artifact["checksum"].endswith(".sha256"),
                    "each binary archive needs cargo-dist SHA-256 checksums")
            archives[target] = name
        elif kind == "installer":
            installer = ("shell" if name.endswith("-installer.sh") else
                         "powershell" if name.endswith("-installer.ps1") else
                         "homebrew" if name.endswith(".rb") else None)
            require(installer in candidate["installers"] and installer not in found_installers,
                    "unexpected or duplicate installer")
            found_installers.add(installer)
        elif kind == "source-tarball":
            require(candidate["source_tarball"] and name == "source.tar.gz",
                    "unexpected cargo-dist source archive")
            require(artifact.get("checksum") == "source.tar.gz.sha256"
                    and artifacts.get("source.tar.gz.sha256", {}).get("kind") == "checksum",
                    "source archive needs cargo-dist SHA-256 checksum")
            sources.append(name)
        else:
            require(kind in ("checksum", "unified-checksum")
                    and (name.endswith(".sha256") or name == "sha256.sum"),
                    f"unsupported planned download: {name} ({kind})")
    require(set(archives) == set(targets), "cargo-dist plan is missing selected targets")
    require(found_installers == set(candidate["installers"]), "cargo-dist plan omits selected installers")
    require(len(sources) == int(candidate["source_tarball"]), "cargo-dist source archive selection differs")
    require(artifacts.get("sha256.sum", {}).get("kind") == "unified-checksum",
            "cargo-dist plan omits its unified SHA-256 checksum artifact")
    for name, artifact in artifacts.items():
        if artifact["kind"] == "checksum":
            subjects = [key for key, value in artifacts.items() if value.get("checksum") == name]
            require(len(subjects) == 1 and name == subjects[0] + ".sha256",
                    "unbound or renamed cargo-dist checksum artifact")
    referenced = releases[0].get("artifacts", [])
    require(isinstance(referenced, list) and set(referenced) == set(artifacts)
            and len(referenced) == len(artifacts),
            "cargo-dist release artifact inventory differs from plan")
    return {"archives": archives, "assets": artifacts, "notes": notes}


def archive_contents(data, name):
    files = {}
    seen = set()
    try:
        if name.endswith(".zip"):
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                entries = [(entry.filename, entry.is_dir(), stat.S_ISLNK(entry.external_attr >> 16),
                            lambda e=entry: archive.read(e)) for entry in archive.infolist()]
                for entry_name, directory, link, read in entries:
                    normalized = entry_name.rstrip("/") if directory else entry_name
                    safe_path(normalized)
                    require(normalized not in seen and not link, "duplicate or symlink archive entry")
                    seen.add(normalized)
                    if not directory:
                        files[normalized] = read()
        else:
            with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as archive:
                for entry in archive.getmembers():
                    normalized = entry.name.rstrip("/") if entry.isdir() else entry.name
                    safe_path(normalized)
                    require(normalized not in seen and (entry.isfile() or entry.isdir()),
                            "duplicate, symlink, or non-regular archive entry")
                    require(not entry.mode & 0o7000, "archive entry has special permission bits")
                    seen.add(normalized)
                    if entry.isfile():
                        files[normalized] = archive.extractfile(entry).read()
    except (tarfile.TarError, zipfile.BadZipFile, OSError) as error:
        raise ReleaseError(f"invalid archive: {name}") from error
    require(files, "archive contains no files")
    return files


def verify_archive(candidate, root, name, data, artifact):
    target = artifact["target_triples"][0]
    contents = archive_contents(data, name)
    prefix = "" if name.endswith(".zip") else name.removesuffix(".tar.xz") + "/"
    expected_binary = prefix + candidate["binary"] + (".exe" if "windows" in target else "")
    require(expected_binary in contents, "binary is missing from standard archive layout")
    if not name.endswith(".zip"):
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:xz") as archive:
            mode = archive.getmember(expected_binary).mode
            require(mode & 0o111 and not mode & 0o7000,
                    "archive binary must be executable without special permission bits")
    expected = {expected_binary}
    for path in candidate["include"]:
        entry = prefix + PurePosixPath(path).name
        require(entry in contents and digest(contents[entry]) == candidate["sources"][path],
                f"archive lacks exact reviewed include bytes: {path}")
        expected.add(entry)
    for asset in artifact.get("assets", []):
        require(asset.get("kind") in ("executable", "license", "readme", "changelog", "unknown"),
                "unsupported binary archive asset")
        path = asset.get("path") or asset.get("name")
        safe_path(path)
        entry = path if path.startswith(prefix) else prefix + path
        require(entry in contents, f"planned archive entry is missing: {entry}")
        expected.add(entry)
        if entry != expected_binary and entry not in {
                prefix + PurePosixPath(p).name for p in candidate["include"]}:
            matches = [p for p in candidate["sources"] if PurePosixPath(p).name == PurePosixPath(entry).name]
            require(len(matches) == 1 and digest(contents[entry]) == candidate["sources"][matches[0]],
                    "unreviewed or modified automatic archive include")
    require(set(contents) == expected, "binary archive contains unplanned files or source trees")
    return contents[expected_binary]


def verify_checkout(candidate, root):
    require(run(["git", "rev-parse", "HEAD"], root) == candidate["revision"],
            "build checkout must be exactly the authenticated release revision")
    for name in (".cargo/config", ".cargo/config.toml"):
        if name not in candidate["sources"]:
            path = Path(root) / name
            require(not path.exists() and not path.is_symlink(),
                    f"unreviewed Cargo config in build checkout: {name}")
    for name, expected in candidate["sources"].items():
        require(digest(regular(root, name).read_bytes()) == expected,
                f"checkout bytes differ from reviewed release inputs: {name}")
    require(not run(["git", "status", "--porcelain", "--untracked-files=no"], root),
            "release checkout has modified tracked files")


def build(candidate, root, target, output, command=run, inputs=None):
    require(candidate.get("release") is True and target in (*selected_targets(candidate), "global"),
            "invalid build target")
    verify_checkout(candidate, root)
    tool_version = command(["dist", "--version"], root)
    require(re.fullmatch(r"(?:cargo-dist|dist) 0\.32\.0", tool_version),
            "installed cargo-dist version must be 0.32.0")
    rust = command(["rustc", "-vV"], root)
    rust_release = re.search(r"(?m)^release: ([0-9.]+)$", rust)
    rust_host = re.search(r"(?m)^host: (.+)$", rust)
    require(rust_release and (rust_release[1] == candidate["toolchain"]
                             or ("." in candidate["toolchain"]
                                 and candidate["toolchain"].count(".") == 1
                                 and rust_release[1].startswith(candidate["toolchain"] + "."))),
            "resolved Rust version differs from the approved toolchain")
    require(target == "global" or (rust_host and rust_host[1] == target),
            "cross compilation is unsupported; build on the native target")
    existing_tag = command(["git", "tag", "--list", candidate["tag"]], root)
    if existing_tag:
        require(command(["git", "rev-parse", candidate["tag"] + "^{}"], root) == candidate["revision"],
                "local release tag points elsewhere")
    else:
        command(["git", "tag", candidate["tag"], candidate["revision"]], root)
    command(["cargo", "metadata", "--locked", "--format-version=1"], root)
    command(["cargo", "fetch", "--locked"], root)
    require(digest(regular(root, "Cargo.lock").read_bytes()) == candidate["sources"]["Cargo.lock"],
            "locked Cargo input changed before packaging")
    if target == "global":
        require(inputs is not None, "global build requires captured native inputs")
        stage_native_inputs(candidate, root, inputs)
    else:
        distribution = Path(root) / "target/distrib"
        no_symlink_parents(distribution)
        require(not distribution.exists() or not any(distribution.iterdir()),
                "native build requires an empty cargo-dist capture directory")
    before_lock = regular(root, "Cargo.lock").read_bytes()
    lock_path = regular(root, "Cargo.lock")
    lock_mode = lock_path.stat().st_mode
    lock_path.chmod(lock_mode & ~0o222)
    try:
        args = ["dist", "plan", "--tag", candidate["tag"], "--output-format=json",
                "--no-local-paths", "--allow-dirty"]
        plan_bytes = command(args, root, True)
        require(regular(root, "Cargo.lock").read_bytes() == before_lock,
                "cargo-dist plan changed locked dependency resolution")
        plan = json.loads(plan_bytes)
        inventory = validate_plan(candidate, plan)
        args = ["dist", "build", "--tag", candidate["tag"],
                "--artifacts=" + ("global" if target == "global" else "local"),
                "--output-format=json", "--no-local-paths", "--allow-dirty"]
        if target != "global":
            args += ["--target", target]
        manifest_bytes = command(args, root, True)
    finally:
        lock_path.chmod(lock_mode)
    require(regular(root, "Cargo.lock").read_bytes() == before_lock,
            "cargo-dist changed locked dependency resolution")
    manifest = json.loads(manifest_bytes)
    require(manifest.get("dist_version") == DIST_VERSION
            and manifest.get("announcement_tag") == candidate["tag"],
            "build manifest version/tag mismatch")
    output = Path(output)
    no_symlink_parents(output)
    require(not output.exists() or (output.is_dir() and not output.is_symlink()
                                   and not any(output.iterdir())), "build output must be new or empty")
    output.mkdir(parents=True, exist_ok=True)
    (output / "plan.json").write_bytes(plan_bytes)
    (output / "build-manifest.json").write_bytes(manifest_bytes)
    selected = {}
    for name, artifact in inventory["assets"].items():
        local_owner = next((t for t, archive_name in inventory["archives"].items()
                            if name in (archive_name, inventory["assets"][archive_name].get("checksum"))), None)
        wanted = local_owner == target if local_owner else target == "global"
        if not wanted:
            continue
        built = manifest.get("artifacts", {}).get(name, {})
        path = Path(built.get("path") or str(Path("target/distrib") / name))
        if not path.is_absolute():
            path = Path(root) / path
        require(path.resolve().parent == (Path(root) / "target/distrib").resolve(),
                "cargo-dist output path is outside target/distrib")
        file = regular(path.parent, path.name)
        data = file.read_bytes()
        if artifact["kind"] == "executable-zip":
            verify_archive(candidate, root, name, data, artifact)
        (output / name).write_bytes(data)
        selected[name] = {"size": len(data), "sha256": digest(data)}
    smoke = None
    if target != "global":
        archive_name = inventory["archives"][target]
        require(archive_name in selected, "native build produced no selected archive")
        executable = verify_archive(candidate, root, archive_name,
                                    (output / archive_name).read_bytes(), inventory["assets"][archive_name])
        smoke_path = output / (".smoke-" + candidate["binary"] + (".exe" if "windows" in target else ""))
        smoke_path.write_bytes(executable)
        smoke_path.chmod(0o700)
        try:
            observed = command([str(smoke_path.resolve()), "--version"], root)
        finally:
            smoke_path.unlink()
        require(re.search(r"(?<![A-Za-z0-9.])" + re.escape(candidate["version"])
                          + r"(?![A-Za-z0-9.+-])", observed), "native --version smoke check failed")
        smoke = {"success": True, "output": observed, "version": candidate["version"]}
    metadata = {
        "format": 1, "target": target, "repository": candidate["repository"],
        "revision": candidate["revision"], "run_id": candidate["run_id"],
        "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT", "1"),
        "run_url": f'https://github.com/{candidate["repository"]}/actions/runs/{candidate["run_id"]}',
        "attempt_url": f'https://github.com/{candidate["repository"]}/actions/runs/{candidate["run_id"]}'
                       + "/attempts/" + os.environ.get("GITHUB_RUN_ATTEMPT", "1"),
        "assets": selected, "smoke": smoke, "local_tag": candidate["tag"],
        "plan_sha256": digest(plan_bytes), "manifest_sha256": digest(manifest_bytes),
        "rust": rust, "cargo_dist": tool_version, "cargo": command(["cargo", "--version"], root),
        "python": sys.version, "git": command(["git", "--version"], root),
        "profile": candidate["profile"],
        "runner": {"os": os.environ.get("RUNNER_OS", platform.system()),
                   "architecture": os.environ.get("RUNNER_ARCH", platform.machine()),
                   "image": os.environ.get("ImageOS", ""), "image_version": os.environ.get("ImageVersion", "")},
    }
    write_json(output / "build.json", metadata)
    return metadata


def select_artifacts(api, candidate, native_only=False):
    prefix = "repos/" + candidate["repository"]
    observed = api.request("GET", prefix + "/actions/runs/" + candidate["run_id"])
    require(observed.get("id") == int(candidate["run_id"])
            and observed.get("event") == "pull_request",
            "artifact workflow run does not match the authorized release event")
    require(observed.get("conclusion") not in ("cancelled", "failure", "timed_out", "action_required"),
            "workflow was cancelled or failed; no publication is verified")
    require(observed.get("head_sha") in (candidate["revision"], candidate["reviewed_head"]),
            "artifact workflow revision differs from release PR")
    targets = selected_targets(candidate)
    expected = {"release-" + t: t for t in (targets if native_only else (*targets, "global"))}
    all_artifacts = pages(api, prefix + "/actions/runs/" + candidate["run_id"] + "/artifacts", "artifacts")
    allowed = [*expected]
    if native_only:
        allowed.append("release-global")
    for artifact in all_artifacts:
        name = artifact.get("name", "")
        if name.startswith("release-") and not name.startswith(
                ("release-candidate-", "release-bundle-", "release-attestation-")):
            require(any(re.fullmatch(re.escape(prefix) + r"-[1-9][0-9]*", name)
                        for prefix in allowed), "unexpected captured build artifact: " + name)
    chosen = []
    retries = []
    for name, target in expected.items():
        matches = [a for a in all_artifacts
                   if re.fullmatch(re.escape(name) + r"-[1-9][0-9]*", a.get("name", ""))]
        attempts = [int(a["name"].rsplit("-", 1)[1]) for a in matches]
        require(matches and len(set(attempts)) == len(attempts),
                f"missing, expired, or ambiguous captured build artifact: {name}")
        item = min(matches, key=lambda a: int(a["name"].rsplit("-", 1)[1]))
        require(not item.get("expired"), f"first captured artifact expired; owner recovery required: {name}")
        require(isinstance(item.get("id"), int) and item.get("size_in_bytes", 0) > 0,
                "invalid Actions artifact metadata")
        workflow = item.get("workflow_run", {})
        require(workflow.get("id") == int(candidate["run_id"])
                and workflow.get("head_sha") in (candidate["revision"], candidate["reviewed_head"]),
                "artifact belongs to a different workflow run/revision")
        chosen.append({"id": item["id"], "name": item["name"], "target": target,
                       "size": item["size_in_bytes"], "digest": item.get("digest")})
        for later in matches:
            if later["id"] == item["id"]:
                continue
            require(not later.get("expired") and isinstance(later.get("id"), int)
                    and later.get("size_in_bytes", 0) > 0
                    and later.get("workflow_run", {}).get("id") == int(candidate["run_id"])
                    and later.get("workflow_run", {}).get("head_sha") in
                    (candidate["revision"], candidate["reviewed_head"]),
                    "later captured artifact cannot be verified against first bytes")
            retries.append({"id": later["id"], "name": later["name"], "target": target,
                            "size": later["size_in_bytes"], "digest": later.get("digest")})
    return {"run_id": candidate["run_id"], "artifacts": chosen, "retry_artifacts": retries,
            "artifact_ids": ",".join(str(a["id"]) for a in chosen + retries)}


def stage_native_inputs(candidate, root, inputs):
    selected = selected_targets(candidate)
    inputs = Path(inputs)
    folders = sorted(inputs.iterdir(), key=lambda p: int(p.name.rsplit("-", 1)[-1])
                     if p.name.rsplit("-", 1)[-1].isdigit() else 0)
    require(len(folders) >= len(selected), "global build requires all selected native captures")
    targets = set()
    first_records = {}
    destination = Path(root) / "target/distrib"
    no_symlink_parents(destination)
    require(not destination.exists() or not any(destination.iterdir()),
            "global build requires an empty cargo-dist capture directory")
    destination.mkdir(parents=True, exist_ok=True)
    for folder in folders:
        require(folder.is_dir() and not folder.is_symlink(), "invalid native artifact directory")
        metadata = json.loads(regular(folder, "build.json").read_bytes())
        target = metadata.get("target")
        require(target in selected
                and metadata.get("revision") == candidate["revision"]
                and metadata.get("repository") == candidate["repository"]
                and metadata.get("run_id") == candidate["run_id"]
                and folder.name == f'release-{target}-{metadata.get("run_attempt")}',
                "global input target/run metadata mismatch")
        require(metadata.get("smoke", {}).get("success") is True
                and metadata["smoke"].get("version") == candidate["version"],
                "global input lacks native smoke evidence")
        repeated = target in targets
        targets.add(target)
        plan_bytes = regular(folder, "plan.json").read_bytes()
        require(digest(plan_bytes) == metadata.get("plan_sha256"), "native input plan hash mismatch")
        inventory = validate_plan(candidate, json.loads(plan_bytes))
        manifest_bytes = regular(folder, "build-manifest.json").read_bytes()
        require(digest(manifest_bytes) == metadata.get("manifest_sha256"),
                "native input build manifest hash mismatch")
        manifest = json.loads(manifest_bytes)
        require(manifest.get("dist_version") == DIST_VERSION
                and manifest.get("announcement_tag") == candidate["tag"],
                "native build manifest version/tag mismatch")
        archive_name = inventory["archives"][target]
        expected = {archive_name, inventory["assets"][archive_name]["checksum"]}
        require(set(metadata["assets"]) == expected, "native capture contains unplanned files")
        require(not repeated or metadata["assets"] == first_records[target],
                "rerun rebuilt different native bytes; owner recovery required")
        first_records[target] = metadata["assets"]
        require(manifest.get("artifacts", {}).get(archive_name, {}).get("checksums", {}).get("sha256")
                == metadata["assets"][archive_name]["sha256"], "native manifest archive digest mismatch")
        files = {}
        for name in sorted(expected):
            source = regular(folder, name)
            require(file_record(source) == metadata["assets"][name], "native capture bytes differ")
            files[name] = source.read_bytes()
            if name == archive_name:
                verify_archive(candidate, root, name, files[name], inventory["assets"][name])
            output = destination / name
            if not repeated:
                require(not output.exists() and not output.is_symlink(), "global output already has native files")
                output.write_bytes(files[name])
        verify_checksums(files, {"assets": {name: inventory["assets"][name] for name in expected}})
        if not repeated:
            (destination / f"{target}-dist-manifest.json").write_bytes(manifest_bytes)
    require(targets == set(selected), "global input matrix is incomplete")


def file_record(path):
    data = path.read_bytes()
    return {"size": len(data), "sha256": digest(data)}


def verify_checksums(files, inventory):
    for name, artifact in inventory["assets"].items():
        if artifact["kind"] not in ("checksum", "unified-checksum"):
            continue
        try:
            lines = files[name].decode("ascii").strip().splitlines()
        except (UnicodeError, KeyError) as error:
            raise ReleaseError("missing or invalid cargo-dist checksum file") from error
        require(lines, "empty cargo-dist checksum file")
        observed = set()
        for line in lines:
            match = re.fullmatch(r"([0-9a-f]{64}) [ *](.+)", line)
            require(match is not None, "invalid cargo-dist SHA-256 checksum line")
            value, subject = match.groups()
            require(safe_path(subject).name == subject and subject in files
                    and subject not in observed and digest(files[subject]) == value,
                    f"cargo-dist checksum does not match captured bytes: {subject}")
            observed.add(subject)
        if artifact["kind"] == "checksum":
            subjects = [key for key, value in inventory["assets"].items()
                        if value.get("checksum") == name]
            require(len(subjects) == 1 and observed == set(subjects),
                    "checksum does not bind exactly its planned artifact")
        else:
            required = {key for key, value in inventory["assets"].items() if value.get("checksum")}
            require(required == observed, "cargo-dist unified checksum inventory differs from planned subjects")


def verify_manifest_digests(manifest, files):
    for name, artifact in manifest["artifacts"].items():
        if artifact.get("checksum"):
            require(name in files and artifact.get("checksums", {}).get("sha256") == digest(files[name]),
                    "final cargo-dist manifest digest differs from captured artifact bytes")


def collect(candidate, root, inputs, artifact_metadata, output):
    require(artifact_metadata.get("run_id") == candidate["run_id"],
            "captured artifact metadata belongs to a different run")
    artifacts = artifact_metadata.get("artifacts", [])
    targets = {*selected_targets(candidate), "global"}
    require(len(artifacts) == len(targets) and {a["target"] for a in artifacts} == targets
            and len({a["id"] for a in artifacts}) == len(targets),
            "capture all selected native artifacts and the global artifact by exact ID")
    files = {}
    builds = []
    inventory = None
    common_plan = None
    final_manifest = None
    inputs = Path(inputs)
    captured = artifacts + artifact_metadata.get("retry_artifacts", [])
    require(all(a.get("target") in targets for a in captured)
            and len({a["id"] for a in captured}) == len(captured)
            and len({a["name"] for a in captured}) == len(captured),
            "conflicting or unselected captured artifact")
    require({p.name for p in inputs.iterdir()} == {a["name"] for a in captured},
            "captured input contains unexpected or missing artifacts")
    for artifact in artifacts:
        folder = inputs / safe_path(artifact["name"])
        metadata = json.loads(regular(folder, "build.json").read_bytes())
        require(metadata.get("target") == artifact["target"]
                and metadata.get("repository") == candidate["repository"]
                and metadata.get("revision") == candidate["revision"]
                and metadata.get("run_id") == candidate["run_id"],
                "captured build target/run/revision metadata mismatch")
        require(artifact["name"] == f'release-{artifact["target"]}-{metadata.get("run_attempt")}',
                "captured build attempt metadata mismatch")
        plan_bytes = regular(folder, "plan.json").read_bytes()
        manifest_bytes = regular(folder, "build-manifest.json").read_bytes()
        require(digest(plan_bytes) == metadata.get("plan_sha256")
                and digest(manifest_bytes) == metadata.get("manifest_sha256"),
                "captured plan/build manifest hash mismatch")
        plan = json.loads(plan_bytes)
        current = validate_plan(candidate, plan)
        normalized = {name: {k: v for k, v in data.items() if k not in ("path", "checksums")}
                      for name, data in current["assets"].items()}
        require(common_plan in (None, normalized), "matrix build plans differ")
        common_plan, inventory = normalized, current
        build_manifest = json.loads(manifest_bytes)
        require(build_manifest.get("dist_version") == DIST_VERSION
                and build_manifest.get("announcement_tag") == candidate["tag"],
                "captured build manifest version/tag mismatch")
        target = artifact["target"]
        if target != "global":
            smoke = metadata.get("smoke", {})
            require(smoke and smoke.get("success") is True
                    and smoke.get("version") == candidate["version"]
                    and re.search(r"(?<![A-Za-z0-9.])" + re.escape(candidate["version"])
                                  + r"(?![A-Za-z0-9.+-])", smoke.get("output", "")),
                    f"missing successful native version smoke check: {target}")
        else:
            final_manifest = manifest_bytes
        expected = set()
        for name, data in inventory["assets"].items():
            native = next((t for t, archive in inventory["archives"].items()
                           if name in (archive, inventory["assets"][archive].get("checksum"))), None)
            if native == target or (native is None and target == "global"):
                expected.add(name)
        require(set(metadata.get("assets", {})) == expected, "captured build asset inventory mismatch")
        require({p.name for p in folder.iterdir()} == expected | {"build.json", "plan.json", "build-manifest.json"},
                "captured artifact contains unexpected files")
        for name in sorted(expected):
            path = regular(folder, name)
            require(file_record(path) == metadata["assets"][name], "captured asset hash/size mismatch")
            require(name not in files, "duplicate captured distribution filename")
            data = path.read_bytes()
            info = inventory["assets"][name]
            if info["kind"] == "executable-zip":
                verify_archive(candidate, root, name, data, info)
            elif info["kind"] == "source-tarball":
                content = archive_contents(data, name)
                tracked = set(run(["git", "ls-tree", "-r", "--name-only", candidate["revision"]], root).splitlines())
                seen_sources = set()
                for entry in content:
                    parts = PurePosixPath(entry).parts
                    require(not any(p in (".git", ".env", "credentials", "credentials.toml",
                                          "secrets", "target", "node_modules", ".venv", "__pycache__")
                                    or p.startswith(".env.")
                                    for p in parts), "source archive contains forbidden private/intermediate files")
                    source = entry if entry in tracked else "/".join(parts[1:])
                    require(source in tracked and source not in seen_sources
                            and content[entry] == git_file(root, candidate["revision"], source),
                            "source archive includes untracked or modified source bytes")
                    seen_sources.add(source)
            files[name] = data
        builds.append({**metadata, "artifact": artifact})
    verify_checksums(files, inventory)
    for artifact in artifact_metadata.get("retry_artifacts", []):
        folder = inputs / safe_path(artifact["name"])
        later = json.loads(regular(folder, "build.json").read_bytes())
        first = next(b for b in builds if b["target"] == artifact["target"])
        require(later.get("repository") == candidate["repository"]
                and later.get("revision") == candidate["revision"]
                and later.get("run_id") == candidate["run_id"]
                and later.get("target") == artifact["target"]
                and artifact["name"] == f'release-{artifact["target"]}-{later.get("run_attempt")}'
                and later.get("assets") == first["assets"]
                and later.get("manifest_sha256") == first["manifest_sha256"],
                "rerun rebuilt different distribution bytes; owner recovery required")
        require(digest(regular(folder, "build-manifest.json").read_bytes())
                == later["manifest_sha256"], "rerun build manifest differs from capture")
        require({p.name for p in folder.iterdir()}
                == set(later["assets"]) | {"build.json", "plan.json", "build-manifest.json"},
                "rerun capture contains unexpected files")
        for name, record in later["assets"].items():
            require(file_record(regular(folder, name)) == record,
                    "rerun captured bytes differ from metadata")
    require(final_manifest is not None, "missing final global build manifest")
    verify_manifest_digests(json.loads(final_manifest), files)
    files["dist-manifest.json"] = final_manifest
    assets = {name: {"size": len(data), "sha256": digest(data)}
              for name, data in sorted(files.items())}
    evidence = {
        "format": 1,
        "repository": candidate["repository"], "repository_id": candidate["repository_id"],
        "pr": candidate["pr"], "pr_url": candidate["pr_url"], "merger_id": candidate["merger_id"],
        "reviewed_head": candidate["reviewed_head"], "revision": candidate["revision"],
        "version": candidate["version"], "tag": candidate["tag"],
        "sources": candidate["sources"], "notes_sha256": digest(inventory["notes"].encode()),
        "notes": inventory["notes"], "rust_toolchain": candidate["toolchain"],
        "cargo_dist_version": DIST_VERSION, "cargo_profile": candidate["profile"],
        "tools": {"python": sys.version, "git": run(["git", "--version"]),
                  "gh": run(["gh", "--version"])},
        "run_id": candidate["run_id"], "policy": candidate["policy"],
        "targets": selected_targets(candidate),
        "builds": sorted(builds, key=lambda x: x["target"]),
        "assets": assets, "attestations": {"required": candidate["attest"], "verified": False, "subjects": []},
        "homebrew": {"selected": "homebrew" in candidate["installers"],
                     "status": "separately-owned; not executed"},
        "assurance": "Byte identity and GitHub observations; not reproducibility or independent review.",
    }
    output = Path(output)
    no_symlink_parents(output)
    require(not output.exists() or (output.is_dir() and not output.is_symlink()
                                   and not any(output.iterdir())), "bundle output must be new or empty")
    (output / "files").mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (output / "files" / name).write_bytes(data)
    write_json(output / "evidence.json", evidence)
    return evidence


def verify_bundle(candidate, bundle):
    bundle = Path(bundle)
    evidence = json.loads(regular(bundle, "evidence.json").read_bytes())
    verify_evidence_identity(candidate, evidence)
    expected = evidence.get("assets", {})
    require(expected and "dist-manifest.json" in expected
            and "release-evidence.json" not in expected, "invalid publication evidence asset inventory")
    require({p.name for p in (bundle / "files").iterdir()} == set(expected),
            "bundle contains unexpected or missing release files")
    for name, record in expected.items():
        require(safe_path(name).name == name
                and file_record(regular(bundle / "files", name)) == record,
                "bundle asset differs from captured evidence")
    manifest = json.loads(regular(bundle / "files", "dist-manifest.json").read_bytes())
    inventory = validate_plan(candidate, manifest)
    require(set(expected) == set(inventory["assets"]) | {"dist-manifest.json"},
            "publication evidence differs from cargo-dist planned download set")
    verify_checksums({name: regular(bundle / "files", name).read_bytes() for name in expected}, inventory)
    verify_manifest_digests(manifest, {name: regular(bundle / "files", name).read_bytes() for name in expected})
    return evidence


def verify_evidence_identity(candidate, evidence):
    require(evidence.get("format") == 1, "unsupported publication evidence format")
    for name in ("repository", "repository_id", "pr", "pr_url", "merger_id", "reviewed_head",
                 "revision", "version", "tag", "sources", "run_id", "targets"):
        require(evidence.get(name) == candidate.get(name), f"publication evidence identity mismatch: {name}")
    require(evidence.get("notes_sha256") == digest(candidate["notes"].encode())
            and evidence.get("notes") == candidate["notes"], "publication evidence notes mismatch")


def attest_check(candidate, bundle, command=run):
    evidence = verify_bundle(candidate, bundle)
    require(candidate["attest"], "attestations are not selected")
    subjects = []
    for name, record in sorted(evidence["assets"].items()):
        args = ["gh", "attestation", "verify", str(regular(Path(bundle) / "files", name)),
                "--repo", candidate["repository"], "--format=json",
                "--signer-workflow", candidate["repository"] + "/.github/workflows/acme-release.yml",
                "--source-digest", candidate["revision"], "--deny-self-hosted-runners"]
        results = json.loads(command(args))
        require(isinstance(results, list) and results, "GitHub attestation verification returned no subjects")
        matching = []
        for result in results:
            verified = result.get("verificationResult", {})
            statement = verified.get("statement", {})
            certificate = verified.get("signature", {}).get("certificate", {})
            url = certificate.get("runInvocationURI", "")
            expected_url = f'https://github.com/{candidate["repository"]}/actions/runs/{candidate["run_id"]}'
            if not re.fullmatch(re.escape(expected_url) + r"/attempts/[1-9][0-9]*", url):
                continue
            workflow = f'https://github.com/{candidate["repository"]}/.github/workflows/acme-release.yml@'
            if (certificate.get("sourceRepositoryDigest") != candidate["revision"]
                    or certificate.get("sourceRepositoryURI") != "https://github.com/" + candidate["repository"]
                    or certificate.get("runnerEnvironment") != "github-hosted"
                    or not certificate.get("buildSignerURI", "").startswith(workflow)):
                continue
            if not any(s.get("digest", {}).get("sha256") == record["sha256"]
                       and PurePosixPath(s.get("name", "")).name == name
                       for s in statement.get("subject", [])):
                continue
            matching.append({"identity": certificate,
                             "invocation": url, "subject": name, "sha256": record["sha256"]})
        require(matching, f"attestation subject/revision/originating run mismatch: {name}")
        matching.sort(key=lambda result: (
            int(result["invocation"].rsplit("/", 1)[-1]), json.dumps(result, sort_keys=True)))
        subjects.append({"name": name, "sha256": record["sha256"], "verifications": matching[:1]})
    return {"required": True, "verified": True, "repository": candidate["repository"],
            "revision": candidate["revision"], "run_id": candidate["run_id"], "subjects": subjects}


def execution_identity(candidate, evidence_hash):
    return {key: candidate[key] for key in ("repository_id", "pr", "revision", "version", "tag",
                                            "sources", "run_id")} | {"evidence_sha256": evidence_hash}


def release_assets(api, candidate, release_id):
    assets = pages(api, f'repos/{candidate["repository"]}/releases/{release_id}/assets')
    names = [a.get("name") for a in assets]
    require(len(names) == len(set(names)) and all(isinstance(n, str) for n in names),
            "release has duplicate or invalid asset names; owner recovery required")
    require(all(a.get("state") == "uploaded" and isinstance(a.get("id"), int)
                and isinstance(a.get("size"), int) for a in assets),
            "release has incomplete uploads; owner recovery required")
    return {a["name"]: a for a in assets}


def download_asset(api, candidate, asset):
    data = api.request("GET", f'repos/{candidate["repository"]}/releases/assets/{asset["id"]}', raw=True)
    require(isinstance(data, bytes) and len(data) == asset["size"], "downloaded asset size mismatch")
    return data


def verified_remote(api, candidate, release, expected, expected_identity, complete=True):
    require(release.get("tag_name") == candidate["tag"]
            and release.get("prerelease") is False
            and identity(release.get("body", "")) == expected_identity,
            "release identity/tag changed during publication")
    require(release["body"].split(IDENTITY_START, 1)[0] == candidate["notes"],
            "release notes changed during publication")
    require(peel_tag(api, candidate["repository"], candidate["tag"]) == candidate["revision"],
            "release tag moved during publication")
    assets = release_assets(api, candidate, release["id"])
    require(set(assets) <= set(expected), "unexpected release assets; owner recovery required")
    if complete:
        require(set(assets) == set(expected), "published release has missing assets; no repair permitted")
    observations = []
    for name, asset in sorted(assets.items()):
        record = expected[name]
        require(asset["size"] == record["size"], f"uploaded asset size conflict: {name}")
        data = download_asset(api, candidate, asset)
        require(digest(data) == record["sha256"], f"uploaded asset hash conflict: {name}")
        url = f'https://github.com/{candidate["repository"]}/releases/download/{candidate["tag"]}/{name}'
        require(asset.get("browser_download_url", url) == url, "release asset download URL differs")
        observations.append({"id": asset["id"], "name": name, "url": url, **record})
    return observations


def publish(api, candidate, root, bundle, gate, attestations=None, command=run, revalidator=validate,
            read_only=False):
    writes = []
    summary = {"publication": "unverified", "completed_writes": writes,
               "repository": candidate["repository"], "revision": candidate["revision"],
               "tag": candidate["tag"], "run_id": candidate["run_id"]}
    try:
        summary["tools"] = {"python": sys.version, "git": command(["git", "--version"]),
                            "gh": command(["gh", "--version"])}
        fresh = revalidator(api, root, candidate["repository"], candidate["pr"],
                            candidate["config"], candidate["run_id"], gate)
        for key in ("release", "repository_id", "revision", "reviewed_head", "version", "tag",
                    "sources", "notes", "attest", "binary", "toolchain", "targets",
                    "publication_enabled"):
            require(fresh.get(key) == candidate.get(key), f"current candidate differs: {key}")
        require(fresh.get("policy", {}).get("sha256") == candidate["policy"].get("sha256"),
                "current candidate differs: policy")
        summary["current_policy_revision"] = fresh.get("current_policy_revision")
        summary["gate"] = gate
        prefix = "repos/" + candidate["repository"]
        existing = find_release(api, candidate["repository"], candidate["tag"])
        if existing:
            valid_release_state(existing, candidate["tag"])
        local = verify_bundle(candidate, bundle) if (Path(bundle) / "evidence.json").exists() else None
        remote_assets = release_assets(api, candidate, existing["id"]) if existing else {}
        persisted = remote_assets.get("release-evidence.json")
        remote_evidence_bytes = download_asset(api, candidate, persisted) if persisted else None
        expected_identity = identity(existing.get("body", "")) if existing else None
        if existing:
            require(expected_identity.get("run_id") == candidate["run_id"],
                    "existing release belongs to another originating run")
            require(existing.get("tag_name") == candidate["tag"] and not existing.get("prerelease"),
                    "existing release tag/prerelease conflict")
            summary.update({"release_id": existing["id"], "release_url": existing.get("html_url")})
        if remote_evidence_bytes is not None:
            require(digest(remote_evidence_bytes) == expected_identity.get("evidence_sha256"),
                    "persisted evidence hash differs from draft identity")
            evidence = json.loads(remote_evidence_bytes)
            verify_evidence_identity(candidate, evidence)
            if local:
                for key in ("assets", "builds", "notes_sha256", "cargo_profile", "cargo_dist_version"):
                    require(local.get(key) == evidence.get(key),
                            "rerun rebuilt different bytes/metadata; owner recovery required")
            require(not candidate["attest"] or evidence.get("attestations", {}).get("verified") is True,
                    "persisted evidence lacks selected attestation verification")
            evidence_bytes = remote_evidence_bytes
        else:
            require(local is not None, "captured artifacts are missing; owner recovery required")
            evidence = local
            if candidate["attest"]:
                require(attestations is not None, "selected attestations are missing")
                verified = attest_check(candidate, bundle, command)
                require(attestations.get("verified") is True
                        and attestations.get("revision") == candidate["revision"]
                        and attestations.get("run_id") == candidate["run_id"]
                        and {(s["name"], s["sha256"]) for s in attestations.get("subjects", [])}
                        == {(s["name"], s["sha256"]) for s in verified["subjects"]},
                        "captured attestation verification differs from current verified subjects")
                evidence = {**evidence, "attestations": attestations}
            evidence_bytes = json_bytes(evidence)
        evidence_hash = digest(evidence_bytes)
        calculated_identity = execution_identity(candidate, evidence_hash)
        require(expected_identity in (None, calculated_identity), "conflicting release execution identity")
        expected_identity = calculated_identity
        expected = {**evidence["assets"], "release-evidence.json": {
            "size": len(evidence_bytes), "sha256": evidence_hash}}
        if existing and existing.get("draft") is False:
            observations = verified_remote(api, candidate, existing, expected, expected_identity)
            if candidate["attest"]:
                if local is None:
                    bundle_path = Path(bundle)
                    no_symlink_parents(bundle_path)
                    require(not bundle_path.exists(), "no-write verification scratch path already exists")
                    (bundle_path / "files").mkdir(parents=True)
                    try:
                        for name in evidence["assets"]:
                            (bundle_path / "files" / safe_path(name)).write_bytes(
                                download_asset(api, candidate, remote_assets[name]))
                        write_json(bundle_path / "evidence.json", evidence)
                        summary["current_attestations"] = attest_check(candidate, bundle_path, command)
                    finally:
                        shutil.rmtree(bundle_path)
                else:
                    summary["current_attestations"] = attest_check(candidate, bundle, command)
            latest = optional(api, prefix + "/releases/latest")
            summary.update({"publication": "verified-existing", "no_write": True,
                            "assets": observations, "evidence_sha256": evidence_hash,
                            "latest": latest is not None and latest.get("id") == existing["id"]})
            return summary
        require(not read_only, "read-only retry requires a verified existing public release")
        require(local is not None, "partial draft needs original captured artifacts; owner recovery required")
        if candidate["attest"] and remote_evidence_bytes is not None:
            summary["current_attestations"] = attest_check(candidate, bundle, command)
        if remote_assets:
            require(persisted is not None, "draft has distribution files without fixed evidence")
        if existing:
            verified_remote(api, candidate, existing, expected, expected_identity, complete=False)
        require(gate == "true", "release gate is inactive")
        final_candidate = revalidator(api, root, candidate["repository"], candidate["pr"],
                                      candidate["config"], candidate["run_id"], gate)
        for key in ("release", "repository_id", "revision", "reviewed_head", "version", "tag",
                    "sources", "notes", "attest", "binary", "toolchain", "targets",
                    "publication_enabled"):
            require(final_candidate.get(key) == candidate.get(key),
                    f"candidate changed before the first publication write: {key}")
        require(final_candidate.get("policy", {}).get("sha256") == candidate["policy"].get("sha256"),
                "policy changed before the first publication write")
        summary["current_policy_revision"] = final_candidate.get("current_policy_revision")
        before_write = find_release(api, candidate["repository"], candidate["tag"])
        require((existing is None and before_write is None)
                or (existing is not None and before_write is not None
                    and before_write["id"] == existing["id"]
                    and before_write["body"] == existing["body"]
                    and before_write["draft"] is True),
                "release state changed before the first publication write")
        target = peel_tag(api, candidate["repository"], candidate["tag"])
        require(target in (None, candidate["revision"]), "existing tag conflict")
        if target is None:
            try:
                obj = api.request("POST", prefix + "/git/tags", {
                    "tag": candidate["tag"], "message": f'Release {candidate["tag"]}',
                    "object": candidate["revision"], "type": "commit"})
                require(obj and SHA.fullmatch(obj.get("sha", "")), "invalid annotated-tag response")
                writes.append({"step": "annotated-tag-object", "sha": obj["sha"]})
            except APIError as error:
                raise ReleaseError("annotated tag object response is unknown; do not repeat; owner recovery required") from error
            try:
                api.request("POST", prefix + "/git/refs",
                            {"ref": "refs/tags/" + candidate["tag"], "sha": obj["sha"]})
                writes.append({"step": "tag", "tag": candidate["tag"]})
            except APIError:
                if peel_tag(api, candidate["repository"], candidate["tag"]) != candidate["revision"]:
                    raise ReleaseError("tag write response is unknown; no repeat permitted")
                writes.append({"step": "tag", "tag": candidate["tag"], "reconciled": True})
            require(peel_tag(api, candidate["repository"], candidate["tag"]) == candidate["revision"],
                    "created tag could not be verified")
        if existing is None:
            body = candidate["notes"] + IDENTITY_START + json.dumps(
                expected_identity, sort_keys=True, separators=(",", ":")) + IDENTITY_END
            try:
                api.create_draft(candidate, body)
                writes.append({"step": "draft"})
            except APIError:
                observed = find_release(api, candidate["repository"], candidate["tag"])
                require(observed is not None and observed.get("draft") is True
                        and identity(observed.get("body", "")) == expected_identity,
                        "draft creation failed after tag; orphan tag retained; do not repeat unknown write")
                writes.append({"step": "draft", "reconciled": True})
            existing = find_release(api, candidate["repository"], candidate["tag"])
            valid_release_state(existing, candidate["tag"])
            require(existing.get("draft") is True and identity(existing.get("body", "")) == expected_identity,
                    "draft creation returned conflicting state")
        summary.update({"release_id": existing["id"], "release_url": existing.get("html_url")})
        evidence_path = Path(bundle) / "release-evidence.json"
        require(not evidence_path.is_symlink(), "unsafe evidence path")
        if evidence_path.exists():
            require(evidence_path.read_bytes() == evidence_bytes, "persisted local evidence bytes changed")
        else:
            evidence_path.write_bytes(evidence_bytes)
        upload_paths = {"release-evidence.json": evidence_path}
        upload_paths.update({name: regular(Path(bundle) / "files", name) for name in evidence["assets"]})
        for name in ["release-evidence.json", *sorted(evidence["assets"])]:
            current_assets = release_assets(api, candidate, existing["id"])
            require(set(current_assets) <= set(expected), "unexpected asset appeared during upload")
            if name in current_assets:
                data = download_asset(api, candidate, current_assets[name])
                require(len(data) == expected[name]["size"] and digest(data) == expected[name]["sha256"],
                        f"existing upload bytes conflict: {name}")
                continue
            path = upload_paths[name]
            require(file_record(path) == expected[name], "captured bytes changed before upload")
            try:
                api.upload(candidate, path)
                writes.append({"step": "upload", "name": name})
            except APIError:
                observed = release_assets(api, candidate, existing["id"]).get(name)
                require(observed is not None and digest(download_asset(api, candidate, observed))
                        == expected[name]["sha256"], f"upload response unknown for {name}; do not repeat")
                writes.append({"step": "upload", "name": name, "reconciled": True})
        current = find_release(api, candidate["repository"], candidate["tag"])
        require(current is not None, "release disappeared before publication")
        verified_remote(api, candidate, current, expected, expected_identity)
        require(current.get("draft") is True, "release became public outside this publication attempt")
        try:
            api.request("PATCH", prefix + "/releases/" + str(current["id"]),
                        {"draft": False, "make_latest": "true"})
            writes.append({"step": "publish"})
        except APIError:
            observed = find_release(api, candidate["repository"], candidate["tag"])
            require(observed is not None and observed.get("draft") is False,
                    "publication response unknown; public visibility unverified")
            writes.append({"step": "publish", "reconciled": True})
        final = find_release(api, candidate["repository"], candidate["tag"])
        require(final is not None and final.get("draft") is False, "release is not public after publication")
        observations = verified_remote(api, candidate, final, expected, expected_identity)
        latest = api.request("GET", prefix + "/releases/latest")
        require(latest.get("id") == final["id"], "new publication is not GitHub Latest")
        summary.update({"publication": "verified-new", "no_write": False, "latest": True,
                        "evidence_sha256": evidence_hash, "assets": observations,
                        "tag_commit": candidate["revision"],
                        "homebrew": {"status": "separately-owned; not executed",
                                     "version": candidate["version"], "release_url": final.get("html_url"),
                                     "assets": observations}})
        return summary
    except Exception as error:
        summary["error"] = str(error)
        raise ReleaseError(json.dumps(summary, sort_keys=True)) from error


def github_outputs(values):
    path = os.environ.get("GITHUB_OUTPUT")
    if path:
        with open(path, "a", encoding="utf-8") as output:
            for name in ("release", "published", "revision", "matrix", "toolchain", "attest", "artifact_ids"):
                if name in values:
                    value = values[name]
                    text = json.dumps(value, separators=(",", ":")) if not isinstance(value, str) else value
                    require("\n" not in text and "\r" not in text, "unsafe GitHub output")
                    output.write(f"{name}={text}\n")


def github_summary(value):
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as output:
            output.write("### Release execution observation\n\n```json\n")
            output.write(json.dumps(value, sort_keys=True, indent=2))
            output.write("\n```\n\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("validate", "build", "artifact-ids", "collect", "attest-check", "publish", "verify-published"):
        command = commands.add_parser(name)
        command.add_argument("--root", default=".")
        if name == "validate":
            command.add_argument("--repository", required=True)
            command.add_argument("--pr", type=int, required=True)
            command.add_argument("--config", required=True)
        else:
            command.add_argument("--candidate", required=True)
        if name in ("build", "collect", "attest-check", "publish"):
            command.add_argument("--input", required=name != "build")
        if name == "build":
            command.add_argument("--target", choices=[*TARGETS, "global"], required=True)
        if name == "artifact-ids":
            command.add_argument("--native-only", action="store_true")
        if name in ("validate", "build", "collect", "attest-check"):
            command.add_argument("--output", required=True)
        if name == "publish":
            command.add_argument("--attestations")
    args = parser.parse_args(argv)
    try:
        gate = os.environ.get("ACME_RELEASE_PUBLICATION_ENABLED", "true")
        if args.command == "validate":
            api = GitHub(args.repository)
            result = validate(api, args.root, args.repository, args.pr, args.config,
                              os.environ.get("GITHUB_RUN_ID", ""), gate)
            write_json(args.output, result)
            github_outputs(result)
        else:
            candidate_path = Path(args.candidate)
            candidate = json.loads(candidate_path.read_bytes())
            require(candidate.get("release") is True, "not a release candidate")
            require(candidate.get("run_id") == os.environ.get("GITHUB_RUN_ID"),
                    "candidate does not belong to this workflow run")
            if args.command == "build":
                require(gate == "true", "release gate is inactive")
                result = build(candidate, args.root, args.target, args.output, inputs=args.input)
            elif args.command == "artifact-ids":
                result = select_artifacts(GitHub(candidate["repository"]), candidate, args.native_only)
                write_json(candidate_path.parent / "artifacts.json", result)
                github_outputs(result)
            elif args.command == "collect":
                metadata = json.loads(regular(candidate_path.parent, "artifacts.json").read_bytes())
                result = collect(candidate, args.root, args.input, metadata, args.output)
            elif args.command == "attest-check":
                result = attest_check(candidate, args.input)
                write_json(args.output, result)
            elif args.command == "verify-published":
                result = publish(GitHub(candidate["repository"]), candidate, args.root,
                                 candidate_path.parent / ".no-build-artifacts", gate, read_only=True)
            else:
                attestations = None
                if candidate["attest"] and args.attestations and Path(args.attestations).is_file():
                    attestations = json.loads(Path(args.attestations).read_bytes())
                require(digest(Path(__file__).read_bytes()) == candidate["sources"][".github/acme/release.py"],
                        "publication helper bytes do not match the reviewed merged revision")
                result = publish(GitHub(candidate["repository"]), candidate, args.root, args.input,
                                 gate, attestations)
        print(json.dumps(result, sort_keys=True))
        if args.command in ("publish", "verify-published", "validate"):
            github_summary(result)
        return 0
    except (ReleaseError, KeyError, ValueError, OSError) as error:
        try:
            detail = json.loads(str(error))
        except ValueError:
            detail = {"error": str(error), "publication": "unverified"}
        print(json.dumps(detail, sort_keys=True), file=sys.stderr)
        github_summary(detail)
        return 1


if __name__ == "__main__":
    sys.exit(main())
