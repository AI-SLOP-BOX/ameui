#!/usr/bin/env python3
"""Honest real-pixel E2E for AmeUI's STANDARD look (no app-specific theme).

Renders a pure-default `.ame` example (no `theme` override — so it uses
`Theme::default()`, the Linear inverse-token light palette) offscreen through
the production engine, then measures the actual PNG pixels. It guards the two
things the user explicitly demanded about AmeUI's standard look:

  * no orange anywhere ("オレンジとかアホやしな") — the built-in icons and the
    default accent use the modern shared azure accent (#0277B5 light);
  * a real, perceptible accent and readable ink — the standard theme is not a
    washed-out grey placeholder.

No mocks: the frame comes from `render_ame`, which builds the same view tree
and draws it through wgpu/Vello that a native window uses. Run ON the Linux
host or drive it over SSH.

Usage:
    python3 scripts/e2e/standard_visual_e2e.py --ssh \
        --binary /home/aislopbox/work/ameui-verify/target/debug/examples/render_ame

stdout lines are [PASS]/[FAIL]/[INFO]; final line is
STANDARD_VISUAL_E2E: PASS|FAIL. Exit 0 on PASS, 1 on FAIL.
"""

from __future__ import annotations

import argparse
import re
import shlex
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DEFAULT_BINARY = str(REPO / "target" / "debug" / "examples" / "render_ame")
DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_AME = "examples/settings_row.ame"
FRAME = "/tmp/standard_visual_e2e.png"

HIST_LINE = re.compile(r"^\s*(\d+):\s*\(\s*(\d+),\s*(\d+),\s*(\d+)(?:\s*,\s*(\d+))?\)")


class Runner:
    def __init__(self, host: str | None) -> None:
        self.host = host

    def _argv(self, script: str) -> list[str]:
        if self.host:
            return [
                "ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=12",
                "-o", "StrictHostKeyChecking=accept-new", self.host,
                "bash -lc " + shlex.quote(script),
            ]
        return ["bash", "-lc", script]

    def run(self, script: str, timeout: int = 90) -> tuple[int, str, str]:
        try:
            p = subprocess.run(self._argv(script), capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timed out"
        return p.returncode, p.stdout.strip(), p.stderr.strip()

    def ok(self, script: str, timeout: int = 90) -> bool:
        return self.run(script, timeout)[0] == 0


class Results:
    def __init__(self) -> None:
        self.passed = True

    def check(self, label: str, cond: bool, detail: str = "") -> bool:
        line = f"[{'PASS' if cond else 'FAIL'}] {label}"
        if detail:
            line += f" -- {detail}"
        print(line, flush=True)
        if not cond:
            self.passed = False
        return cond

    def info(self, label: str, detail: str) -> None:
        print(f"[INFO] {label} -- {detail}", flush=True)


def histogram(runner: Runner, frame: str) -> list[tuple[int, int, int, int]]:
    _, out, _ = runner.run(f"convert {shlex.quote(frame)} -format %c histogram:info:-", timeout=60)
    pixels: list[tuple[int, int, int, int]] = []
    for line in out.splitlines():
        m = HIST_LINE.match(line)
        if m:
            pixels.append((int(m.group(1)), int(m.group(2)), int(m.group(3)), int(m.group(4))))
    return pixels


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--local", action="store_true", help="drive this Linux host directly")
    ap.add_argument("--ssh", action="store_true", help="drive the Linux host over SSH")
    ap.add_argument("--host", default=DEFAULT_HOST)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--ame", default=DEFAULT_AME)
    ap.add_argument(
        "--cwd", default=str(REPO), help="repo root on the target host (for --ssh)"
    )
    args = ap.parse_args()
    runner = Runner(args.host if args.ssh else None)
    results = Results()

    for tool in ("convert",):
        results.check(f"tool: {tool}", runner.ok(f"command -v {tool}"))
    if not results.check("binary present", runner.ok(f"test -x {shlex.quote(args.binary)}"), args.binary):
        print("STANDARD_VISUAL_E2E: FAIL")
        return 1

    q = shlex.quote
    rc, out, err = runner.run(
        f"cd {q(args.cwd)} && {q(args.binary)} {q(args.ame)} {q(FRAME)} 900 620", timeout=120
    )
    if not results.check(
        "standard frame rendered", rc == 0 and runner.ok(f"test -s {q(FRAME)}"),
        (out or err)[-160:],
    ):
        print("STANDARD_VISUAL_E2E: FAIL")
        return 1

    data = histogram(runner, FRAME)
    total = sum(count for count, *_ in data)
    results.check("histogram non-empty", total >= 100_000, f"{total} px")

    # Orange family: the exact rejected brand hues plus the general warm band.
    orange = sum(
        count for count, r, g, b in data
        if (r > 180 and 90 <= g <= 170 and b < 90)
        or (r > 225 and 120 <= g <= 165 and b < 70)
    )
    results.check("no orange in standard look", orange == 0, f"orange px={orange}")

    # Modern azure accent #0277b5 (2,119,181) with a tolerant antialias band.
    accent = sum(
        count for count, r, g, b in data
        if r <= 160 and 85 <= g <= 205 and 130 <= b <= 245
        and b > g + 15 and g > r + 30
    )
    results.check("shared accent perceptible", accent >= 400, f"accent px={accent}")

    # Readable ink: a meaningful number of near-black text pixels on the light canvas.
    ink = sum(count for count, r, g, b in data if r < 80 and g < 80 and b < 90)
    results.check("readable ink present", ink >= 2000, f"ink px={ink}")

    results.info("frame", FRAME)
    print("STANDARD_VISUAL_E2E: PASS" if results.passed else "STANDARD_VISUAL_E2E: FAIL")
    return 0 if results.passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
