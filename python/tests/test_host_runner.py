import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "examples"))

from host_runner import host_command  # noqa: E402


class HostRunnerTests(unittest.TestCase):
    def test_uses_built_debug_host_without_cargo(self):
        name = "json_host.exe" if os.name == "nt" else "json_host"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            executable = root / "target" / "debug" / "examples" / name
            executable.parent.mkdir(parents=True)
            executable.touch()
            with patch.dict(os.environ, {"AME_UI_PROFILE": "debug"}, clear=False):
                with patch.dict(os.environ, {"AME_UI_HOST": ""}):
                    self.assertEqual(host_command(root), [str(executable)])

    def test_environment_override_has_priority(self):
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "host"
            executable.touch()
            with patch.dict(os.environ, {"AME_UI_HOST": str(executable)}):
                self.assertEqual(host_command(Path("missing")), [str(executable)])

    def test_missing_host_explains_build_and_override(self):
        with tempfile.TemporaryDirectory() as directory:
            with patch.dict(os.environ, {"AME_UI_HOST": "", "AME_UI_PROFILE": "debug"}):
                with self.assertRaisesRegex(FileNotFoundError, "cargo build --example json_host"):
                    host_command(Path(directory))


if __name__ == "__main__":
    unittest.main()
