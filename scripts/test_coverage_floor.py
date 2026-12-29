#!/usr/bin/env python3
"""Tests for scripts/coverage_floor.py."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("coverage_floor.py")


def lcov_record(path: str, lines: int, hit: int, fnf: int, fnh: int) -> str:
    return (
        f"SF:{path}\n"
        f"LF:{lines}\nLH:{hit}\n"
        f"FNF:{fnf}\nFNH:{fnh}\n"
        "end_of_record\n"
    )


class CoverageFloorTests(unittest.TestCase):
    def run_gate(self, lcov: str, config: dict) -> tuple[subprocess.CompletedProcess, dict]:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            lcov_path = tmp_path / "lcov.info"
            config_path = tmp_path / "floor.json"
            summary_path = tmp_path / "summary.json"
            lcov_path.write_text(lcov, encoding="utf-8")
            config_path.write_text(json.dumps(config), encoding="utf-8")
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    str(lcov_path),
                    "--config",
                    str(config_path),
                    "--summary-json",
                    str(summary_path),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            summary = json.loads(summary_path.read_text(encoding="utf-8"))
            return result, summary

    def test_passes_when_floors_are_met(self) -> None:
        config = {
            "overall_line_floor_pct": 50.0,
            "overall_function_floor_pct": 50.0,
            "core_modules": {"src/lang/": {"line_floor_pct": 80.0, "function_floor_pct": 80.0}},
            "exclude": ["tests/"],
        }
        lcov = (
            lcov_record("/repo/src/lang/parser.rs", 100, 90, 10, 9)
            + lcov_record("/repo/tests/ignored.rs", 100, 0, 10, 0)
        )
        result, summary = self.run_gate(lcov, config)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(summary["passed"])
        self.assertEqual(summary["overall"]["line_pct"], 90.0)
        self.assertEqual(summary["core_modules"]["src/lang/"]["function_pct"], 90.0)

    def test_fails_overall_and_core_module_floors(self) -> None:
        config = {
            "overall_line_floor_pct": 80.0,
            "overall_function_floor_pct": 80.0,
            "core_modules": {"src/lang/": {"line_floor_pct": 95.0, "function_floor_pct": 95.0}},
            "exclude": [],
        }
        lcov = lcov_record("/repo/src/lang/parser.rs", 100, 60, 10, 6)
        result, summary = self.run_gate(lcov, config)
        self.assertEqual(result.returncode, 1)
        self.assertFalse(summary["passed"])
        joined = "\n".join(summary["failures"])
        self.assertIn("overall: line coverage 60.00% < floor 80.00%", joined)
        self.assertIn("core module src/lang/: function coverage 60.00% < floor 95.00%", joined)

    def test_missing_core_module_fails_closed(self) -> None:
        config = {
            "overall_line_floor_pct": 0.0,
            "overall_function_floor_pct": 0.0,
            "core_modules": {"src/lang/": {"line_floor_pct": 50.0, "function_floor_pct": 0.0}},
            "exclude": [],
        }
        lcov = lcov_record("/repo/src/other.rs", 10, 10, 1, 1)
        result, summary = self.run_gate(lcov, config)
        self.assertEqual(result.returncode, 1)
        self.assertIn("no line coverage records found", "\n".join(summary["failures"]))


if __name__ == "__main__":
    unittest.main()
