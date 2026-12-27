import importlib.util
from pathlib import Path
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location(
    "preparation_v2", ROOT / "modules/release-intent/assets/prepare-release.py")
preparation = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(preparation)


class PreparationV2(unittest.TestCase):
    def test_root_pin_rejects_numeric_prerelease_leading_zeros(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.90"\n')
            for version in ["1.2.3-01", "1.2.3-rc.01"]:
                (root / "approved.toml").write_text(
                    f'[acme]\nschema_version = 2\nversion = "{version}"\n')
                with self.subTest(version=version), self.assertRaises(preparation.CheckError):
                    preparation.approved_pins(root, "approved.toml")

    def test_approved_pins_require_v2_without_interpreting_foreign_settings(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.90"\n')
            config = root / "approved.toml"
            source = (
                'schema_version = 0\n[acme]\nschema_version = 2\nversion = "1.2.3"\n')
            config.write_text(source)
            self.assertEqual(preparation.approved_pins(root, "approved.toml"), ("1.2.3", "1.90"))
            for version in [0, 1, 3]:
                config.write_text(source.replace("schema_version = 2", f"schema_version = {version}"))
                with self.assertRaises(preparation.CheckError):
                    preparation.approved_pins(root, "approved.toml")

    def test_retired_pin_tables_and_bootstrap_cannot_override_the_root_pin(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.90"\n')
            source = '[acme]\nschema_version = 2\nversion = "1.2.3"\n'
            for extra in [
                "bootstrap = true\n",
                '[acme.toolchain.acme]\nbootstrap = false\nversion = "9.9.9"\n',
            ]:
                (root / "approved.toml").write_text(source + extra)
                with self.assertRaises(preparation.CheckError):
                    preparation.approved_pins(root, "approved.toml")
