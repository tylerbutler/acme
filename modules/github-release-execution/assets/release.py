#!/usr/bin/env python3
"""Check cargo-dist setup, hand off approved merges, and observe releases."""

import argparse
import base64
import datetime
import hashlib
import io
import json
import lzma
import os
import re
import stat
import struct
import subprocess
import sys
import tarfile
import tomllib
import urllib.parse
import zipfile
from pathlib import Path, PurePosixPath


DIST_VERSION = "__ACME_DIST_VERSION__"
DIST_WORKFLOW = ".github/workflows/release.yml"
HANDOFF_WORKFLOW = ".github/workflows/acme-release.yml"
ZIGBUILD_JOB = "./acme-release-build"
ZIGBUILD_WORKFLOW = ".github/workflows/acme-release-build.yml"
HOMEBREW_JOB = "./acme-publish-homebrew"
HOMEBREW_WORKFLOW = ".github/workflows/acme-publish-homebrew.yml"
INTEGRATION_JOBS = ("release", "acme-release", "acme-release-check", "acme-release-build",
                    "acme-release-status", "acme-publish-homebrew")
CUSTOM_JOB_SETTINGS = ("plan-jobs", "global-artifacts-jobs", "host-jobs", "publish-jobs",
                       "post-announce-jobs")
# These are the Rust defaults, which native cargo-dist builds also use.
MACOS_MINIMUM = {"aarch64-apple-darwin": (11, 0), "x86_64-apple-darwin": (10, 12)}
MACOS_TARGETS = tuple(MACOS_MINIMUM)
TARGETS = (
    "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-pc-windows-msvc",
)
SHA = re.compile(r"[0-9a-f]{40}")
VERSION = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
ACME_VERSION = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)
CANDIDATE = re.compile(
    r"acme-release/pr-([1-9][0-9]*)/((?:[A-Za-z0-9_-]+-)?v[0-9]+\.[0-9]+\.[0-9]+)/"
    r"run-([1-9][0-9]*)-attempt-([1-9][0-9]*)")
REGENERATE = f"mise exec cargo-dist@{DIST_VERSION} -- dist generate --mode ci"
EXTERNAL_RECORD = "factory/external-files.json"
EXTERNAL_INPUTS = (
    ".cargo/config", ".cargo/config.toml", "Cargo.lock", "Cargo.toml",
    "dist-workspace.toml", "rust-toolchain.toml",
)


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
    require(isinstance(value, str) and value and "\\" not in value and ":" not in value
            and "\x00" not in value, f"unsafe relative path: {value!r}")
    path = PurePosixPath(value)
    require(not path.is_absolute() and all(p not in ("", ".", "..") for p in value.split("/")),
            f"unsafe relative path: {value!r}")
    return path


def regular(root, name):
    path = Path(root).absolute()
    require(not any(p.is_symlink() for p in (path, *path.parents)), "symlink root is not allowed")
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


def timestamp(value):
    require(isinstance(value, str), "GitHub timestamp is unavailable")
    try:
        parsed = datetime.datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError as error:
        raise ReleaseError("GitHub timestamp is invalid") from error
    return parsed.replace(tzinfo=datetime.timezone.utc).timestamp()


