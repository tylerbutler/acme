import importlib.util
from pathlib import Path
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location(
    "preparation_v1", ROOT / "modules/release-intent/assets/prepare-release.py")
preparation = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(preparation)


class PreparationV1(unittest.TestCase):
    def test_approved_pins_require_v1_without_interpreting_foreign_settings(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.90"\n')
            config = root / "approved.toml"
            source = (
                'schema_version = 0\n[acme]\nschema_version = 1\n'
                '[acme.toolchain.acme]\nbootstrap = false\nversion = "1.2.3"\n')
            config.write_text(source)
            self.assertEqual(preparation.approved_pins(root, "approved.toml"), ("1.2.3", "1.90"))
            config.write_text(source.replace("schema_version = 1", "schema_version = 0"))
            with self.assertRaises(preparation.CheckError):
                preparation.approved_pins(root, "approved.toml")
