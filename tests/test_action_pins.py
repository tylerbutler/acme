import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent


def load_script(name: str):
    spec = importlib.util.spec_from_file_location(
        name.replace("-", "_"), ROOT / "scripts" / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


SYNC = load_script("sync-action-pins")
UPDATE = load_script("update-action-pins")


SAMPLE_PINS = """# Header comment
[pins.actions_checkout]
action = "actions/checkout"
sha = "3d3c42e5aac5ba805825da76410c181273ba90b1"
ref = "v7"

[pins.dtolnay_rust_toolchain]
action = "dtolnay/rust-toolchain"
sha = "e3de266d830a87de7ef0d2a8fd0427848d6e58f1"
ref = "stable"

[pins.swatinem_rust_cache]
action = "Swatinem/rust-cache"
sha = "d1527c8f67ef9af357290475d4af4b0fab8f12e0"
ref = "v2"

[pins.marocchino_sticky_pull_request_comment]
action = "marocchino/sticky-pull-request-comment"
sha = "c3e6139e1aa911ef0265c0fbefdcf036f68acdfe"
ref = "v4.0.2"

[pins.tylerbutler_actions_trellis_release]
action = "tylerbutler/actions/.github/workflows/trellis-release.yml"
sha = "b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112"
ref = "main"
"""


class ActionPinsSyncTests(unittest.TestCase):
    def make_repo(self, root: Path, *, stale: bool = False, hardcoded_tmpl: bool = False):
        (root / "action-pins.toml").write_text(SAMPLE_PINS, encoding="utf-8")
        checkout_line = (
            "actions/checkout@0000000000000000000000000000000000000000 # ratchet:actions/checkout@v4"
            if stale
            else "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7"
        )
        ci_text = (
            "jobs:\n"
            "  ci:\n"
            "    steps:\n"
            f"      - uses: {checkout_line}\n"
            "      - uses: ./.github/actions/setup-rust\n"
        )
        setup_text = (
            "runs:\n"
            "  steps:\n"
            "    - uses: dtolnay/rust-toolchain@e3de266d830a87de7ef0d2a8fd0427848d6e58f1 # ratchet:dtolnay/rust-toolchain@stable\n"
            "    - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # ratchet:Swatinem/rust-cache@v2\n"
        )
        tmpl_uses = (
            "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7"
            if hardcoded_tmpl
            else "@@ACME_PIN_ACTIONS_CHECKOUT@@"
        )
        tmpl_text = f"steps:\n  - uses: {tmpl_uses}\n  - uses: ./.github/actions/setup-rust\n"

        dist_pin = checkout_line.split("@", 1)[1]
        dist_text = f'[dist.github-action-commits]\n"actions/checkout" = "{dist_pin}"\n'

        files = {
            ".github/workflows/ci.yml": ci_text,
            "modules/ci/assets/ci.yml": ci_text,
            ".github/actions/setup-rust/action.yml": setup_text,
            "modules/ci/assets/setup-rust-action.yml": setup_text,
            "modules/ci/assets/ci.yml.tmpl": tmpl_text,
            "modules/github-release-execution/assets/acme-release.yml": ci_text,
            "modules/github-release-execution/assets/dist-workspace.toml": dist_text,
        }
        for rel, content in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")

        record = {
            "format_version": 1,
            "acme_version": "0.6.0",
            "entries": [
                {
                    "module": "ci",
                    "path": ".github/workflows/ci.yml",
                    "sha256": hashlib.sha256(ci_text.encode("utf-8")).hexdigest(),
                },
                {
                    "module": "ci",
                    "path": ".github/actions/setup-rust/action.yml",
                    "sha256": hashlib.sha256(setup_text.encode("utf-8")).hexdigest(),
                },
            ],
        }
        record_path = root / "factory" / "managed-files.json"
        record_path.parent.mkdir(parents=True, exist_ok=True)
        record_path.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")

    def test_sync_updates_all_module_assets_only(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            self.make_repo(root, stale=True)
            installed = [root / ".github/workflows/ci.yml", root / "factory/managed-files.json"]
            before = [path.read_bytes() for path in installed]
            self.assertTrue(SYNC.sync_repository(root, check_only=True))
            self.assertEqual(SYNC.sync_repository(root), [])
            self.assertEqual(SYNC.sync_repository(root, check_only=True), [])
            for rel in (
                "ci/assets/ci.yml",
                "github-release-execution/assets/acme-release.yml",
                "github-release-execution/assets/dist-workspace.toml",
            ):
                with self.subTest(rel=rel):
                    text = (root / "modules" / rel).read_text(encoding="utf-8")
                    self.assertIn(
                        "3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7",
                        text,
                    )
                    self.assertNotIn("0" * 40, text)
            self.assertEqual([path.read_bytes() for path in installed], before)

    def test_unknown_module_action_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            self.make_repo(root)
            path = root / "modules/new/assets/new.yml"
            path.parent.mkdir(parents=True)
            path.write_text("steps:\n  - uses: other/action@v1\n", encoding="utf-8")
            errors = SYNC.sync_repository(root, check_only=True)
            self.assertEqual(len(errors), 1)
            self.assertIn("modules/new/assets/new.yml:2", errors[0])

    def test_malformed_dist_pin_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            self.make_repo(root)
            path = root / "modules/github-release-execution/assets/dist-workspace.toml"
            path.write_text(
                '[dist.github-action-commits]\n"actions/checkout" = "v7"\n', encoding="utf-8"
            )
            errors = SYNC.sync_repository(root, check_only=True)
            self.assertEqual(len(errors), 1)
            self.assertIn("dist-workspace.toml:2", errors[0])

    def test_check_rejects_hardcoded_pin_in_template(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            self.make_repo(root, hardcoded_tmpl=True)
            errors = SYNC.sync_repository(root, check_only=True)
            self.assertTrue(any("hardcoded external uses" in err for err in errors))


class ActionPinsUpdateTests(unittest.TestCase):
    def test_ephemeral_workflow_round_trip_handles_steps_and_reusable_workflows(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            pins_path = Path(tmpdir) / "action-pins.toml"
            pins_path.write_text(SAMPLE_PINS, encoding="utf-8")
            pins = UPDATE.load_keyed_pins(pins_path)
            workflow = UPDATE.build_ephemeral_workflow(pins)
            self.assertIn("step_pins:", workflow)
            self.assertIn("reusable_tylerbutler_actions_trellis_release:", workflow)
            parsed = UPDATE.parse_ephemeral_workflow(workflow)
            self.assertEqual(len(parsed), len(pins))
            self.assertEqual(
                parsed["tylerbutler/actions/.github/workflows/trellis-release.yml"],
                ("b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112", "main"),
            )

    def test_rewrite_pins_toml_preserves_comments_and_updates_only_target_table(self):
        rewritten = UPDATE.rewrite_pins_toml(
            SAMPLE_PINS,
            {
                "marocchino_sticky_pull_request_comment": (
                    "1111111111111111111111111111111111111111",
                    "v4.1.0",
                )
            },
        )
        self.assertIn("# Header comment", rewritten)
        self.assertIn('sha = "1111111111111111111111111111111111111111"', rewritten)
        self.assertIn('ref = "v4.1.0"', rewritten)
        self.assertIn('sha = "3d3c42e5aac5ba805825da76410c181273ba90b1"', rewritten)

    def test_upgrade_release_refs_bumps_exact_and_major_tags_only(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            pins_path = Path(tmpdir) / "action-pins.toml"
            pins_path.write_text(SAMPLE_PINS, encoding="utf-8")
            pins = UPDATE.load_keyed_pins(pins_path)
            with (
                mock.patch.object(
                    UPDATE,
                    "latest_release_tag",
                    side_effect=lambda repo: {
                        "actions/checkout": "v8.0.0",
                        "Swatinem/rust-cache": "v2.9.9",
                        "marocchino/sticky-pull-request-comment": "v4.1.0",
                    }.get(repo),
                ),
                mock.patch.object(UPDATE, "tag_exists", return_value=True),
            ):
                upgraded = UPDATE.upgrade_release_refs(pins)
            self.assertEqual(upgraded["actions_checkout"]["ref"], "v8")
            self.assertEqual(upgraded["swatinem_rust_cache"]["ref"], "v2")
            self.assertEqual(upgraded["marocchino_sticky_pull_request_comment"]["ref"], "v4.1.0")
            self.assertEqual(upgraded["dtolnay_rust_toolchain"]["ref"], "stable")
            self.assertEqual(upgraded["tylerbutler_actions_trellis_release"]["ref"], "main")


if __name__ == "__main__":
    unittest.main()