class GitHub:
    """Keep each token within its integration role."""

    def __init__(self, repository, role="read"):
        require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository),
                "repository must be OWNER/REPO")
        require(role in ("read", "handoff", "report"), "invalid API role")
        self.repository, self.role = repository, role
        self.prefix = "repos/" + repository

    def merge_policy(self):
        owner, name = self.repository.split("/")
        query = """
        query($owner: String!, $name: String!) {
          repository(owner: $owner, name: $name) {
            id: databaseId
            full_name: nameWithOwner
            allow_squash_merge: squashMergeAllowed
            allow_merge_commit: mergeCommitAllowed
            allow_rebase_merge: rebaseMergeAllowed
          }
        }
        """
        try:
            result = json.loads(run(["gh", "api", "--hostname", "github.com", "graphql",
                                     "-f", "query=" + query, "-f", "owner=" + owner,
                                     "-f", "name=" + name]))
        except (ReleaseError, ValueError, OSError) as error:
            raise APIError(f"repository merge policy unavailable via GraphQL: {error}") from error
        require(isinstance(result, dict) and not result.get("errors")
                and isinstance(result.get("data"), dict)
                and isinstance(result["data"].get("repository"), dict),
                "repository merge policy unavailable via GraphQL")
        return result["data"]["repository"]

    def request(self, method, endpoint, data=None, raw=False):
        require(endpoint == self.prefix or endpoint.startswith(self.prefix + "/"),
                "API endpoint is outside the configured repository")
        if method != "GET":
            handoff = self.role == "handoff" and method == "POST" and (
                endpoint == self.prefix + "/git/refs"
                or re.fullmatch(re.escape(self.prefix) + r"/actions/workflows/[1-9][0-9]*/dispatches",
                                endpoint))
            report = self.role == "report" and (
                method == "POST" and re.fullmatch(
                    re.escape(self.prefix) + r"/issues/[1-9][0-9]*/comments", endpoint)
                or method == "PATCH" and re.fullmatch(
                    re.escape(self.prefix) + r"/issues/comments/[1-9][0-9]*", endpoint))
            require(handoff or report, "write is outside this integration role")
        args = ["gh", "api", "--hostname", "github.com", "--method", method, endpoint,
                "-H", "Accept: application/octet-stream" if raw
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


def pages(api, endpoint, key=None):
    result = []
    for page in range(1, 10001):
        separator = "&" if "?" in endpoint else "?"
        data = api.request("GET", f"{endpoint}{separator}per_page=100&page={page}")
        values = data.get(key) if key and isinstance(data, dict) else data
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


def active_settings(document):
    config = document.get("acme")
    require(isinstance(config, dict), "acme must be a table")
    require(type(config.get("schema_version")) is int and config["schema_version"] == 2,
            "acme.schema_version must be 2; follow the manual migration guide")
    require(set(config) <= {"schema_version", "version", "repository", "modules",
                            "coordinator", "github", "settings"},
            "unknown acme settings; follow the schema-2 migration guide")
    pin = config.get("version")
    require(isinstance(pin, str) and ACME_VERSION.fullmatch(pin),
            "acme.version requires a concrete release pin")
    prerelease = pin.split("+", 1)[0].partition("-")[2]
    require(all(not part.isdigit() or len(part) == 1 or not part.startswith("0")
                for part in prerelease.split(".")),
            "acme.version requires a concrete SemVer release pin")
    modules = config.get("modules")
    require(isinstance(modules, dict), "acme.modules must be a table")
    release = modules.get("release")
    require(isinstance(release, dict), "acme.modules.release must be a table")
    require(release.get("enabled") is True and release.get("implementation") == "cargo_dist",
            "configuration does not select cargo-dist release integration")
    require(set(release) <= {"enabled", "implementation", "cargo_dist"},
            "acme.modules.release accepts only enabled, implementation and cargo_dist")
    if "cargo_dist" in release:
        options = release["cargo_dist"]
        require(isinstance(options, dict)
                and set(options) <= {"macos_builder", "homebrew_publisher",
                                     "app_id_secret", "app_private_key_secret"}
                and any(key in options for key in ("macos_builder", "homebrew_publisher")),
                "acme.modules.release.cargo_dist requires macos_builder or homebrew_publisher "
                "and accepts only their App secret-name settings")
        if "macos_builder" in options:
            require(options["macos_builder"] in ("cargo-dist", "zigbuild"),
                    "macos_builder requires cargo-dist or zigbuild")
        if "homebrew_publisher" in options:
            require(options["homebrew_publisher"] in ("cargo-dist", "github-app"),
                    "homebrew_publisher requires cargo-dist or github-app")
        if options.get("homebrew_publisher") == "github-app":
            for key in ("app_id_secret", "app_private_key_secret"):
                value = options.get(key)
                require(isinstance(value, str) and re.fullmatch(r"[A-Z][A-Z0-9_]*", value)
                        and not value.startswith("GITHUB_"),
                        f"github-app requires {key} to be a valid secret name, not a value")
        else:
            require(not any(key in options for key in ("app_id_secret", "app_private_key_secret")),
                    "Homebrew App secret names require homebrew_publisher = github-app")
    return config, "release", release


def repository_name(config):
    repository = config.get("repository", {})
    if isinstance(repository, str):
        return repository
    owner, name = repository.get("owner"), repository.get("name")
    return f"{owner}/{name}" if owner and name else repository.get("full_name")


def custom_job_names(dist, key, homebrew_app=False):
    jobs = dist.get(key, [])
    require(isinstance(jobs, list) and all(isinstance(job, str) for job in jobs),
            f"{key} must be an array of strings")
    names = [job[2:] for job in jobs if job.startswith("./")]
    require(all(re.fullmatch(r"[A-Za-z0-9_-]+", name)
                and (name not in INTEGRATION_JOBS
                     or homebrew_app and key == "publish-jobs" and name == "acme-publish-homebrew")
                for name in names),
            f"{key} custom jobs must be ./NAME and must not name an integration workflow")
    return names


def project_dist(read, exists):
    cargo = tomllib.loads(read("Cargo.toml").decode())
    require("workspace" not in cargo and "package" in cargo, "Cargo workspaces are unsupported")
    package = cargo["package"]
    library = (exists("src/lib.rs") and not exists("src/main.rs")
               and not exists("src/bin") and "bin" not in cargo)
    if library:
        require(read("src/lib.rs").strip(), "library entry point is empty")
        publication = package.get("publish", True)
        require(publication is True or isinstance(publication, list)
                and all(isinstance(item, str) for item in publication) and "crates-io" in publication,
                "library must permit crates.io publication")
    metadata = package.get("metadata", {}).get("dist", {})
    require(isinstance(metadata, dict), "Cargo.toml package.metadata.dist must be a table")
    source = "dist-workspace.toml"
    require(exists(source), "cargo-dist requires dist-workspace.toml; move workspace settings there")
    document = tomllib.loads(read(source).decode())
    require(document.get("workspace", {}).get("members", ["cargo:."]) == ["cargo:."],
            "dist-workspace.toml: only cargo:. workspace membership is supported")
    overrides = {"dist", "binaries", "include", "auto-includes", "features",
                 "all-features", "default-features", "unix-archive", "windows-archive"}
    require(set(metadata) <= overrides,
            "Cargo.toml: unsupported workspace cargo-dist override; move global settings to "
            "dist-workspace.toml")
    dist = {**document.get("dist", {}), **metadata}
    require(dist.get("cargo-dist-version") == DIST_VERSION,
            f"{source}: set cargo-dist-version = \"{DIST_VERSION}\"; install that version, then {REGENERATE}")
    targets = dist.get("targets")
    require(isinstance(targets, list) and targets and len(targets) == len(set(targets))
            and all(target in TARGETS for target in targets),
            f"{source}: select a nonempty subset of the five supported cargo-dist targets")
    require(dist.get("dispatch-releases") is True and not dist.get("release-branch")
            and not dist.get("tag-namespace")
            and dist.get("ci") in ("github", ["github"]),
            f"{source}: set ci = \"github\" and dispatch-releases = true; remove release-branch; "
            f"then {REGENERATE}")
    publisher = None
    if library:
        jobs = dist.get("publish-jobs")
        require(isinstance(jobs, list) and len(jobs) == 1 and isinstance(jobs[0], str)
                and re.fullmatch(r"\./[A-Za-z0-9_-]+", jobs[0]),
                "library requires one local publish-jobs entry ./NAME with no extension or path")
        slug = jobs[0][2:]
        require(slug not in INTEGRATION_JOBS,
                "library publisher conflicts with an integration workflow")
        publisher = f".github/workflows/{slug}.yml"
        require(read(publisher).strip(), "library publisher must be a nonempty regular file")
        require(dist.get("github-release") == "announce" and dist.get("pr-run-mode") == "skip"
                and not dist.get("installers") and "tap" not in dist,
                "library requires github-release = announce, pr-run-mode = skip, no installers or tap")
        require(not any(dist.get(key) for key in (
            "plan-jobs", "build-local-jobs", "build-global-jobs", "host-jobs", "post-announce-jobs")),
                "library supports only one custom publish job")
    else:
        require(dist.get("github-release", "auto") in ("auto", "host"),
                f"{source}: GitHub publication must create releases in host phase; set "
                f"github-release = \"host\", then {REGENERATE}")
    local, jobs = dist.get("build-local-artifacts", True), dist.get("local-artifacts-jobs", [])
    zigbuild = local is False and jobs == [ZIGBUILD_JOB]
    require(zigbuild or (local is True and jobs == []),
            f"{source}: set build-local-artifacts = false with local-artifacts-jobs = "
            f"[\"{ZIGBUILD_JOB}\"] only for macos_builder = \"zigbuild\"; otherwise remove both")
    require(not (zigbuild and library), "macos_builder = \"zigbuild\" requires a binary release")
    if zigbuild:
        require(read(ZIGBUILD_WORKFLOW).strip(), f"{ZIGBUILD_WORKFLOW} must be a nonempty regular file")
    require(dist.get("create-release", True) is True, "cargo-dist must create the GitHub Release")
    require(package.get("publish") is not False or dist.get("dist") is True,
            f"{source}: publish=false packages require dist = true; do not enable crate publication")
    require(cargo.get("profile", {}).get("dist", {}).get("inherits") == "release",
            'Cargo.toml: add [profile.dist] with inherits = "release"')
    installers, publishers = dist.get("installers", []), dist.get("publish-jobs", [])
    require(isinstance(installers, list) and isinstance(publishers, list),
            f"{source}: installers and publish-jobs must be arrays")
    homebrew_app = HOMEBREW_JOB in publishers
    if homebrew_app:
        require(not library and publishers.count(HOMEBREW_JOB) == 1 and "homebrew" not in publishers,
                "github-app Homebrew publication requires a binary release, exactly one "
                "./acme-publish-homebrew job and no built-in homebrew job")
        require(read(HOMEBREW_WORKFLOW).strip(),
                f"{HOMEBREW_WORKFLOW} must be a nonempty regular file")
    tap = "homebrew" in publishers or homebrew_app
    require(set(installers) <= {"shell", "powershell", "homebrew"}
            and not any(item in publishers for item in ("npm", "crates-io")),
            f"{source}: this integration supports shell, PowerShell and Homebrew, not registry publishers")
    if tap:
        require("homebrew" in installers
                and re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", dist.get("tap", ""))
                and all(part not in (".", "..") for part in dist["tap"].split("/")),
                f"{source}: Homebrew requires its installer, a publisher and tap = \"OWNER/REPO\"")
    actions = {"actions/checkout", "actions/upload-artifact", "actions/download-artifact"}
    if dist.get("cache-builds", True):
        actions.add("swatinem/rust-cache")
    if dist.get("github-attestations", False):
        actions.add("actions/attest")
    pins = dist.get("github-action-commits", {})
    require(isinstance(pins, dict) and all(
        isinstance(pins.get(action), str) and SHA.fullmatch(pins[action].split(" #", 1)[0])
        for action in actions),
            f"{source}: add full SHA github-action-commits pins for all selected Actions "
            f"({', '.join(sorted(actions))}), then {REGENERATE}")
    return {"source": source, "settings": dist, "package": package,
            "targets": targets, "tap_selected": tap, "library": library, "publisher": publisher,
            "zigbuild": zigbuild, "homebrew_app": homebrew_app,
            "custom_jobs": [] if library else [
                f".github/workflows/{name}.yml"
                for key in CUSTOM_JOB_SETTINGS for name in custom_job_names(dist, key, homebrew_app)],
            "custom_publish_jobs": [] if library else [
                name for name in custom_job_names(dist, "publish-jobs", homebrew_app)
                if name != "acme-publish-homebrew"]}


def release_tag(dist):
    version = dist["package"].get("version")
    stable(version)
    name = dist["package"].get("name")
    require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_-]+", name),
            "invalid package name")
    return (name + "-" if dist["library"] else "") + "v" + version


def generation_options(dist):
    return ["generate", "--mode", "ci"] + (["--tag", release_tag(dist)] if dist["library"] else [])


def library_plan(manifest, dist):
    require(manifest.get("dist_version") == DIST_VERSION
            and manifest.get("announcement_tag") == release_tag(dist)
            and manifest.get("announcement_is_prerelease") is False,
            "library plan version/tag differs from the intended release")
    releases = manifest.get("releases", [])
    require(len(releases) == 1 and releases[0].get("app_name") == dist["package"]["name"]
            and releases[0].get("app_version") == dist["package"]["version"]
            and not releases[0].get("artifacts") and not manifest.get("artifacts"),
            "library plan must identify one intended package without downloadable artifacts")


def local_dist(root):
    return project_dist(lambda path: regular(root, path).read_bytes(),
                        lambda path: (Path(root) / path).exists()
                        or (Path(root) / path).is_symlink())


def revision_dist(root, revision):
    return project_dist(lambda path: git_file(root, revision, path),
                        lambda path: bool(run(["git", "ls-tree", revision, "--", path], root)))


