#!/usr/bin/env python3
"""Enforce the production Rust module file-size budget (#3108).

Scans first-party production `.rs` files under `src/` and `crates/`,
ignoring test-only files (anything under a `tests/` directory and files named
`tests.rs` or `*_tests.rs`). Files above the warning budget are reported;
files above the hard limit fail the check.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

DEFAULT_WARN = 800
DEFAULT_FAIL = 1200
# Ratcheted ceiling (#3291): initialized from the 25 warnings on main.
# Lower it whenever files are split; new PRs may not raise it.
DEFAULT_MAX_WARNINGS = 25
SCAN_ROOTS = ("src", "crates")


def is_test_file(path: Path) -> bool:
    parts = path.parts
    if "tests" in parts:
        return True
    name = path.name
    return name == "tests.rs" or name.endswith("_tests.rs")


def iter_production_files(root: Path):
    for scan_root in SCAN_ROOTS:
        base = root / scan_root
        if not base.exists():
            continue
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(root)
            if is_test_file(rel):
                continue
            yield rel, path


def count_lines(path: Path) -> int:
    return len(path.read_text(encoding="utf-8").splitlines())


def check(root: Path, warn: int, fail: int) -> tuple[list[tuple[str, int]], list[tuple[str, int]]]:
    warnings: list[tuple[str, int]] = []
    failures: list[tuple[str, int]] = []
    for rel, path in iter_production_files(root):
        lines = count_lines(path)
        if lines > fail:
            failures.append((str(rel), lines))
        elif lines > warn:
            warnings.append((str(rel), lines))
    return warnings, failures


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root to scan")
    parser.add_argument("--warn", type=int, default=DEFAULT_WARN)
    parser.add_argument("--fail", type=int, default=DEFAULT_FAIL)
    parser.add_argument(
        "--max-warnings",
        type=int,
        default=DEFAULT_MAX_WARNINGS,
        help="ratcheted ceiling for files over the soft budget (default: %(default)s)",
    )
    args = parser.parse_args(argv)

    warnings, failures = check(Path(args.root), args.warn, args.fail)
    for rel, lines in sorted(failures, key=lambda item: (-item[1], item[0])):
        print(f"FAIL {rel}: {lines} lines exceeds hard limit {args.fail}", file=sys.stderr)
    for rel, lines in sorted(warnings, key=lambda item: (-item[1], item[0])):
        print(f"WARN {rel}: {lines} lines exceeds soft budget {args.warn}")
    if failures:
        print(
            f"file-size budget: {len(failures)} file(s) over {args.fail} lines",
            file=sys.stderr,
        )
        return 1
    if len(warnings) > args.max_warnings:
        print(
            f"file-size ratchet: FAIL {len(warnings)} warning(s) over {args.warn} lines "
            f"exceeds ratcheted ceiling {args.max_warnings}; split files instead of "
            "growing the warning count",
            file=sys.stderr,
        )
        return 1
    print(
        f"file-size budget: PASS ({len(warnings)} warning(s) over {args.warn} lines, "
        f"ceiling {args.max_warnings}, hard limit {args.fail})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
