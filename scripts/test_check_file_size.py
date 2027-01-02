import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_file_size as checker


class FileSizeBudgetTests(unittest.TestCase):
    def make_tree(self, root: Path, files: dict[str, int]) -> None:
        for rel, lines in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("\n".join(f"// line {index}" for index in range(lines)) + "\n")

    def test_reports_warn_and_fail_buckets(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.make_tree(
                root,
                {
                    "src/small.rs": 20,
                    "src/big.rs": 950,
                    "src/huge.rs": 1300,
                    "src/bin/tool/part01.rs": 100,
                },
            )
            warnings, failures = checker.check(root, warn=800, fail=1200)
            self.assertEqual([rel for rel, _ in warnings], ["src/big.rs"])
            self.assertEqual([rel for rel, _ in failures], ["src/huge.rs"])

    def test_ignores_test_only_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.make_tree(
                root,
                {
                    "src/tests/big_test.rs": 5000,
                    "src/foo_tests.rs": 5000,
                    "src/tests.rs": 5000,
                    "crates/demo/src/lib.rs": 5000,
                },
            )
            warnings, failures = checker.check(root, warn=800, fail=1200)
            self.assertEqual(warnings, [])
            self.assertEqual([rel for rel, _ in failures], ["crates/demo/src/lib.rs"])

    def test_cli_exit_codes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.make_tree(root, {"src/ok.rs": 10})
            self.assertEqual(checker.main(["--root", str(root)]), 0)
            self.make_tree(root, {"src/over.rs": 1300})
            self.assertEqual(checker.main(["--root", str(root)]), 1)

    def test_warning_ratchet_ceiling(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.make_tree(
                root,
                {"src/one.rs": 850, "src/two.rs": 900},
            )
            warnings, failures = checker.check(root, warn=800, fail=1200)
            self.assertEqual(len(warnings), 2)
            self.assertEqual(failures, [])
            self.assertEqual(
                checker.main(["--root", str(root), "--max-warnings", "2"]), 0
            )
            self.assertEqual(
                checker.main(["--root", str(root), "--max-warnings", "1"]), 1
            )


if __name__ == "__main__":
    unittest.main()