def verify_external(root, revision=None):
    def read(name, optional=False):
        if revision is not None:
            if optional and not run(["git", "ls-tree", revision, "--", name], root):
                return None
            return git_file(root, revision, name)
        path = Path(root) / name
        require(not any(parent.is_symlink() for parent in (path, *path.parents)),
                f"{EXTERNAL_RECORD}: unsafe external input: {name}")
        if optional and not path.exists():
            return None
        return regular(root, name).read_bytes()

    if revision is not None:
        entry = run(["git", "ls-tree", revision, "--", ".cargo"], root)
        require(not entry or entry.startswith("040000 "),
                f"{EXTERNAL_RECORD}: .cargo must be a tracked directory")
    record = json.loads(read(EXTERNAL_RECORD))
    dist = revision_dist(root, revision) if revision else local_dist(root)
    inputs = {}
    for name in (*EXTERNAL_INPUTS, *([dist["publisher"]] if dist["library"] else [])):
        data = read(name, optional=True)
        require(data is None or b"\r\n" not in data,
                f"{EXTERNAL_RECORD}: LF line endings required for {name}; "
                "set text eol=lf for snapshot paths in .gitattributes and convert CRLF files")
        inputs[name] = digest(data) if data is not None else None
    output = read(DIST_WORKFLOW)
    require(output and b"\r\n" not in output,
            f"{EXTERNAL_RECORD}: nonempty LF file required for {DIST_WORKFLOW}")
    expected = {
        "format_version": 1,
        "tools": [{
            "module": "github-release-execution", "tool": "cargo-dist",
            "version": DIST_VERSION, "generation_options": generation_options(dist),
            "inputs": inputs, "outputs": {DIST_WORKFLOW: digest(output)},
        }],
    }
    require(isinstance(record, dict) and type(record.get("format_version")) is int
            and record == expected,
            f"{EXTERNAL_RECORD}: external tool identity, inputs or outputs differ from the baseline; "
            f"review changes, run `{REGENERATE}`, then run `acme sync` and commit the reviewed record")


def release_inputs(root, revision, dist):
    channel = tree_file(root, revision, "rust-toolchain.toml").get("toolchain", {}).get("channel", "")
    require(isinstance(channel, str) and re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?", channel),
            "rust-toolchain.toml: a concrete approved Rust toolchain is required")
    cargo = tree_file(root, revision, "Cargo.toml")
    settings = dist["settings"]
    require(not settings.get("features") and not settings.get("all-features", False)
            and settings.get("default-features", True)
            and not settings.get("build-command") and not settings.get("build-setup")
            and not settings.get("ssldotcom-windows-sign") and not settings.get("macos-sign"),
            f"{dist['source']}: custom build commands/features and application signing are unsupported")
    entries = run(["git", "ls-tree", "-rz", revision], root, True).split(b"\0")
    files = {}
    for entry in entries:
        if entry:
            info, path = entry.split(b"\t", 1)
            files[path.decode()] = info.split(b" ", 1)[0].decode()
    require(".cargo/config" not in files and not any(
        name.startswith(".cargo/config/") for name in files), "legacy .cargo/config is unsupported")
    require(".cargo" not in files, "Cargo config requires a regular .cargo directory")
    if ".cargo/config.toml" in files:
        config = tree_file(root, revision, ".cargo/config.toml")
        aliases = {"b": "build", "c": "check", "t": "test", "r": "run", "d": "doc"}
        require(set(config) <= {"alias", "build", "net", "target"}
                and isinstance(config.get("alias", {}), dict)
                and all(key in aliases and value == aliases[key]
                        for key, value in config.get("alias", {}).items()),
                "unsupported Cargo config tables or aliases")
        build, net, targets = config.get("build", {}), config.get("net", {}), config.get("target", {})
        require(isinstance(build, dict) and set(build) <= {"jobs"}
                and ("jobs" not in build or type(build["jobs"]) is int and build["jobs"] != 0),
                "unsupported Cargo config build setting")
        require(isinstance(net, dict) and set(net) <= {"retry"}
                and ("retry" not in net or type(net["retry"]) is int and net["retry"] >= 0),
                "unsupported Cargo config net setting")
        require(isinstance(targets, dict) and set(targets) <= {"x86_64-unknown-linux-gnu"}
                and all(value == {} for value in targets.values()), "unsupported Cargo config target setting")
    binaries = {}
    package = cargo["package"]
    if dist["library"]:
        lib = cargo.get("lib", {})
        require("bin" not in cargo and "src/main.rs" not in files
                and not any(path.startswith("src/bin/") for path in files)
                and "build.rs" not in files and package.get("build", False) is False,
                "library binaries and root build scripts are unsupported")
        require(isinstance(lib, dict) and lib.get("path", "src/lib.rs") == "src/lib.rs"
                and not lib.get("proc-macro") and lib.get("crate-type", ["lib"]) in (["lib"], ["rlib"])
                and (bool(lib) or package.get("autolib", True) is True),
                "library requires one ordinary src/lib.rs target")
        require(git_file(root, revision, "src/lib.rs").strip(), "library entry point is empty")
        return {"toolchain": channel, "library": True, "package": package["name"],
                "version": package["version"]}
    if package.get("autobins", True):
        if "src/main.rs" in files:
            binaries[package["name"]] = "src/main.rs"
        for path in files:
            parts = path.split("/")
            if path.startswith("src/bin/") and len(parts) == 3 and parts[-1].endswith(".rs"):
                binaries[parts[-1][:-3]] = path
            elif path.startswith("src/bin/") and len(parts) == 4 and parts[-1] == "main.rs":
                binaries[parts[-2]] = path
    for binary in cargo.get("bin", []):
        name = binary.get("name")
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_-]+", name),
                "unsupported Cargo binary name")
        binaries[name] = binary.get("path", binaries.get(
            name, "src/main.rs" if name == package["name"] else f"src/bin/{name}.rs"))
        if binary.get("required-features"):
            binaries.pop(name, None)
    selected = settings.get("binaries")
    if isinstance(selected, dict):
        require(set(selected) == set(dist["targets"]), "select identical binary names for all targets")
        values = list(selected.values())
        require(values and all(value == values[0] for value in values),
                "select identical binary names for all targets")
        selected = values[0]
    if selected is None:
        selected = list(binaries)
    require(isinstance(selected, list) and len(selected) == 1
            and selected[0] in binaries, "select exactly one root CLI binary in project cargo-dist config")
    require(git_file(root, revision, binaries[selected[0]]).strip(), "selected binary entry point is empty")
    return {"toolchain": channel, "binary": selected[0]}


def check(root, command=run):
    config = local_dist(root)
    verify_external(root)
    version = command(["dist", "--version"], root)
    require(version.strip() == f"cargo-dist {DIST_VERSION}",
            f"install cargo-dist {DIST_VERSION} before running checks")
    try:
        command(["dist", *generation_options(config), "--check"], root)
    except ReleaseError as error:
        raise ReleaseError("cargo-dist generated files are stale or invalid: install cargo-dist "
                           f"{DIST_VERSION}, run `{REGENERATE}`, review and commit its changes; {error}") from error
    generated = regular(root, DIST_WORKFLOW).read_text()
    uses = re.findall(r"(?m)^\s*(?:-\s*)?uses:\s*([^\n]+)", generated)
    require(uses and all(value.startswith("./")
                        or config["library"] and value.strip() == "$/" + config["publisher"]
                        or value.strip() in ["$/" + path for path in config["custom_jobs"]]
                        or config["zigbuild"] and value.strip() == "$/" + ZIGBUILD_WORKFLOW
                        or re.fullmatch(
        r"([^@\s]+)@[0-9a-f]{40}\s+#\s*ratchet:\1@\S+\s*", value) for value in uses),
            "cargo-dist generated Actions lack complete SHA pins; add github-action-commits "
            f"entries for every selected Action, then {REGENERATE}")
    version = config["package"].get("version")
    stable(version)
    plan = json.loads(command(["dist", "plan", "--tag", release_tag(config),
                               "--output-format=json"], root))
    require(plan.get("dist_version") == DIST_VERSION,
            f"plan cargo-dist version differs from {DIST_VERSION}")
    if config["library"]:
        library_plan(plan, config)
    return {"generation": "success", "plan": "success", "source": config["source"],
            "targets": config["targets"], "tap_selected": config["tap_selected"],
            "scope": "read-only consistency and non-publishing plan; not hosted publication"}


def verify_merge_policy(api, repo):
    expected = {"allow_squash_merge": True, "allow_merge_commit": False, "allow_rebase_merge": False}

    def check(settings, *, allow_missing=False):
        for field, value in expected.items():
            if allow_missing and field not in settings:
                continue
            require(type(settings.get(field)) is bool, f"repository merge policy unavailable: {field}")
            require(settings[field] is value, "repository merge policy must be squash-only")

    # GitHub can omit merge settings from read-only REST responses.
    check(repo, allow_missing=True)
    if expected.keys() - repo.keys():
        policy = api.merge_policy()
        require(type(policy.get("id")) is int and policy["id"] == repo["id"]
                and policy.get("full_name") == repo["full_name"],
                "repository merge policy identity mismatch")
        check(policy)


