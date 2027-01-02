#!/usr/bin/env python3
"""Collect criterion estimates into a JSON report and check regression budgets (#3290).

Reads `target/criterion/<benchmark>/new/estimates.json` produced by
`cargo bench`, joins it with the committed budgets in `benches/baselines.json`,
and writes one consolidated report. Exits non-zero when a measurement exceeds
its budget by more than the configured tolerance, when a recorded budget has no
measurement, or when the baseline file is missing. Run with `--update` to
re-record the budgets after an intentional performance change; the recorded
runner and tolerance are preserved.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

DEFAULT_BASELINE = "benches/baselines.json"
DEFAULT_TOLERANCE = 0.15


def collect_estimates(criterion_dir: Path) -> dict[str, int]:
    estimates: dict[str, int] = {}
    if not criterion_dir.exists():
        return estimates
    for path in sorted(criterion_dir.rglob("estimates.json")):
        relative = path.relative_to(criterion_dir)
        if len(relative.parts) < 3 or relative.parts[-2] not in ("new", "current"):
            continue
        name = "/".join(relative.parts[:-2])
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            median = data["median"]["point_estimate"]
        except (OSError, ValueError, KeyError, TypeError) as error:
            print(f"skipping unreadable estimate {path}: {error}", file=sys.stderr)
            continue
        estimates[name] = int(round(float(median)))
    return estimates


def evaluate(
    estimates: dict[str, int], baseline: dict, tolerance_override: float | None = None
) -> dict:
    budgets = baseline.get("budgets_ns", {})
    tolerance = (
        tolerance_override
        if tolerance_override is not None
        else float(baseline.get("tolerance_ratio", DEFAULT_TOLERANCE))
    )
    results = {}
    failures = []
    for name, measured in sorted(estimates.items()):
        budget = budgets.get(name)
        if budget is None:
            results[name] = {"median_ns": measured, "budget_ns": None, "status": "new"}
            continue
        allowed = budget * (1.0 + tolerance)
        ratio = measured / budget if budget > 0 else float("inf")
        status = "ok" if measured <= allowed else "regressed"
        results[name] = {
            "median_ns": measured,
            "budget_ns": budget,
            "allowed_ns": round(allowed),
            "ratio": round(ratio, 4),
            "status": status,
        }
        if status == "regressed":
            failures.append(
                f"{name}: measured {measured} ns exceeds allowed {allowed:.0f} ns "
                f"(budget {budget} ns, tolerance {tolerance})"
            )
    missing = sorted(name for name in budgets if name not in estimates)
    return {
        "runner": baseline.get("runner", "unknown"),
        "tolerance_ratio": tolerance,
        "measurements": results,
        "missing": missing,
        "failed": failures,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--criterion-dir", default="target/criterion")
    parser.add_argument("--baseline", default=DEFAULT_BASELINE)
    parser.add_argument("--out", default="bench-report.json")
    parser.add_argument("--tolerance", type=float, default=None)
    parser.add_argument(
        "--update",
        action="store_true",
        help="record measured estimates as the new budgets",
    )
    args = parser.parse_args(argv)

    estimates = collect_estimates(Path(args.criterion_dir))
    if not estimates:
        print(
            f"bench regression: FAIL no criterion estimates under {args.criterion_dir}",
            file=sys.stderr,
        )
        return 1

    baseline_path = Path(args.baseline)
    baseline: dict = {}
    if baseline_path.exists():
        baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
    elif not args.update:
        print(
            f"bench regression: FAIL baseline not found at {baseline_path}",
            file=sys.stderr,
        )
        return 1

    if args.update:
        next_baseline = {
            "runner": baseline.get("runner", "criterion-local"),
            "tolerance_ratio": (
                args.tolerance
                if args.tolerance is not None
                else baseline.get("tolerance_ratio", DEFAULT_TOLERANCE)
            ),
            "budgets_ns": estimates,
        }
        baseline_path.parent.mkdir(parents=True, exist_ok=True)
        baseline_path.write_text(json.dumps(next_baseline, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {baseline_path} ({len(estimates)} benchmarks)")
        return 0

    report = evaluate(estimates, baseline, args.tolerance)
    out_path = Path(args.out)
    out_path.write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    for name, entry in report["measurements"].items():
        if entry["status"] == "ok":
            print(f"{name}: {entry['median_ns']} ns / {entry['budget_ns']} ns budget (ok)")
        elif entry["status"] == "new":
            print(f"{name}: {entry['median_ns']} ns (no budget recorded)")
    for name in report["missing"]:
        print(
            f"bench regression: FAIL recorded budget has no measurement: {name}",
            file=sys.stderr,
        )
    if report["failed"] or report["missing"]:
        for failure in report["failed"]:
            print(f"bench regression: FAIL {failure}", file=sys.stderr)
        return 1
    print(
        f"bench regression: PASS ({len(report['measurements'])} benchmarks, "
        f"tolerance {report['tolerance_ratio']})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
