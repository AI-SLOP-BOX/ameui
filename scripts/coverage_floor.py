#!/usr/bin/env python3
"""Enforce line/function coverage floors from an lcov.info report.

Usage:
    python3 scripts/coverage_floor.py lcov.info \
        --config .github/coverage-floor.json \
        --summary-json coverage-summary.json \
        --summary-md coverage-summary.md \
        --base origin/main

The script computes aggregate coverage (after configured exclusions), checks
each configured core-module floor, and optionally checks files changed against
the given base ref. It exits nonzero on any violation and writes machine- and
human-readable summaries for CI artifacts / step summaries.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path


def normalize_path(source_file: str, root: Path) -> str:
    path = source_file.strip().replace("\\", "/")
    root_s = str(root.resolve()).replace("\\", "/").rstrip("/") + "/"
    if path.startswith(root_s):
        return path[len(root_s):]
    for marker in ("/src/", "/tests/", "/crates/", "/examples/", "/fuzz/", "/scripts/"):
        index = path.rfind(marker)
        if index != -1:
            return path[index + 1:]
    return path.lstrip("/")


def parse_lcov(text: str, root: Path) -> dict[str, dict[str, int]]:
    records: dict[str, dict[str, int]] = {}
    current: dict[str, int] | None = None
    current_file: str | None = None
    for raw in text.splitlines():
        line = raw.strip()
        if line.startswith("SF:"):
            current_file = normalize_path(line[3:], root)
            current = records.setdefault(current_file, {"LF": 0, "LH": 0, "FNF": 0, "FNH": 0})
        elif line == "end_of_record":
            current = None
            current_file = None
        elif current is not None and ":" in line:
            key, value = line.split(":", 1)
            if key in ("LF", "LH", "FNF", "FNH"):
                try:
                    current[key] += int(value)
                except ValueError:
                    pass
    return records


def excluded(path: str, exclusions: list[str]) -> bool:
    return any(path == prefix.rstrip("/") or path.startswith(prefix) for prefix in exclusions)


def aggregate(records: dict[str, dict[str, int]], paths: list[str]) -> dict[str, float | int]:
    lf = sum(records[path]["LF"] for path in paths)
    lh = sum(records[path]["LH"] for path in paths)
    fnf = sum(records[path]["FNF"] for path in paths)
    fnh = sum(records[path]["FNH"] for path in paths)
    return {
        "files": len(paths),
        "lines_total": lf,
        "lines_hit": lh,
        "line_pct": round(100.0 * lh / lf, 3) if lf else 0.0,
        "functions_total": fnf,
        "functions_hit": fnh,
        "function_pct": round(100.0 * fnh / fnf, 3) if fnf else 100.0,
    }


def changed_files(base: str, root: Path) -> list[str]:
    result = subprocess.run(
        ["git", "diff", "--name-only", f"{base}...HEAD"],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(f"git diff against {base} failed: {result.stderr.strip()}")
    return [line.strip() for line in result.stdout.splitlines() if line.strip()]


def check_floor(
    label: str,
    metrics: dict[str, float | int],
    line_floor: float,
    function_floor: float,
    failures: list[str],
) -> None:
    if metrics["lines_total"]:
        if metrics["line_pct"] < line_floor:
            failures.append(
                f"{label}: line coverage {metrics['line_pct']:.2f}% < floor {line_floor:.2f}%"
            )
    elif line_floor > 0:
        failures.append(f"{label}: no line coverage records found")
    if metrics["functions_total"]:
        if metrics["function_pct"] < function_floor:
            failures.append(
                f"{label}: function coverage {metrics['function_pct']:.2f}% < floor {function_floor:.2f}%"
            )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lcov", help="path to lcov.info")
    parser.add_argument("--config", default=".github/coverage-floor.json")
    parser.add_argument("--summary-json")
    parser.add_argument("--summary-md")
    parser.add_argument("--base", help="base git ref for changed-file floor (e.g. origin/main)")
    parser.add_argument("--root", default=".")
    args = parser.parse_args()

    root = Path(args.root).resolve()
    config = json.loads(Path(args.config).read_text(encoding="utf-8"))
    exclusions = config.get("exclude", [])
    records = parse_lcov(Path(args.lcov).read_text(encoding="utf-8"), root)
    included = sorted(path for path in records if not excluded(path, exclusions))

    failures: list[str] = []
    overall = aggregate(records, included)
    check_floor(
        "overall",
        overall,
        config["overall_line_floor_pct"],
        config["overall_function_floor_pct"],
        failures,
    )

    core_results = {}
    for prefix, floors in config.get("core_modules", {}).items():
        paths = [path for path in included if path.startswith(prefix)]
        metrics = aggregate(records, paths)
        core_results[prefix] = metrics
        check_floor(
            f"core module {prefix}",
            metrics,
            floors["line_floor_pct"],
            floors["function_floor_pct"],
            failures,
        )

    changed_results = {}
    if args.base:
        minimum_lines = int(config.get("minimum_changed_file_lines", 20))
        changed_line_floor = float(config["changed_file_line_floor_pct"])
        changed_function_floor = float(config.get("changed_file_function_floor_pct", 0.0))
        for path in changed_files(args.base, root):
            if not path.startswith("src/") or not path.endswith(".rs"):
                continue
            if excluded(path, exclusions):
                continue
            if path not in records:
                failures.append(f"changed file {path}: missing from coverage report")
                continue
            metrics = aggregate(records, [path])
            if metrics["lines_total"] < minimum_lines:
                continue
            changed_results[path] = metrics
            check_floor(
                f"changed file {path}",
                metrics,
                changed_line_floor,
                changed_function_floor,
                failures,
            )

    summary = {
        "passed": not failures,
        "overall": overall,
        "core_modules": core_results,
        "changed_files": changed_results,
        "failures": failures,
    }
    if args.summary_json:
        Path(args.summary_json).write_text(
            json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    lines = [
        "## Coverage floor gate",
        "",
        f"**Result: {'PASS' if not failures else 'FAIL'}**",
        "",
        f"- Overall lines: {overall['lines_hit']}/{overall['lines_total']} ({overall['line_pct']:.2f}%, floor {config['overall_line_floor_pct']:.2f}%)",
        f"- Overall functions: {overall['functions_hit']}/{overall['functions_total']} ({overall['function_pct']:.2f}%, floor {config['overall_function_floor_pct']:.2f}%)",
    ]
    if core_results:
        lines.extend(["", "| Core module | Lines | Line % | Functions | Function % |", "| --- | ---: | ---: | ---: | ---: |"])
        for prefix, metrics in core_results.items():
            lines.append(
                f"| `{prefix}` | {metrics['lines_hit']}/{metrics['lines_total']} | {metrics['line_pct']:.2f}% | "
                f"{metrics['functions_hit']}/{metrics['functions_total']} | {metrics['function_pct']:.2f}% |"
            )
    if changed_results:
        lines.extend(["", "| Changed file | Lines | Line % | Functions | Function % |", "| --- | ---: | ---: | ---: | ---: |"])
        for path, metrics in sorted(changed_results.items()):
            lines.append(
                f"| `{path}` | {metrics['lines_hit']}/{metrics['lines_total']} | {metrics['line_pct']:.2f}% | "
                f"{metrics['functions_hit']}/{metrics['functions_total']} | {metrics['function_pct']:.2f}% |"
            )
    if failures:
        lines.extend(["", "### Failures", ""])
        lines.extend(f"- {failure}" for failure in failures)
    markdown = "\n".join(lines) + "\n"
    if args.summary_md:
        Path(args.summary_md).write_text(markdown, encoding="utf-8")
    print(markdown)
    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary:
        with open(step_summary, "a", encoding="utf-8") as handle:
            handle.write(markdown)
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