def verify_policy(api, repository, branch, head):
    prefix = "repos/" + repository
    required, protected, no_force_push, no_delete = {}, False, False, False
    bypass_visibility = "verified_empty"
    for summary in pages(api, prefix + "/rulesets?includes_parents=true"):
        if summary.get("enforcement") != "active":
            continue
        detail = api.request("GET", prefix + "/rulesets/" + str(summary["id"]))
        require(detail.get("enforcement") == "active" and detail.get("target") == "branch",
                "active branch ruleset visibility is unknown; owner qualification is required")
        conditions = detail.get("conditions", {}).get("ref_name", {})
        includes, excludes = conditions.get("include"), conditions.get("exclude")
        ref = "refs/heads/" + branch
        require(isinstance(includes, list) and isinstance(excludes, list)
                and all(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in includes + excludes),
                "unsupported or unavailable branch ruleset patterns")
        if any(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in excludes):
            continue
        if not any(v in ("~DEFAULT_BRANCH", "~ALL", ref) for v in includes):
            continue
        bypass = detail.get("bypass_actors")
        if bypass is None:
            bypass_visibility = "unverified_by_github_token"
        else:
            require(isinstance(bypass, list) and not bypass, "branch ruleset bypass is unsupported")
        require(isinstance(detail.get("rules"), list), "ruleset rule visibility is unknown")
        kinds = {rule["type"]: rule.get("parameters", {}) for rule in detail["rules"]}
        no_force_push |= "non_fast_forward" in kinds
        no_delete |= "deletion" in kinds
        if "pull_request" in kinds:
            require(kinds["pull_request"].get("allowed_merge_methods") == ["squash"],
                    "PR policy must permit squash only")
            protected = True
        for item in kinds.get("required_status_checks", {}).get("required_status_checks", []):
            require(item.get("integration_id") == 15368 and item.get("context"),
                    "required checks must identify GitHub Actions application 15368")
            required[item["context"]] = item["integration_id"]
    require(protected and required and no_force_push and no_delete,
            "fully visible active PR-only rulesets, required checks and force/deletion protection "
            "are required; classic protection is not probed; owner policy qualification is required")
    checks = pages(api, prefix + "/commits/" + head + "/check-runs?filter=latest", "check_runs")
    for name, app in required.items():
        matches = [item for item in checks if item.get("name") == name
                   and item.get("app", {}).get("id") == app
                   and item.get("app", {}).get("slug") == "github-actions"]
        require(len(matches) == 1 and matches[0].get("head_sha") == head
                and matches[0].get("status") == "completed"
                and matches[0].get("conclusion") == "success",
                f"required Actions check is not successful for reviewed head: {name}")
    return {"bypass_actors_visibility": bypass_visibility, "required_checks": sorted(required)}


def current_settings(api, repository, config_path):
    prefix = "repos/" + repository
    repo = api.request("GET", prefix)
    require(repo.get("full_name") == repository and type(repo.get("id")) is int,
            "authenticated repository identity mismatch")
    branch = repo["default_branch"]
    ref = api.request("GET", prefix + "/git/ref/heads/" + encoded(branch))
    sha = ref.get("object", {}).get("sha", "")
    require(SHA.fullmatch(sha) and ref["object"].get("type") == "commit",
            "cannot resolve authenticated default-branch policy")
    content = api.request("GET", prefix + "/contents/"
                          + "/".join(encoded(p) for p in safe_path(config_path).parts) + "?ref=" + sha)
    require(content.get("type") == "file" and content.get("encoding") == "base64",
            "current policy must be a regular file")
    data = base64.b64decode("".join(content["content"].split()), validate=True)
    config, label, release = active_settings(tomllib.loads(data.decode()))
    require(repository_name(config) == repository, "current policy repository differs")
    return repo, label, sha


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


def validate(api, root, repository, pr_number, config_path, run_id, historical=False):
    prefix = "repos/" + repository
    if historical:
        repo = api.request("GET", prefix)
        require(repo.get("full_name") == repository and type(repo.get("id")) is int,
                "authenticated repository identity mismatch")
        label, current_sha = None, None
    else:
        repo, label, current_sha = current_settings(api, repository, config_path)
    pr = api.request("GET", prefix + "/pulls/" + str(pr_number))
    require(pr.get("number") == pr_number, "PR identity mismatch")
    if historical:
        _, label, _ = active_settings(tree_file(root, pr.get("merge_commit_sha", ""), config_path))
    if not any(isinstance(item.get("name"), str) and item["name"].casefold() == label.casefold()
               for item in pr.get("labels", [])):
        return {"release": False, "reason": "PR does not carry the release label"}
    require(pr.get("merged") is True and pr.get("state") == "closed",
            "release candidate is not a merged PR")
    require(pr.get("base", {}).get("repo", {}).get("id") == repo["id"]
            and pr["base"]["ref"] == repo["default_branch"]
            and pr.get("head", {}).get("repo", {}).get("id") == repo["id"],
            "release PR must use this repository and its protected default branch")
    require(pr.get("merged_by", {}).get("type") == "User"
            and type(pr["merged_by"].get("id")) is int,
            "release PR must be merged by a GitHub human account")
    verify_merge_policy(api, repo)
    revision, head = pr.get("merge_commit_sha", ""), pr.get("head", {}).get("sha", "")
    require(SHA.fullmatch(revision) and SHA.fullmatch(head), "invalid authenticated release revision")
    commit = api.request("GET", prefix + "/commits/" + revision)
    require(commit.get("sha") == revision and len(commit.get("parents", [])) == 1,
            "release revision must have exactly one parent")
    parent = commit["parents"][0]["sha"]
    require(SHA.fullmatch(parent), "invalid release parent")
    compare = api.request("GET", prefix + "/compare/" + revision + "..." + encoded(repo["default_branch"]))
    require(compare.get("status") in ("ahead", "identical")
            and compare.get("merge_base_commit", {}).get("sha") == revision,
            "release revision is no longer reachable from the default branch")
    policy = verify_policy(api, repository, repo["default_branch"], head)
    authored, merged_label, release = active_settings(tree_file(root, revision, config_path))
    require(repository_name(authored) == repository and merged_label == label,
            "merged release provider differs from current selection")
    dist = revision_dist(root, revision)
    require(dist["homebrew_app"]
            == (release.get("cargo_dist", {}).get("homebrew_publisher") == "github-app"),
            "Homebrew publisher selection must match the ./acme-publish-homebrew job")
    verify_external(root, revision)
    inputs = release_inputs(root, revision, dist)
    version = dist["package"].get("version")
    require(stable(version) > stable(tree_file(root, parent, "Cargo.toml")["package"]["version"]),
            "root version must increase against the first parent")
    lock = tree_file(root, revision, "Cargo.lock")
    roots = [p for p in lock.get("package", []) if p.get("name") == dist["package"].get("name")
             and "source" not in p]
    require(len(roots) == 1 and roots[0].get("version") == version,
            "lockfile root package version does not agree")
    changelog = dist["settings"].get("changelog", "CHANGELOG.md")
    notes = changelog_entry(git_file(root, revision, changelog).decode(), version)
    previous = git_file(root, parent, changelog).decode()
    try:
        old_notes = changelog_entry(previous, version)
    except ReleaseError:
        old_notes = None
    require(notes != old_notes, "release PR has a stale changelog entry")
    remote_versions = [] if historical else (
        pages(api, prefix + "/tags") + pages(api, prefix + "/releases"))
    for item in remote_versions:
        name = item.get("tag_name", item.get("name", ""))
        tag_prefix = dist["package"]["name"] + "-v" if dist["library"] else "v"
        if isinstance(name, str) and name.startswith(tag_prefix) and VERSION.fullmatch(name[len(tag_prefix):]):
            require(stable(name[len(tag_prefix):]) <= stable(version),
                    f"release version is older than existing stable state: {name}")
    require(re.fullmatch(r"[1-9][0-9]*", str(run_id)), "originating workflow run ID is required")
    return {"format": 2, "release": True, "repository": repository, "repository_id": repo["id"],
            "pr": pr_number, "pr_url": pr["html_url"], "merge_sha": revision,
            "reviewed_head": head, "tag": release_tag(dist), "origin_run_id": int(run_id),
            "config": config_path, "policy": policy, "current_policy_revision": current_sha,
            "tap_selected": dist["tap_selected"], "dist_source": dist["source"], **inputs}


