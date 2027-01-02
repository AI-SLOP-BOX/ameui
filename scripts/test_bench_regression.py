import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import bench_regression as regression


class BenchRegressionTests(unittest.TestCase):
    def write_estimate(self, root: Path, name: str, median_ns: float) -> None:
        path = root / name / "new" / "estimates.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(
            json.dumps({"median": {"point_estimate": median_ns}}), encoding="utf-8"
        )

    def test_collects_and_compares_against_budgets(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            criterion = root / "criterion"
            self.write_estimate(criterion, "parser/single_file/small", 1_000.0)
            self.write_estimate(criterion, "layout/flat_list_1000", 9_000.0)
            estimates = regression.collect_estimates(criterion)
            self.assertEqual(
                estimates,
                {"parser/single_file/small": 1_000, "layout/flat_list_1000": 9_000},
            )
            baseline = {
                "runner": "test",
                "tolerance_ratio": 0.15,
                "budgets_ns": {
                    "parser/single_file/small": 1_000,
                    "layout/flat_list_1000": 5_000,
                },
            }
            report = regression.evaluate(estimates, baseline)
            self.assertEqual(
                report["measurements"]["parser/single_file/small"]["status"], "ok"
            )
            self.assertEqual(
                report["measurements"]["layout/flat_list_1000"]["status"], "regressed"
            )
            self.assertEqual(len(report["failed"]), 1)

    def test_cli_update_then_check(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            criterion = root / "criterion"
            self.write_estimate(criterion, "layout/flat_list_1000", 2_000.0)
            baseline = root / "baselines.json"
            out = root / "report.json"
            args = [
                "--criterion-dir",
                str(criterion),
                "--baseline",
                str(baseline),
                "--out",
                str(out),
            ]
            self.assertEqual(regression.main(args + ["--update"]), 0)
            self.assertEqual(regression.main(args), 0)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(
                report["measurements"]["layout/flat_list_1000"]["status"], "ok"
            )
            self.write_estimate(criterion, "layout/flat_list_1000", 9_000.0)
            self.assertEqual(regression.main(args), 1)

    def test_update_preserves_runner_and_tolerance(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            criterion = root / "criterion"
            self.write_estimate(criterion, "layout/flat_list_1000", 2_000.0)
            baseline = root / "baselines.json"
            baseline.write_text(
                json.dumps(
                    {
                        "runner": "pinned-runner",
                        "tolerance_ratio": 0.5,
                        "budgets_ns": {"layout/flat_list_1000": 1_000},
                    }
                ),
                encoding="utf-8",
            )
            out = root / "report.json"
            args = [
                "--criterion-dir",
                str(criterion),
                "--baseline",
                str(baseline),
                "--out",
                str(out),
                "--update",
            ]
            self.assertEqual(regression.main(args), 0)
            updated = json.loads(baseline.read_text(encoding="utf-8"))
            self.assertEqual(updated["runner"], "pinned-runner")
            self.assertEqual(updated["tolerance_ratio"], 0.5)

    def test_missing_baseline_file_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            criterion = root / "criterion"
            self.write_estimate(criterion, "layout/flat_list_1000", 2_000.0)
            self.assertEqual(
                regression.main(
                    [
                        "--criterion-dir",
                        str(criterion),
                        "--baseline",
                        str(root / "missing.json"),
                        "--out",
                        str(root / "report.json"),
                    ]
                ),
                1,
            )

    def test_unmeasured_recorded_budget_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            criterion = root / "criterion"
            self.write_estimate(criterion, "layout/flat_list_1000", 2_000.0)
            baseline = root / "baselines.json"
            baseline.write_text(
                json.dumps(
                    {
                        "runner": "test",
                        "tolerance_ratio": 0.15,
                        "budgets_ns": {
                            "layout/flat_list_1000": 5_000,
                            "layout/renamed_benchmark": 1_000,
                        },
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(
                regression.main(
                    [
                        "--criterion-dir",
                        str(criterion),
                        "--baseline",
                        str(baseline),
                        "--out",
                        str(root / "report.json"),
                    ]
                ),
                1,
            )

    def test_missing_estimates_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.assertEqual(
                regression.main(
                    [
                        "--criterion-dir",
                        str(root / "nope"),
                        "--baseline",
                        str(root / "baselines.json"),
                        "--out",
                        str(root / "report.json"),
                    ]
                ),
                1,
            )


if __name__ == "__main__":
    unittest.main()
