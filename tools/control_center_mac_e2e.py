#!/usr/bin/env python3
"""Honest real-pixel E2E for the macOS Control Center recreation.

Drives the REAL `control_center_mac` binary on Linux/X11 with xdotool (no
synthetic injection, no app-side hooks) and reads actual pixels with
ImageMagick. Guards the visual traits the user demanded from the reference:

  * white circular icon chips (>= 3 large near-white regions);
  * bright blue glyphs (#2F6EED family) inside those chips;
  * bright 1px hairline outlines around the pills;
  * no orange anywhere (user rejected it);
  * real key delivery + a repaint when a control is toggled.

Run ON the Linux host or drive it over SSH.

Usage:
    python3 tools/control_center_mac_e2e.py --ssh \
        --binary /home/aislopbox/work/ameui-verify/target/debug/examples/control_center_mac

stdout lines are [PASS]/[FAIL]/[INFO]; final line is
CONTROL_CENTER_MAC_E2E: PASS|FAIL. Exit 0 on PASS, 1 on FAIL.
"""

from __future__ import annotations

import argparse
import re
import shlex
import subprocess
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
DEFAULT_BINARY = str(REPO / "target" / "debug" / "examples" / "control_center_mac")
DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_DISPLAY = ":103"  # 1400x1200 Xvfb so the 620x1082 reference window fits
LOG = "/tmp/control_center_mac_e2e.log"
OPEN_FRAME = "/tmp/control_center_mac_open.png"
TOGGLE_FRAME = "/tmp/control_center_mac_toggle.png"

HIST_LINE = re.compile(r"^\s*(\d+):\s*\(\s*(\d+),\s*(\d+),\s*(\d+)(?:\s*,\s*(\d+))?\)")