def workflow(api, repository, active=True):
    result = api.request("GET", "repos/" + repository + "/actions/workflows/release.yml")
    require(result.get("path") == DIST_WORKFLOW and type(result.get("id")) is int
            and (not active or result.get("state") == "active"),
            "cargo-dist release.yml workflow is unavailable or inactive")
    return result["id"]


def authenticate_origin(api, candidate):
    prefix = "repos/" + candidate["repository"]
    origin = api.request("GET", prefix + "/actions/runs/" + str(candidate["origin_run_id"]))
    require(origin.get("id") == candidate["origin_run_id"]
            and origin.get("path") == HANDOFF_WORKFLOW
            and origin.get("event") == "pull_request"
            and origin.get("repository", {}).get("id") == candidate["repository_id"]
            and origin.get("run_attempt", 0) >= candidate["origin_run_attempt"],
            "candidate origin is not an authenticated Acme handoff run/attempt")
    return origin


def artifact_json(api, repository, artifact, filename):
    require(artifact.get("expired") is False and type(artifact.get("id")) is int,
            "required evidence artifact is unavailable or expired")
    data = api.request("GET", "repos/" + repository
                       + f"/actions/artifacts/{artifact['id']}/zip", raw=True)
    require(len(data) <= 16 * 1024 * 1024, "evidence artifact is too large")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        require(len(entries) == 1 and entries[0].filename == filename
                and entries[0].file_size <= 16 * 1024 * 1024
                and stat.S_IFMT(entries[0].external_attr >> 16) != stat.S_IFLNK,
                "unexpected evidence artifact contents")
        return json.loads(archive.read(entries[0]))


def handoff_evidence(api, candidate, origin):
    prefix = "repos/" + candidate["repository"]
    artifacts = pages(api, prefix + f"/actions/runs/{candidate['origin_run_id']}/artifacts", "artifacts")
    name = f"acme-handoff-{candidate['origin_run_id']}-{candidate['origin_run_attempt']}"
    matches = [item for item in artifacts if item.get("name") == name]
    require(len(matches) == 1, "handoff evidence is missing or ambiguous; inspect the originating run")
    artifact = matches[0]
    require(artifact.get("workflow_run", {}).get("id") == candidate["origin_run_id"]
            and artifact["workflow_run"].get("head_sha") == origin.get("head_sha"),
            "handoff artifact is not bound to the authenticated origin")
    evidence = artifact_json(api, candidate["repository"], artifact, "acme-handoff.json")
    for key in ("repository", "repository_id", "pr", "merge_sha", "tag", "candidate_ref",
                "origin_run_id", "origin_run_attempt", "dist_workflow_id"):
        require(evidence.get(key) == candidate[key], f"handoff evidence conflicts with GitHub: {key}")
    started = evidence.get("dispatch_started_at", "")
    require(isinstance(started, str) and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", started)
            and timestamp(started) + 60 >= timestamp(origin["created_at"]),
            "handoff has no valid recorded dispatch boundary; inspect originating run")
    return started


def correlated_runs(api, candidate):
    prefix = "repos/" + candidate["repository"]
    endpoint = (prefix + "/actions/workflows/" + str(candidate["dist_workflow_id"]) + "/runs"
                "?event=workflow_dispatch&branch=" + encoded(candidate["candidate_ref"]))
    runs = pages(api, endpoint, "workflow_runs")
    matches = []
    for item in runs:
        observed = api.request("GET", prefix + "/actions/runs/" + str(item["id"]))
        require(observed.get("workflow_id") == candidate["dist_workflow_id"]
                and observed.get("path") == DIST_WORKFLOW
                and observed.get("repository", {}).get("id") == candidate["repository_id"]
                and observed.get("head_repository", {}).get("id") == candidate["repository_id"]
                and observed.get("head_sha") == candidate["merge_sha"]
                and observed.get("head_branch") == candidate["candidate_ref"]
                and observed.get("event") == "workflow_dispatch"
                and observed.get("actor", {}).get("id") == 41898282
                and observed.get("actor", {}).get("login") == "github-actions[bot]"
                and observed.get("actor", {}).get("type") == "Bot",
                "cargo-dist run conflicts with the exact candidate revision/workflow")
        require(timestamp(observed.get("created_at")) >= timestamp(candidate["origin_created_at"])
                and timestamp(observed["created_at"]) + 60 >= timestamp(candidate["dispatch_started_at"]),
                "cargo-dist run predates candidate dispatch")
        matches.append(observed)
    require(len(matches) <= 1, "ambiguous duplicate cargo-dist runs; inspect Actions; do not dispatch again")
    return matches[0] if matches else None


def candidate_from_ref(api, repository, branch):
    match = CANDIDATE.fullmatch(branch)
    require(match is not None, "run is not associated with an Acme candidate ref")
    pr_number, tag, origin_id, attempt = match.groups()
    stable(tag.rsplit("-v", 1)[-1] if "-v" in tag else tag[1:])
    prefix = "repos/" + repository
    repo = api.request("GET", prefix)
    require(repo.get("full_name") == repository and type(repo.get("id")) is int,
            "authenticated repository identity mismatch")
    ref = api.request("GET", prefix + "/git/ref/heads/" + encoded(branch))
    revision = ref.get("object", {}).get("sha", "")
    require(ref.get("ref") == "refs/heads/" + branch
            and ref.get("object", {}).get("type") == "commit" and SHA.fullmatch(revision),
            "candidate ref is missing or invalid; inspect the retained handoff")
    pr = api.request("GET", prefix + "/pulls/" + pr_number)
    require(pr.get("number") == int(pr_number) and pr.get("merged") is True
            and pr.get("state") == "closed" and pr.get("merge_commit_sha") == revision
            and pr.get("base", {}).get("repo", {}).get("id") == repo["id"]
            and pr.get("head", {}).get("repo", {}).get("id") == repo["id"]
            and pr.get("base", {}).get("ref") == repo["default_branch"]
            and pr.get("merged_by", {}).get("type") == "User",
            "candidate ref does not identify an authenticated human-merged release PR")
    commit = api.request("GET", prefix + "/commits/" + revision)
    require(commit.get("sha") == revision and len(commit.get("parents", [])) == 1,
            "candidate does not identify a squash merge")
    candidate = {"format": 2, "repository": repository, "repository_id": repo["id"],
                 "pr": int(pr_number), "pr_url": pr["html_url"], "merge_sha": revision, "tag": tag,
                 "candidate_ref": branch, "origin_run_id": int(origin_id),
                 "origin_run_attempt": int(attempt), "dist_workflow_id": workflow(api, repository, active=False)}
    origin = authenticate_origin(api, candidate)
    candidate["origin_created_at"] = origin["created_at"]
    candidate["dispatch_started_at"] = handoff_evidence(api, candidate, origin)
    return candidate


