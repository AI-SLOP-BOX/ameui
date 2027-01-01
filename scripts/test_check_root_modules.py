import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_root_modules as ratchet


class RootModuleRatchetTests(unittest.TestCase):
    def test_counts_only_flat_src_entries(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src" / "nested").mkdir(parents=True)
            for name in ("lib.rs", "main.rs"):
                (root / "src" / name).write_text("")
            (root / "src" / "nested" / "deep.rs").write_text("")
            self.assertEqual(ratchet.count_root_modules(root), 2)

    def test_limit_enforced(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src").mkdir()
            for name in ("lib.rs", "main.rs", "extra.rs"):
                (root / "src" / name).write_text("")
            self.assertEqual(ratchet.main(["--root", str(root), "--limit", "3"]), 0)
            self.assertEqual(ratchet.main(["--root", str(root), "--limit", "2"]), 1)


if __name__ == "__main__":
    unittest.main()
