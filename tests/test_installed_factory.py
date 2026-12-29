import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


HELPER = Path(__file__).resolve().parents[1] / "scripts/check-installed-factory.py"
CONFIG = (
    '[acme]\nschema_version = 0\n'
    '[acme.toolchain.acme]\nbootstrap = false\ntarget_version = "0.10.3"\n'
)


class InstalledFactoryTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name) / "checkout"
        self.root.mkdir()
        self.tools = Path(self.temporary.name) / "tools"
        (self.tools / "bin").mkdir(parents=True)
        self.config = self.root / "approved config.toml"
        self.config.write_text(CONFIG)
        (self.root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.88"\n')

    def binary(self, version="0.10.3", status=0, run_cargo=False):
        binary = self.tools / "bin/acme"
        binary.write_text(
            f"#!{sys.executable}\n"
            "import json, pathlib, subprocess, sys\n"
            f"if sys.argv[1:] == ['--version']: print('acme {version}')\n"
            "else:\n"
            "    pathlib.Path('invocation.json').write_text(json.dumps(sys.argv[1:]))\n"
            + ("    subprocess.run(['cargo', '--version'], check=True)\n" if run_cargo else "")
            + f"    sys.exit({status})\n"
        )
        binary.chmod(0o755)
        return binary

    def run_helper(self, *arguments, env=None):
        return subprocess.run(
            [sys.executable, str(HELPER), "--config", self.config.name,
             "--tool-root", str(self.tools), *arguments],
            cwd=self.root, capture_output=True, text=True, env=env,
        )

    def test_missing_binary_uses_an_isolated_tag_build_without_rustup_self_update(self):
        contents = self.binary().read_text()
        (self.tools / "bin/acme").unlink()
        commands = Path(self.temporary.name) / "commands"
        commands.mkdir()
        rustup = commands / "rustup"
        rustup.write_text(
            f"#!{sys.executable}\nimport sys\n"
            "sys.exit(0 if '--no-self-update' in sys.argv else 41)\n"
        )
        cargo = commands / "cargo"
        cargo.write_text(
            f"#!{sys.executable}\nimport os, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "assert args[0] == '+1.88'\n"
            "assert '--locked' in args\n"
            "assert args[args.index('--git') + 1] == 'https://github.com/tylerbutler/acme'\n"
            "assert args[args.index('--tag') + 1] == 'v0.10.3'\n"
            f"assert not pathlib.Path.cwd().is_relative_to(pathlib.Path({str(self.root)!r}))\n"
            f"assert os.environ['CARGO_HOME'] == {str(self.tools / 'cargo-home')!r}\n"
            f"assert os.environ['CARGO_TARGET_DIR'] == {str(self.tools / 'target')!r}\n"
            f"binary = pathlib.Path({str(self.tools / 'bin/acme')!r})\n"
            f"binary.write_text({contents!r})\nbinary.chmod(0o755)\n"
        )
        rustup.chmod(0o755)
        cargo.chmod(0o755)
        environment = dict(os.environ, PATH=str(commands) + os.pathsep + os.environ["PATH"])
        result = self.run_helper(env=environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.root / "invocation.json").is_file())

    def test_runs_cached_released_binary_on_unchanged_explicit_config(self):
        self.binary()
        before = self.config.read_bytes()
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads((self.root / "invocation.json").read_text()),
                         ["prepare-release", "--check", "--config", self.config.name])
        self.assertEqual(self.config.read_bytes(), before)

    def test_schema_one_selects_version_without_rewriting_config(self):
        self.binary()
        self.config.write_text(
            CONFIG.replace("schema_version = 0", "schema_version = 1")
            .replace("target_version", "version")
        )
        before = self.config.read_bytes()
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads((self.root / "invocation.json").read_text()),
                         ["prepare-release", "--check", "--config", self.config.name])
        self.assertEqual(self.config.read_bytes(), before)

    def test_schema_two_selects_the_root_version_without_rewriting_config(self):
        self.binary()
        self.config.write_text('[acme]\nschema_version = 2\nversion = "0.10.3"\n')
        before = self.config.read_bytes()
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads((self.root / "invocation.json").read_text()),
                         ["prepare-release", "--check", "--config", self.config.name])
        self.assertEqual(self.config.read_bytes(), before)

    def test_schema_two_rejects_missing_unreleased_and_retired_pins(self):
        self.binary()
        root = '[acme]\nschema_version = 2\n'
        pinned = root + 'version = "0.10.3"\n'
        for config, message in [
            (root, "invalid Acme pin"),
            (root + 'version = "HEAD"\n', "concrete released Acme pin"),
            (pinned + '[acme.toolchain.acme]\nbootstrap = false\nversion = "0.10.3"\n',
             "schema 2"),
            (pinned + "bootstrap = true\n", "schema 2"),
        ]:
            with self.subTest(config=config):
                self.config.write_text(config)
                result = self.run_helper()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertFalse((self.root / "invocation.json").exists())

    def test_rejects_wrong_pin_layout_before_running_binary(self):
        self.binary()
        for schema, key, other in [(0, "target_version", "version"),
                                   (1, "version", "target_version")]:
            canonical = CONFIG.replace("schema_version = 0", f"schema_version = {schema}")
            canonical = canonical.replace("target_version", key)
            for config in [canonical.replace(f"\n{key} =", f"\n{other} ="),
                           canonical + f'{other} = "0.10.3"\n']:
                with self.subTest(schema=schema, config=config):
                    self.config.write_text(config)
                    result = self.run_helper()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f"schema {schema}", result.stderr)
                    self.assertFalse((self.root / "invocation.json").exists())

    def test_rejects_unsupported_schema_before_running_binary(self):
        self.binary()
        for value in ["3", "-1", '"1"', "true", "0.0"]:
            with self.subTest(value=value):
                self.config.write_text(CONFIG.replace("schema_version = 0",
                                                      f"schema_version = {value}"))
                result = self.run_helper()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("acme.schema_version", result.stderr)
                self.assertFalse((self.root / "invocation.json").exists())

    def test_preflight_pins_child_cargo_to_the_approved_rust_channel(self):
        self.binary(run_cargo=True)
        cargo = self.tools / "bin/cargo"
        cargo.write_text(
            f"#!{sys.executable}\nimport os, pathlib, sys\n"
            "channel = os.environ.get('RUSTUP_TOOLCHAIN')\n"
            "if channel != os.environ['APPROVED_RUST_CHANNEL']: sys.exit(41)\n"
            "pathlib.Path('cargo-channel').write_text(channel)\n"
        )
        cargo.chmod(0o755)
        for channel in ["1.88", "1.89.0"]:
            with self.subTest(channel=channel):
                (self.root / "rust-toolchain.toml").write_text(
                    f'[toolchain]\nchannel = "{channel}"\ncomponents = ["clippy"]\n'
                )
                environment = dict(
                    os.environ, PATH=str(self.tools / "bin") + os.pathsep + os.environ["PATH"],
                    RUSTUP_TOOLCHAIN="nightly", APPROVED_RUST_CHANNEL=channel,
                )
                result = self.run_helper(env=environment)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual((self.root / "cargo-channel").read_text(), channel)

    def test_preflight_failure_is_not_replaced_by_a_source_build(self):
        self.binary(status=23)
        result = self.run_helper()
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue((self.root / "invocation.json").exists(), result.stderr)
        self.assertIn("release preparation failed", result.stderr)

    def test_rejects_wrong_cached_binary_version_before_preflight(self):
        self.binary(version="99.0.0")
        result = self.run_helper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected acme 0.10.3", result.stderr)
        self.assertFalse((self.root / "invocation.json").exists())

    def test_rejects_unreleased_pins_and_bootstrap_before_provisioning(self):
        schema_one = CONFIG.replace("schema_version = 0", "schema_version = 1")
        schema_one = schema_one.replace("target_version", "version")
        for canonical in [CONFIG, schema_one]:
            for value in ["HEAD", "latest", ""]:
                with self.subTest(config=canonical, value=value):
                    self.config.write_text(canonical.replace("0.10.3", value))
                    result = self.run_helper()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("concrete released Acme pin", result.stderr)
            self.config.write_text(canonical.replace("bootstrap = false", "bootstrap = true"))
            result = self.run_helper()
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("bootstrap", result.stderr)
        self.assertFalse((self.tools / "cargo-home").exists())

    def test_rejects_provisioning_inside_the_checkout(self):
        result = self.run_helper("--tool-root", str(self.root / ".tools"))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("outside the checkout", result.stderr)
        self.assertFalse((self.root / ".tools").exists())

    def test_exports_verified_binary_only_after_a_successful_preflight(self):
        self.binary(status=23)
        environment = Path(self.temporary.name) / "github-env"
        path_file = Path(self.temporary.name) / "github-path"
        command = [sys.executable, str(HELPER), "--config", self.config.name,
                   "--tool-root", str(self.tools), "--export-github-env"]
        env = dict(os.environ, GITHUB_ENV=str(environment), GITHUB_PATH=str(path_file))
        failed = subprocess.run(command, cwd=self.root, env=env, capture_output=True, text=True)
        self.assertNotEqual(failed.returncode, 0)
        self.assertFalse(environment.exists())
        self.assertFalse(path_file.exists())
        self.binary()
        passed = subprocess.run(command, cwd=self.root, env=env, capture_output=True, text=True)
        self.assertEqual(passed.returncode, 0, passed.stderr)
        self.assertEqual(
            environment.read_text(),
            f"ACME_PREPARATION_BIN={self.tools}/bin/acme\nRUSTUP_TOOLCHAIN=1.88\n",
        )
        self.assertEqual(path_file.read_text(), f"{self.tools}/bin\n")