def handoff(api, root, repository, pr, config, run_id, attempt, record=None):
    candidate = validate(api, root, repository, pr, config, run_id)
    if not candidate["release"]:
        return candidate
    require(type(attempt) is int and attempt > 0, "origin run attempt is required")
    candidate["origin_run_attempt"] = attempt
    candidate["dist_workflow_id"] = workflow(api, repository)
    candidate["candidate_ref"] = (
        f"acme-release/pr-{pr}/{candidate['tag']}/run-{run_id}-attempt-{attempt}")
    origin = authenticate_origin(api, candidate)
    candidate["origin_created_at"] = origin["created_at"]
    prefix = "repos/" + repository
    refs = pages(api, prefix + f"/git/matching-refs/heads/acme-release/pr-{pr}/")
    existing = [item for item in refs
                if item.get("ref", "").startswith(f"refs/heads/acme-release/pr-{pr}/{candidate['tag']}/")]
    if existing:
        require(len(existing) == 1, "ambiguous candidate refs; inspect retained handoff; do not retry writes")
        prior = candidate_from_ref(api, repository, existing[0]["ref"].removeprefix("refs/heads/"))
        require(prior["merge_sha"] == candidate["merge_sha"], "existing candidate ref changed revision")
        observed = correlated_runs(api, prior)
        require(observed is not None,
                "ambiguous handoff: candidate ref exists but no correlated run is visible; "
                "inspect the originating Actions run and cargo-dist runs before owner recovery; "
                "Acme will not dispatch again")
        return {**prior, "handoff": "existing", "dist_run_id": observed["id"],
                "dist_run_url": observed["html_url"], "writes": 0}
    require(attempt == 1, "no candidate evidence on a retry; inspect the original attempt; no automatic redispatch")
    require(peel_tag(api, repository, candidate["tag"]) is None
            and find_release(api, repository, candidate["tag"]) is None,
            "version tag or release already exists; inspect publication before any new handoff")
    fresh = validate(api, root, repository, pr, config, run_id)
    require(fresh.get("release") and fresh["merge_sha"] == candidate["merge_sha"]
            and fresh["tag"] == candidate["tag"], "release association changed before candidate creation")
    if record:
        record(candidate)
    try:
        api.request("POST", prefix + "/git/refs",
                    {"ref": "refs/heads/" + candidate["candidate_ref"], "sha": candidate["merge_sha"]})
    except APIError as error:
        raise ReleaseError("candidate-ref creation is ambiguous; inspect refs and originating run; "
                           "do not retry dispatch blindly: " + json.dumps(candidate)) from error
    fresh = validate(api, root, repository, pr, config, run_id)
    require(fresh.get("release") and fresh["merge_sha"] == candidate["merge_sha"]
            and fresh["tag"] == candidate["tag"], "release association changed before dispatch")
    ref = api.request("GET", prefix + "/git/ref/heads/" + encoded(candidate["candidate_ref"]))
    require(ref.get("object", {}).get("sha") == candidate["merge_sha"],
            "candidate ref moved before dispatch; owner recovery required")
    candidate["dispatch_started_at"] = datetime.datetime.now(
        datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    if record:
        record(candidate)
    require(peel_tag(api, repository, candidate["tag"]) is None
            and find_release(api, repository, candidate["tag"]) is None
            and correlated_runs(api, candidate) is None,
            "release state changed before dispatch; inspect existing publication and runs")
    try:
        api.request("POST", prefix + f"/actions/workflows/{candidate['dist_workflow_id']}/dispatches",
                    {"ref": candidate["candidate_ref"], "inputs": {"tag": candidate["tag"]}})
    except APIError as error:
        raise ReleaseError("dispatch response is ambiguous; inspect cargo-dist runs for the candidate; "
                           "Acme will not redispatch: " + json.dumps(candidate)) from error
    observed = correlated_runs(api, candidate)
    return {**candidate, "handoff": "dispatched" if observed else "awaiting_run_visibility",
            "dist_run_id": observed["id"] if observed else None,
            "dist_run_url": observed["html_url"] if observed else None,
            "recovery": "Observe the retained candidate; never create another dispatch after a timeout.",
            "writes": 2}


def peel_tag(api, repository, tag):
    prefix = "repos/" + repository
    ref = optional(api, prefix + "/git/ref/tags/" + encoded(tag))
    if ref is None:
        return None
    obj, seen = ref["object"], set()
    while obj.get("type") == "tag":
        require(obj["sha"] not in seen and len(seen) < 16, "cyclic annotated tag")
        seen.add(obj["sha"])
        obj = api.request("GET", prefix + "/git/tags/" + obj["sha"])["object"]
    require(obj.get("type") == "commit" and SHA.fullmatch(obj.get("sha", "")),
            "tag does not resolve to a commit")
    return obj["sha"]


def find_release(api, repository, tag):
    releases = pages(api, "repos/" + repository + "/releases")
    matches = [item for item in releases if item.get("tag_name") == tag]
    require(len(matches) <= 1, "duplicate releases for the selected tag; owner recovery required")
    if not matches:
        return None
    result = matches[0]
    require(type(result.get("draft")) is bool and result.get("prerelease") is False
            and type(result.get("id")) is int and result["id"] > 0,
            "unknown release draft/prerelease/id state")
    return result


def plan_from_run(api, candidate, observed):
    prefix = "repos/" + candidate["repository"]
    artifacts = pages(api, prefix + f"/actions/runs/{observed['id']}/artifacts", "artifacts")
    plans = [item for item in artifacts if item.get("name") == "artifacts-plan-dist-manifest"]
    require(len(plans) == 1 and plans[0].get("expired") is False,
            "cargo-dist plan artifact is missing, expired or ambiguous; rerun observation after inspection")
    artifact = plans[0]
    require(artifact.get("workflow_run", {}).get("id") == observed["id"]
            and artifact["workflow_run"].get("head_sha") == candidate["merge_sha"],
            "plan artifact is not bound to the correlated run and merge")
    return artifact_json(api, candidate["repository"], artifact, "plan-dist-manifest.json")


def manifest_assets(manifest, candidate):
    require(manifest.get("dist_version") == DIST_VERSION
            and manifest.get("announcement_tag") == candidate["tag"]
            and manifest.get("announcement_is_prerelease") is False,
            "cargo-dist manifest version/tag differs from the intended release")
    releases = manifest.get("releases", [])
    version = candidate.get("version", candidate["tag"][1:])
    require(len(releases) == 1 and releases[0].get("app_version") == version,
            "cargo-dist manifest must identify one intended stable release")
    hosting = releases[0].get("hosting", {}).get("github", {})
    owner, repository = hosting.get("owner"), hosting.get("repo")
    require(isinstance(owner, str) and isinstance(repository, str)
            and (owner + "/" + repository).casefold() == candidate["repository"].casefold(),
            "cargo-dist manifest GitHub repository differs or is unavailable")
    path = hosting.get("artifact_download_path")
    require(path is None or isinstance(path, str) and path.rstrip("/").casefold() == (
        "/" + candidate["repository"] + "/releases/download/" + candidate["tag"]).casefold(),
        "cargo-dist manifest download path differs from the intended tag")
    names = releases[0].get("artifacts", [])
    artifacts = manifest.get("artifacts", {})
    if candidate.get("library"):
        require(releases[0].get("app_name") == candidate["package"] and not names and not artifacts,
                "library manifest must identify the intended package without downloadable artifacts")
        return {}
    require(isinstance(names, list) and names and len(names) == len(set(names))
            and isinstance(artifacts, dict) and all(name in artifacts for name in names),
            "cargo-dist manifest has a missing or ambiguous selected artifact")
    selected = {}
    for name in names:
        require(safe_path(name).name == name and artifacts[name].get("name") in (None, name),
                "unsafe or conflicting cargo-dist asset name")
        if artifacts[name].get("name") is not None:
            selected[name] = artifacts[name]
    require(selected, "cargo-dist manifest selects no downloadable assets")
    return selected


def download(api, repository, asset):
    require(type(asset.get("id")) is int and asset.get("state") == "uploaded"
            and type(asset.get("size")) is int and 0 <= asset["size"] <= 512 * 1024 * 1024,
            "asset metadata is unavailable or invalid")
    data = api.request("GET", "repos/" + repository + "/releases/assets/" + str(asset["id"]), raw=True)
    require(len(data) == asset["size"], "download size differs from GitHub asset metadata")
    return data


def verify_downloads(api, candidate, plan, assets):
    planned = manifest_assets(plan, candidate)
    require("dist-manifest.json" in assets, "missing published cargo-dist dist-manifest.json")
    manifest = json.loads(download(api, candidate["repository"], assets["dist-manifest.json"]))
    selected = manifest_assets(manifest, candidate)
    require(set(planned) == set(selected), "published manifest differs from the correlated cargo-dist plan")
    require(all(all(planned[name].get(key) == artifact.get(key)
                    for key in ("kind", "checksum", "target_triples"))
                for name, artifact in selected.items()),
            "published artifact definitions differ from the correlated cargo-dist plan")
    files = {}
    total = sum(assets[name].get("size", 0) for name in selected if name in assets)
    require(total <= 1024 * 1024 * 1024, "selected downloads exceed the 1 GiB verification memory limit")
    for name in selected:
        require(name in assets, f"missing release download: {name}")
        files[name] = download(api, candidate["repository"], assets[name])
    checksum_records = {}
    for name, artifact in selected.items():
        if artifact.get("kind") not in ("checksum", "unified-checksum"):
            continue
        lines = files[name].decode("ascii").strip().splitlines()
        parsed = [re.fullmatch(r"([0-9a-f]{64}) [ *](.+)", line) for line in lines]
        require(parsed and all(parsed), "invalid cargo-dist SHA-256 checksum file")
        records = {}
        for match in parsed:
            subject = match[2]
            require(subject in files and subject not in records and safe_path(subject).name == subject,
                    "checksum contains an unknown or duplicate cargo-dist asset")
            require(digest(files[subject]) == match[1], f"cargo-dist checksum mismatch: {subject}")
            records[subject] = match[1]
        if artifact.get("kind") == "unified-checksum":
            require({subject for subject, item in selected.items() if item.get("checksum")} <= set(records),
                    "unified checksum omits a planned cargo-dist checksum subject")
        checksum_records[name] = records
    verified, presence_only = [], []
    for name, artifact in selected.items():
        if artifact.get("kind") in ("checksum", "unified-checksum"):
            continue
        expected = artifact.get("checksums", {}).get("sha256")
        checksum = artifact.get("checksum")
        if checksum:
            require(checksum in checksum_records, f"missing cargo-dist checksum download: {checksum}")
            matches = [checksum_records[checksum][name]] if name in checksum_records[checksum] else []
            require(len(matches) == 1, f"checksum does not identify exactly one asset: {name}")
            require(expected is None or expected == matches[0], "manifest and checksum file disagree")
            expected = matches[0]
        if expected is None:
            matches = {record[name] for record in checksum_records.values() if name in record}
            if not matches and artifact.get("kind") not in ("executable-zip", "installer", "source-tarball"):
                presence_only.append(name)
                continue
            require(len(matches) == 1, f"cargo-dist SHA-256 digest unavailable or ambiguous: {name}")
            expected = matches.pop()
        require(isinstance(expected, str) and re.fullmatch(r"[0-9a-f]{64}", expected),
                f"cargo-dist SHA-256 digest unavailable: {name}")
        require(digest(files[name]) == expected, f"cargo-dist checksum mismatch: {name}")
        verified.append(name)
    require(verified, "cargo-dist manifest selects no verifiable downloads")
    return {"outcome": "unverified" if presence_only else "success", "assets": verified,
            "presence_only": presence_only,
            "scope": "download bytes and cargo-dist SHA-256 checksums; no code was executed",
            "installation": "unverified", "platform_execution": "unverified"}


def job_outcome(jobs, select):
    selected = [item for item in jobs if select(item.get("name", ""))]
    if not selected:
        return "unknown"
    if any(item.get("conclusion") in ("failure", "cancelled", "timed_out") for item in selected):
        return "failure"
    if all(item.get("conclusion") == "success" for item in selected):
        return "success"
    return "unknown"


def observe(api, root, repository, run_id):
    prefix = "repos/" + repository
    observed = api.request("GET", prefix + "/actions/runs/" + str(run_id))
    candidate = candidate_from_ref(api, repository, observed.get("head_branch", ""))
    correlated = correlated_runs(api, candidate)
    require(correlated and correlated["id"] == int(run_id), "requested run is not the unique correlated run")
    approved = validate(api, root, repository, candidate["pr"], "factory/factory.toml",
                        str(candidate["origin_run_id"]), historical=True)
    require(approved.get("release") and approved["merge_sha"] == candidate["merge_sha"]
            and approved["tag"] == candidate["tag"],
            "candidate does not identify an eligible approved release merge")
    result = {**candidate, "dist_run_id": int(run_id), "dist_run_attempt": observed.get("run_attempt"),
              "dist_run_url": observed["html_url"], "handoff": "confirmed",
              "overall": observed.get("conclusion") or "pending", "build": "unknown",
              "github_publication": "unknown", "tap_publication": "unknown",
              "verification": {"outcome": "unverified", "installation": "unverified",
                               "platform_execution": "unverified"},
              "recovery": []}
    dist = revision_dist(root, candidate["merge_sha"])
    require(release_tag(dist) == candidate["tag"],
            "candidate tag differs from the authenticated merge package version")
    if dist["library"]:
        candidate.update(library=True, package=dist["package"]["name"], version=dist["package"]["version"])
        result.update(registry_publication="unverified", publisher_job="unknown",
                      registry_scope="A publisher job conclusion does not verify crates.io package bytes.")
    result["tap_publication"] = "unknown" if dist["tap_selected"] else "not_selected"
    try:
        attempt = observed.get("run_attempt")
        require(type(attempt) is int and attempt > 0, "run attempt is unavailable")
        jobs = pages(api, prefix + f"/actions/runs/{run_id}/attempts/{attempt}/jobs", "jobs")
        result["build"] = job_outcome(jobs, lambda name: name.startswith("build-local-artifacts")
                                      or name == "build-global-artifacts")
        if dist["tap_selected"]:
            tap_job = "custom-acme-publish-homebrew" if dist["homebrew_app"] else "publish-homebrew-formula"
            result["tap_publication"] = job_outcome(
                jobs, lambda name: name == tap_job
                or dist["homebrew_app"] and name.startswith(tap_job + " / "))
            result["tap_scope"] = "authenticated cargo-dist job conclusion; tap installation is unverified"
        if dist["custom_publish_jobs"]:
            result["custom_publish_jobs"] = {
                name: job_outcome(jobs, lambda job, prefix="custom-" + name:
                                  job == prefix or job.startswith(prefix + " / "))
                for name in dist["custom_publish_jobs"]}
        if dist["library"]:
            publisher_job = "custom-" + Path(dist["publisher"]).stem
            result["publisher_job"] = job_outcome(
                jobs, lambda name: name == publisher_job or name.startswith(publisher_job + " / "))
        result["jobs"] = [{"name": item["name"], "conclusion": item.get("conclusion"),
                           "url": item.get("html_url")} for item in jobs]
    except ReleaseError as error:
        result["recovery"].append("Job visibility unavailable: " + str(error))
    try:
        target = peel_tag(api, repository, candidate["tag"])
        require(target in (None, candidate["merge_sha"]), "published tag points to another commit")
        published = find_release(api, repository, candidate["tag"])
        if target is None or published is None or published.get("draft"):
            result["github_publication"] = "unknown"
            result["recovery"].append("No complete public release is observed; inspect host and release/tag "
                                      "state before any publishing retry.")
        else:
            assets_list = pages(api, prefix + f"/releases/{published['id']}/assets")
            assets = {item["name"]: item for item in assets_list}
            require(len(assets) == len(assets_list), "duplicate GitHub release assets")
            result["release_url"] = published["html_url"]
            require(isinstance(published.get("published_at"), str)
                    and published["published_at"] >= observed["created_at"],
                    "release predates the correlated run; publication association is ambiguous")
            result["github_publication"] = "published" if assets or dist["library"] else "incomplete"
            try:
                plan = plan_from_run(api, candidate, observed)
                planned = manifest_assets(plan, candidate)
                if not set(planned) <= set(assets):
                    result["github_publication"] = "incomplete"
                if dist["library"]:
                    result["verification"] = {
                        "outcome": "unverified", "binary_downloads": "not_selected",
                        "manifest": "success", "registry": "unverified",
                        "installation": "unverified", "platform_execution": "unverified",
                        "scope": "Correlated asset-free library plan and public GitHub Release; not registry verification."}
                else:
                    result["verification"] = verify_downloads(api, candidate, plan, assets)
            except (ReleaseError, ValueError, UnicodeError, zipfile.BadZipFile) as error:
                unavailable = isinstance(error, APIError) or any(
                    word in str(error) for word in ("missing, expired", "unavailable", "memory limit"))
                result["verification"] = {"outcome": "unverified" if unavailable else "failure", "detail": str(error),
                                          "installation": "unverified",
                                          "platform_execution": "unverified"}
                result["recovery"].append("Rerun Acme status/download checks after inspection; this never "
                                          "publishes. Missing or expired evidence stays unverified.")
    except ReleaseError as error:
        result["github_publication"] = "unknown"
        result["recovery"].append("Release/tag/assets could not be verified: " + str(error))
    if result["github_publication"] == "published" and result["tap_publication"] == "failure":
        result["recovery"].append("GitHub publication succeeded but Homebrew failed. Inspect tap credentials "
                                  "and branch rules; do not roll back GitHub or rerun all publishing jobs.")
    result["recovery"].append("Keep the candidate ref for correlation. Inspect cargo-dist job side effects "
                              "before a selective job rerun; publishing retries after partial success "
                              "are not qualified as safe. Re-observation never dispatches or publishes.")
    return result


def report(api, root, repository, run_id):
    result = observe(api, root, repository, run_id)
    prefix = "repos/" + repository
    marker = f"<!-- acme-release-status:{run_id} -->"
    body = marker + "\n### Acme release observation\n\n```json\n"
    body += json.dumps(result, sort_keys=True, indent=2).replace("```", "\\u0060\\u0060\\u0060")
    body += "\n```\n"
    comments = pages(api, prefix + f"/issues/{result['pr']}/comments")
    matches = [item for item in comments if item.get("user", {}).get("login") == "github-actions[bot]"
               and item.get("body", "").startswith(marker + "\n")]
    require(len(matches) <= 1, "duplicate Acme status comments require owner inspection")
    if matches and matches[0]["body"] == body:
        return result
    if matches:
        api.request("PATCH", prefix + "/issues/comments/" + str(matches[0]["id"]), {"body": body})
    else:
        api.request("POST", prefix + f"/issues/{result['pr']}/comments", {"body": body})
    return result


def summary(result):
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as output:
            output.write("### Acme cargo-dist integration\n\n```json\n")
            output.write(json.dumps(result, sort_keys=True, indent=2).replace("```", "\\u0060\\u0060\\u0060"))
            output.write("\n```\n\n")


def plan_artifact(plan, target):
    matches = [artifact for artifact in plan.get("artifacts", {}).values()
               if artifact.get("kind") == "executable-zip"
               and artifact.get("target_triples") == [target]]
    require(len(matches) == 1, f"plan must list one executable archive for {target}")
    artifact = matches[0]
    name = artifact.get("name")
    require(isinstance(name, str) and name.endswith(".tar.xz")
            and re.fullmatch(r"[A-Za-z0-9_.-]+", name),
            f"{target}: plan archive must be a safe .tar.xz name")
    require(artifact.get("checksum") == name + ".sha256",
            f"{target}: plan checksum must be {name}.sha256")
    return artifact


def build_matrix(plan):
    """Split the cargo-dist build matrix into native jobs and macOS zigbuild targets."""
    include = plan.get("ci", {}).get("github", {}).get("artifacts_matrix", {}).get("include", [])
    require(isinstance(include, list), "plan artifacts_matrix.include must be a list")
    native, macos = [], []
    for entry in include:
        targets = entry.get("targets") if isinstance(entry, dict) else None
        require(isinstance(targets, list) and targets and all(isinstance(t, str) for t in targets),
                "plan build entries must list targets")
        if any(target in MACOS_TARGETS for target in targets):
            require(len(targets) == 1, "a macOS build entry must hold exactly one target")
            plan_artifact(plan, targets[0])
            macos.append(targets[0])
        else:
            native.append(entry)
    tag = plan.get("announcement_tag")
    require(isinstance(tag, str) and re.fullmatch(r"[A-Za-z0-9_./-]+", tag),
            "plan must name a safe announcement tag")
    return {"native": {"include": native}, "macos": sorted(macos), "tag": tag}


def minimum_macos(data):
    """Return the oldest macOS version that a 64-bit Mach-O executable supports."""
    versions = []
    try:
        count, offset = struct.unpack_from("<I", data, 16)[0], 32
        for _ in range(count):
            kind, size = struct.unpack_from("<2I", data, offset)
            require(size >= 8 and offset + size <= len(data), "invalid Mach-O load commands")
            if kind == 0x32:  # LC_BUILD_VERSION. Platform 1 is macOS.
                require(size >= 16, "invalid Mach-O load commands")
                platform, version = struct.unpack_from("<2I", data, offset + 8)
                if platform == 1:
                    versions.append(version)
            elif kind == 0x24:  # LC_VERSION_MIN_MACOSX.
                require(size >= 12, "invalid Mach-O load commands")
                versions.append(struct.unpack_from("<I", data, offset + 8)[0])
            offset += size
    except struct.error as error:
        raise ReleaseError("invalid Mach-O load commands") from error
    require(versions, "the executable has no minimum macOS version")
    return max(versions) >> 16, max(versions) >> 8 & 0xFF


def package_zigbuild(plan, target, binaries, output, root="."):
    """Write a cargo-dist archive, checksum and local manifest for one zigbuild target."""
    require(target in MACOS_TARGETS, f"unsupported zigbuild target {target}")
    artifact = dict(plan_artifact(plan, target))
    name = artifact["name"]
    directory = name.removesuffix(".tar.xz")
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode="w", format=tarfile.PAX_FORMAT) as tar:
        folder = tarfile.TarInfo(directory)
        folder.type, folder.mode = tarfile.DIRTYPE, 0o755
        tar.addfile(folder)
        assets = artifact.get("assets")
        require(isinstance(assets, list) and assets, f"{name}: plan lists no archive contents")
        executables = 0
        for asset in assets:
            entry = asset.get("name") if isinstance(asset, dict) else None
            safe_path(entry)
            require("/" not in entry, f"{name}: nested archive entries are unsupported")
            if asset.get("kind") == "executable":
                data = regular(binaries, asset.get("path")).read_bytes()
                # Mach-O 64-bit executables start with the little-endian magic 0xfeedfacf.
                require(data[:4] == b"\xcf\xfa\xed\xfe", f"{entry} is not a 64-bit Mach-O executable")
                actual, allowed = minimum_macos(data), MACOS_MINIMUM[target]
                require(actual <= allowed, f"{entry} needs macOS {actual[0]}.{actual[1]}, but {target} "
                                           f"allows {allowed[0]}.{allowed[1]} at most")
                mode, executables = 0o755, executables + 1
            else:
                data, mode = regular(root, asset.get("path")).read_bytes(), 0o644
            info = tarfile.TarInfo(f"{directory}/{entry}")
            info.size, info.mode = len(data), mode
            tar.addfile(info, io.BytesIO(data))
        require(executables, f"{name}: plan lists no executable")
    data = lzma.compress(archive.getvalue(), format=lzma.FORMAT_XZ)
    out = Path(output)
    out.mkdir(parents=True, exist_ok=True)
    sha256 = digest(data)
    (out / name).write_bytes(data)
    (out / artifact["checksum"]).write_text(f"{sha256} *{name}\n")
    artifact.update(path=str(out / name), checksums={"sha256": sha256})
    manifest = {**plan, "artifacts": {
        name: artifact,
        artifact["checksum"]: {"name": artifact["checksum"], "kind": "checksum",
                               "target_triples": [target], "path": str(out / artifact["checksum"])},
    }, "upload_files": [str(out / name), str(out / artifact["checksum"])]}
    (out / f"{target}-dist-manifest.json").write_bytes(json_bytes(manifest))
    return {"target": target, "archive": name, "sha256": sha256}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    matrix = commands.add_parser("build-matrix")
    matrix.add_argument("--plan", required=True)
    package = commands.add_parser("package-zigbuild")
    for option in ("--plan", "--target", "--binaries", "--output"):
        package.add_argument(option, required=True)
    for name in ("check", "check-snapshot", "validate", "handoff", "status", "report"):
        command = commands.add_parser(name)
        command.add_argument("--root", default=".")
        if name not in ("check", "check-snapshot"):
            command.add_argument("--repository", required=True)
        if name in ("validate", "handoff"):
            command.add_argument("--pr", required=True, type=int)
            command.add_argument("--config", default="factory/factory.toml")
        if name in ("status", "report"):
            command.add_argument("--run-id", required=True, type=int)
        if name != "check-snapshot":
            command.add_argument("--output")
    args = parser.parse_args(argv)
    try:
        def record(value):
            if getattr(args, "output", None):
                path = Path(args.output)
                safe_path(args.output)
                require(not any(p.is_symlink() for p in (path, *path.parents)),
                        "output must not use a symlink")
                path.write_bytes(json_bytes(value))

        if args.command == "build-matrix":
            split = build_matrix(json.loads(Path(args.plan).read_text()))
            for key, value in split.items():
                print(f"{key}={value if isinstance(value, str) else json.dumps(value)}")
            return 0
        if args.command == "package-zigbuild":
            print(json.dumps(package_zigbuild(json.loads(Path(args.plan).read_text()),
                                              args.target, args.binaries, args.output)))
            return 0
        if args.command == "check":
            result = check(args.root)
        elif args.command == "check-snapshot":
            verify_external(args.root)
            result = {"snapshot": "success",
                      "scope": "read-only baseline consistency; not generator verification"}
        else:
            api = GitHub(args.repository, "handoff" if args.command == "handoff"
                         else "report" if args.command == "report" else "read")
            if args.command in ("validate", "handoff"):
                values = (api, args.root, args.repository, args.pr, args.config,
                          os.environ.get("GITHUB_RUN_ID", ""))
                result = (validate(*values) if args.command == "validate"
                          else handoff(*values, int(os.environ.get("GITHUB_RUN_ATTEMPT", "0")), record))
            elif args.command == "report":
                result = report(api, args.root, args.repository, args.run_id)
            else:
                result = observe(api, args.root, args.repository, args.run_id)
        record(result)
        outputs = os.environ.get("GITHUB_OUTPUT")
        if outputs and "release" in result:
            with open(outputs, "a", encoding="utf-8") as output:
                output.write("release=" + json.dumps(result["release"]) + "\n")
        print(json.dumps(result, sort_keys=True))
        summary(result)
        if args.command == "status":
            return 0 if result["verification"]["outcome"] == "success" else 1
        return 0
    except (ReleaseError, KeyError, TypeError, ValueError, OSError, zipfile.BadZipFile) as error:
        result = {"error": str(error), "outcome": "unverified",
                  "recovery": "Inspect the linked run and existing candidate/release state. "
                  "Do not blindly retry a handoff or publishing run."}
        print(json.dumps(result, sort_keys=True), file=sys.stderr)
        summary(result)
        return 1


if __name__ == "__main__":
    sys.exit(main())