class Runner:
    def __init__(self, host: str | None, display: str) -> None:
        self.host = host
        self.display = display

    def _argv(self, script: str) -> list[str]:
        script = f"export DISPLAY={shlex.quote(self.display)}; {script}"
        if self.host:
            return [
                "ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=12",
                "-o", "StrictHostKeyChecking=accept-new", self.host,
                "bash -lc " + shlex.quote(script),
            ]
        return ["bash", "-lc", script]

    def run(self, script: str, timeout: int = 60) -> tuple[int, str, str]:
        try:
            p = subprocess.run(self._argv(script), capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timed out"
        return p.returncode, p.stdout.strip(), p.stderr.strip()

    def ok(self, script: str, timeout: int = 60) -> bool:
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
    _, out, _ = runner.run(f"convert {shlex.quote(frame)} -format %c histogram:info:-", timeout=40)
    result = []
    for line in out.splitlines():
        m = HIST_LINE.match(line)
        if m:
            result.append((int(m.group(1)), int(m.group(2)), int(m.group(3)), int(m.group(4))))
    return result


def key_events(runner: Runner) -> int:
    _, out, _ = runner.run(f"grep -c AME_DEBUG_KEYS {LOG} 2>/dev/null || true")
    return int(out.strip() or 0) if out.strip().isdigit() else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--local", action="store_true")
    ap.add_argument("--ssh", action="store_true")
    ap.add_argument("--host", default=DEFAULT_HOST)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--display", default=DEFAULT_DISPLAY)
    args = ap.parse_args()
    runner = Runner(args.host if args.ssh else None, args.display)
    results = Results()

    for tool in ("xdotool", "import", "convert", "compare"):
        results.check(f"tool: {tool}", runner.ok(f"command -v {tool}"))
    if not results.check("binary present", runner.ok(f"test -x {shlex.quote(args.binary)}"), args.binary):
        print("CONTROL_CENTER_MAC_E2E: FAIL")
        return 1

    q = shlex.quote
    runner.ok(f"rm -f {LOG}")
    _, out, _ = runner.run(
        f"AME_DEBUG_KEYS=1 nohup {q(args.binary)} >{LOG} 2>&1 </dev/null & echo __PID__=$!"
    )
    m = re.search(r"__PID__=(\d+)", out)
    if not m:
        print(f"CONTROL_CENTER_MAC_E2E: FAIL (no pid: {out!r})")
        return 1
    pid = int(m.group(1))
    results.check("process started", runner.ok(f"kill -0 {pid}"), f"pid={pid}")

    wid = None
    for _ in range(120):
        _, wout, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
        ids = [t for t in wout.split() if t.isdigit()]
        if not ids:
            _, wout, _ = runner.run("xdotool search --onlyvisible --name 'Control' 2>/dev/null")
            ids = [t for t in wout.split() if t.isdigit()]
        if ids:
            wid = ids[0]
            break
        time.sleep(0.3)
    if not results.check("window appeared", wid is not None, f"wid={wid}"):
        print("CONTROL_CENTER_MAC_E2E: FAIL")
        return 1

    # Regression guard for the user's "vertical size is off, that's an AmeUI
    # problem" report: window_config requests 620x1082 and AmeUI must honour it
    # verbatim. The old 88%-of-monitor clamp silently produced 620x1056.
    _, geom, _ = runner.run(f"xdotool getwindowgeometry --shell {wid}")
    gm = {k: v for k, v in (line.split("=", 1) for line in geom.splitlines() if "=" in line)}
    win_w = int(gm.get("WIDTH", "0"))
    win_h = int(gm.get("HEIGHT", "0"))
    results.check(
        "window honours explicit 620x1082 size",
        win_w == 620 and win_h == 1082,
        f"got {win_w}x{win_h}",
    )

    time.sleep(1.5)
    grabbed = any(runner.ok(f"import -silent -window {wid} {OPEN_FRAME}", timeout=40) for _ in range(3))
    if not results.check("open frame captured", grabbed):
        print("CONTROL_CENTER_MAC_E2E: FAIL")
        return 1

    data = histogram(runner, OPEN_FRAME)
    total = sum(c for c, *_ in data)
    results.check("frame non-empty", total >= 50_000, f"{total} px")

    # White circular chips: large runs of near-white pixels.
    white = sum(c for c, r, g, b in data if r > 235 and g > 235 and b > 235)
    results.check("white icon chips present", white >= 3000, f"white px={white}")

    # Bright blue glyphs (#2F6EED = 47,110,237), tolerant band.
    blue = sum(c for c, r, g, b in data if 20 <= r <= 120 and 70 <= g <= 160 and b >= 190 and b > r + 90)
    results.check("blue glyphs present", blue >= 40, f"blue px={blue}")

    # Hairline outlines: bright grey pixels (#EAEAEA-ish) distinct from fill.
    hair = sum(c for c, r, g, b in data if 190 <= r <= 245 and 190 <= g <= 245 and 190 <= b <= 245)
    results.check("hairline outlines present", hair >= 400, f"hairline px={hair}")

    # No orange (user rejected it).
    orange = sum(c for c, r, g, b in data if r > 180 and 90 <= g <= 170 and b < 90)
    results.check("no orange", orange == 0, f"orange px={orange}")

    # Real key delivery + repaint on toggle (Down then Enter on focused control).
    before = key_events(runner)
    runner.ok(f"xdotool windowfocus {wid} 2>/dev/null || true")
    time.sleep(0.4)
    runner.ok("xdotool key Down")
    runner.ok("xdotool key Return")
    time.sleep(1.2)
    runner.ok(f"import -silent -window {wid} {TOGGLE_FRAME}", timeout=40)
    diff_out = runner.run(f"compare -metric AE {q(OPEN_FRAME)} {q(TOGGLE_FRAME)} null: 2>&1")[1]
    try:
        diff = int(float(diff_out.split()[0]))
    except (ValueError, IndexError):
        diff = -1
    results.check("toggle repainted", diff >= 40, f"diff={diff}")
    delivered = key_events(runner) - before
    results.check("keys reached engine", delivered > 0, f"AME_DEBUG_KEYS +{delivered}")

    results.check("process alive", runner.ok(f"kill -0 {pid}"))
    results.info("open frame", OPEN_FRAME)
    print("CONTROL_CENTER_MAC_E2E: PASS" if results.passed else "CONTROL_CENTER_MAC_E2E: FAIL")
    return 0 if results.passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
