import pathlib
import subprocess
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]


class ReviewPublisherTests(unittest.TestCase):
    def test_publisher_bounds_and_deduplicates_comments_offline(self):
        subprocess.run(
            ["node", str(ROOT / "tests" / "review_publisher.cjs")],
            cwd=ROOT,
            check=True,
        )


if __name__ == "__main__":
    unittest.main()
