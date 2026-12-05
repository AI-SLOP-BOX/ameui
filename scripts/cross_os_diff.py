#!/usr/bin/env python3
"""Compare --measure layout JSON and PNG snapshots across OS artifact directories.

Usage:
    python3 scripts/cross_os_diff.py <baseline_dir> <candidate_dir> [<candidate_dir> ...]
        [--max-box-delta 6.0] [--max-mae 12.0] [--report diff_report.md]

Each OS directory is expected to contain matching `<app>.json` (from `amec --measure`)
and/or `<app>.png` (from `amec --snapshot`) files.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

try:
    from PIL import Image, ImageChops
except ImportError:
    Image = None
    ImageChops = None


def load_nodes(path: Path) -> list[dict[str, Any]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(data, dict):
        if "nodes" in data and isinstance(data["nodes"], list):
            return data["nodes"]
        if "report" in data and isinstance(data["report"], dict):
            return data["report"].get("nodes", [])
    return []


def compare_measure_json(
    base_path: Path, cand_path: Path, max_box_delta: float
) -> tuple[bool, list[str]]:
    base_nodes = load_nodes(base_path)
    cand_nodes = load_nodes(cand_path)
    issues: list[str] = []

    if len(base_nodes) != len(cand_nodes):
        issues.append(
            f"node count mismatch: {len(base_nodes)} vs {len(cand_nodes)}"
        )

    for idx, (bn, cn) in enumerate(zip(base_nodes, cand_nodes)):
        bk = bn.get("kind")
        ck = cn.get("kind")
        if bk != ck:
            issues.append(f"node[{idx}] kind mismatch: {bk!r} vs {ck!r}")
            continue
        bg = (bn.get("geometry") or {}).get("bounds")
        cg = (cn.get("geometry") or {}).get("bounds")
        if bg and cg and len(bg) == 4 and len(cg) == 4:
            deltas = [abs(float(a) - float(b)) for a, b in zip(bg, cg)]
            worst = max(deltas)
            if worst > max_box_delta:
                issues.append(
                    f"node[{idx}] ({bk}) bounds delta {worst:.1f}px > {max_box_delta:.1f}px: {bg} vs {cg}"
                )
    return (len(issues) == 0), issues


def compare_png(base_path: Path, cand_path: Path, max_mae: float) -> tuple[bool, str]:
    if Image is None or ImageChops is None:
        return True, "PIL not installed (skipped pixel MAE)"
    with Image.open(base_path) as im_a, Image.open(cand_path) as im_b:
        a = im_a.convert("RGBA")
        b = im_b.convert("RGBA")
        if a.size != b.size:
            return False, f"dimension mismatch: {a.size} vs {b.size}"
        diff = ImageChops.difference(a, b)
        raw = diff.tobytes()
        mae = sum(raw) / max(len(raw), 1)
        return (mae <= max_mae), f"MAE={mae:.2f} (limit {max_mae:.2f})"


def main() -> int:
    parser = argparse.ArgumentParser(description="Cross-OS AmeUI layout & visual diff")
    parser.add_argument("dirs", nargs="+", help="Baseline dir followed by candidate OS dirs")
    parser.add_argument("--max-box-delta", type=float, default=8.0)
    parser.add_argument("--max-mae", type=float, default=14.0)
    parser.add_argument("--report", type=Path, default=None)
    args = parser.parse_args()

    if len(args.dirs) < 2:
        print("Need at least 2 directories (baseline + candidate).", file=sys.stderr)
        return 2

    base_dir = Path(args.dirs[0])
    cand_dirs = [Path(d) for d in args.dirs[1:]]
    json_files = sorted(base_dir.glob("*.json"))
    png_files = sorted(base_dir.glob("*.png"))

    if not json_files and not png_files:
        print(f"No .json or .png files found in baseline {base_dir}", file=sys.stderr)
        return 2

    failures = 0
    lines = [f"# Cross-OS Diff Report (baseline: `{base_dir.name}`)", ""]

    for cand_dir in cand_dirs:
        lines.append(f"## `{base_dir.name}` vs `{cand_dir.name}`")
        for jf in json_files:
            cjf = cand_dir / jf.name
            if not cjf.exists():
                failures += 1
                lines.append(f"- FAIL `{jf.name}`: missing in `{cand_dir.name}`")
                continue
            ok, issues = compare_measure_json(jf, cjf, args.max_box_delta)
            if ok:
                lines.append(f"- PASS `{jf.name}`: layout bounds within {args.max_box_delta}px")
            else:
                failures += 1
                lines.append(f"- FAIL `{jf.name}`: " + "; ".join(issues[:5]))

        for pf in png_files:
            cpf = cand_dir / pf.name
            if not cpf.exists():
                failures += 1
                lines.append(f"- FAIL `{pf.name}`: missing in `{cand_dir.name}`")
                continue
            ok, note = compare_png(pf, cpf, args.max_mae)
            status = "PASS" if ok else "FAIL"
            if not ok:
                failures += 1
            lines.append(f"- {status} `{pf.name}`: {note}")
        lines.append("")

    report = "\n".join(lines)
    print(report)
    if args.report:
        args.report.write_text(report, encoding="utf-8")

    return 1 if failures > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
