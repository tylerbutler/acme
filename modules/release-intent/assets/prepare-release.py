#!/usr/bin/env python3
"""Check the approved factory with its pinned released Acme binary."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib


VERSION = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)
CHANNEL = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:\.(0|[1-9][0-9]*))?")


class CheckError(RuntimeError):
    pass


def read_document(root, relative):
    path = Path(relative)
    if path.is_absolute() or ".." in path.parts:
        raise CheckError("config paths must stay inside the checkout")
    current = root
    for part in path.parts:
        current /= part
        if current.is_symlink():
            raise CheckError(f"symlink is not allowed: {relative}")
    if not current.is_file():
        raise CheckError(f"regular file required: {relative}")
    with current.open("rb") as source:
        return tomllib.load(source)


def approved_pins(root, config_path):
    try:
        config = read_document(root, config_path)["acme"]
        if type(config["schema_version"]) is not int or config["schema_version"] != 2:
            raise CheckError("acme.schema_version must be 2; follow the manual migration guide")
        if set(config) - {"schema_version", "version", "repository", "modules",
                          "coordinator", "github", "settings"}:
            raise CheckError("unknown acme settings; follow the schema-2 migration guide")
        version = config["version"]
        channel = read_document(root, "rust-toolchain.toml")["toolchain"]["channel"]
    except (KeyError, TypeError) as error:
        raise CheckError("missing or invalid Acme root version or Rust channel") from error
    if not isinstance(version, str) or not VERSION.fullmatch(version):
        raise CheckError("requires a concrete released Acme pin")
    prerelease = version.split("+", 1)[0].partition("-")[2]
    if any(part.isdigit() and len(part) > 1 and part.startswith("0")
           for part in prerelease.split(".")):
        raise CheckError("requires a concrete released Acme pin")
    if not isinstance(channel, str) or not CHANNEL.fullmatch(channel):
        raise CheckError("requires a pinned stable Rust channel")
    return version, channel


def provision(root, tool_root, version, channel):
    tool_root = tool_root.expanduser().resolve()
    if tool_root.is_relative_to(root):
        raise CheckError("release preparation tools must stay outside the checkout")
    if "\n" in str(tool_root) or "\r" in str(tool_root):
        raise CheckError("release preparation tool path must not contain newlines")
    binary = tool_root / "bin" / ("acme.exe" if os.name == "nt" else "acme")
    if binary.is_symlink():
        raise CheckError("release preparation binary must not be a symlink")
    if not binary.exists():
        tool_root.mkdir(parents=True, exist_ok=True)
        subprocess.run(["rustup", "toolchain", "install", channel, "--profile", "minimal",
                        "--no-self-update"], cwd=tool_root, check=True)
        environment = dict(os.environ, CARGO_HOME=str(tool_root / "cargo-home"),
                           CARGO_TARGET_DIR=str(tool_root / "target"))
        subprocess.run(
            ["cargo", f"+{channel}", "install", "--locked", "--root", str(tool_root),
             "--git", "https://github.com/tylerbutler/acme", "--tag", f"v{version}",
             "--bin", "acme", "acme"],
            cwd=tool_root, env=environment, check=True,
        )
    actual = subprocess.check_output([str(binary), "--version"], text=True).strip()
    if actual != f"acme {version}":
        raise CheckError(f"expected acme {version}, found {actual!r}")
    return binary


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", default="factory/factory.toml")
    parser.add_argument("--tool-root", type=Path)
    parser.add_argument("--export-github-env", action="store_true")
    args = parser.parse_args(argv)
    try:
        root = Path.cwd().resolve()
        version, channel = approved_pins(root, args.config)
        cache = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
        tool_root = args.tool_root or cache / "acme" / "release-preparation" / version / channel
        binary = provision(root, tool_root, version, channel)
        result = subprocess.run(
            [str(binary), "prepare-release", "--check", "--config", args.config], cwd=root,
            env=dict(os.environ, RUSTUP_TOOLCHAIN=channel),
        )
        if result.returncode:
            raise CheckError(f"release preparation failed (exit {result.returncode})")
        if args.export_github_env:
            for name, value in [
                ("GITHUB_ENV", f"ACME_PREPARATION_BIN={binary}\nRUSTUP_TOOLCHAIN={channel}\n"),
                ("GITHUB_PATH", f"{binary.parent}\n"),
            ]:
                with Path(os.environ[name]).open("a") as output:
                    output.write(value)
    except (CheckError, OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"Release preparation check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
