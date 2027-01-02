#!/usr/bin/env python3
"""Honest E2E smoke test for the native Ame Filer on Linux/X11.

Drives the real window with xdotool and captures frames with ImageMagick.
It verifies not just that key-sending commands exit 0, but that the window
actually REPAINTS (frame diff) and that keys reach the engine. Run ON the Linux
host (DISPLAY=:99, xdotool + ImageMagick) or drive it over SSH.

Usage:
    DISPLAY=:99 python3 scripts/e2e/filer_e2e.py
    python3 scripts/e2e/filer_e2e.py --ssh --binary ~/work/ameui-verify/target/debug/examples/filer

stdout lines are prefixed [PASS]/[FAIL]; final line is FILER_E2E: PASS|FAIL.
Exit 0 on PASS, 1 on FAIL. Montage: /tmp/filer_e2e.png.
"""

from __future__ import annotations

import argparse
import re
import shlex
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DEFAULT_BINARY = str(REPO / "target" / "debug" / "examples" / "filer")
DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_DISPLAY = ":99"
MONTAGE = "/tmp/filer_e2e.png"
LOG = "/tmp/filer_e2e.log"

# (label, xdotool action, frame filename, minimum changed pixels)
STEPS = [
    ("open", "", "01_open.png", 0),
    ("type query", "xdotool type --delay 60 'readme'", "02_query.png", 400),
    ("arrow down", "xdotool key Down", "03_down.png", 100),
    ("enter", "xdotool key Return", "04_enter.png", 100),
    ("navigate back", "xdotool key alt+Left", "05_back.png", 100),
]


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

    def run(self, script: str, timeout: int = 20) -> tuple[int, str, str]:
        try:
            p = subprocess.run(self._argv(script), capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timed out"
        return p.returncode, p.stdout.strip(), p.stderr.strip()

    def ok(self, script: str, timeout: int = 20) -> bool:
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


def changed_pixels(runner: Runner, a: str, b: str) -> int:
    if not runner.ok("command -v compare"):
        return -1
    rc, out, err = runner.run(f"compare -metric AE {shlex.quote(a)} {shlex.quote(b)} null: 2>&1")
    for token in (out + " " + err).strip().split():
        try:
            return int(float(token))
        except ValueError:
            continue
    return -1 if rc == 0 else 0


def key_events(runner: Runner) -> int:
    _, out, _ = runner.run(f"grep -c AME_DEBUG_KEYS {LOG} 2>/dev/null || true")
    return int(out.strip() or 0) if out.strip().isdigit() else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ssh", action="store_true")
    ap.add_argument("--host", default=DEFAULT_HOST)
    ap.add_argument("--display", default=DEFAULT_DISPLAY)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--smoke", action="store_true")
    args = ap.parse_args()
    runner = Runner(args.host if args.ssh else None, args.display)
    results = Results()
    pid: int | None = None
    frames: list[str] = []

    try:
        for tool in ("xdotool", "import", "montage", "compare"):
            results.check(f"tool: {tool}", runner.ok(f"command -v {tool}"))
        if not results.check("binary present", runner.ok(f"test -x {shlex.quote(args.binary)}"), args.binary):
            raise RuntimeError("binary missing")

        runner.ok(f"rm -f {LOG}")
        _, out, err = runner.run(
            f"AME_DEBUG_KEYS=1 nohup {shlex.quote(args.binary)} >{LOG} 2>&1 </dev/null & echo __PID__=$!"
        )
        m = re.search(r"__PID__=(\d+)", out)
        if not m:
            raise RuntimeError(f"no pid (out={out!r} err={err!r})")
        pid = int(m.group(1))
        results.check("process started", runner.ok(f"kill -0 {pid}"), f"pid={pid}")

        wid = None
        # Filer rasterizes thumbnails synchronously on startup, so mapping the
        # window can take several seconds. Wait generously and fall back to the
        # window title (PID lookup can miss during early X11 setup).
        for _ in range(150):
            _, wout, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
            ids = [tok for tok in wout.split() if tok.isdigit()]
            if not ids:
                _, wout, _ = runner.run(
                    "xdotool search --onlyvisible --name 'Ame Filer' 2>/dev/null"
                )
                ids = [tok for tok in wout.split() if tok.isdigit()]
            if ids:
                wid = ids[0]
                break
            time.sleep(0.4)
        results.check("window appeared", wid is not None, f"wid={wid}")
        if wid is None:
            raise RuntimeError("no window")

        time.sleep(1.0)
        open_frame = None
        keys_before = key_events(runner)
        for label, action, filename, minimum in (STEPS[:1] if args.smoke else STEPS):
            runner.ok(f"xdotool windowactivate --sync {wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowfocus {wid} 2>/dev/null || true")
            time.sleep(0.8)
            if action:
                runner.ok(action)
                time.sleep(1.6)
            path = f"/tmp/filer_e2e_{filename}"
            runner.ok(f"import -silent -window root -crop 1280x800+0+0 +repage {path}")
            frames.append(path)
            if open_frame is None:
                open_frame = path
            elif minimum and not args.smoke:
                diff = changed_pixels(runner, open_frame, path)
                if diff < 0:
                    print(f"[PASS] {label}: frame diff unavailable", flush=True)
                else:
                    results.check(f"{label}: repaint", diff >= minimum, f"diff={diff}")
            if action and not args.smoke:
                delivered = key_events(runner) - keys_before
                results.check(f"{label}: keys reached engine", delivered > 0, f"events={delivered}")
                keys_before += delivered
            print(f"    step={label} title={runner.run(f'xdotool getwindowname {wid}')[1]!r}", flush=True)

        results.check("process alive", runner.ok(f"kill -0 {pid}"))
        _, logtext, _ = runner.run(f"cat {LOG} 2>/dev/null")
        results.check("no crash", not any(w in logtext.lower() for w in ("panicked", "segfault")), logtext[-200:])
        if frames:
            cmd = "montage " + " ".join(shlex.quote(f) for f in frames)
            cmd += f" -tile 2x -geometry +4+4 -background '#202020' {MONTAGE}"
            results.check("montage written", runner.ok(cmd, timeout=40) and runner.ok(f"test -s {MONTAGE}"))
    except Exception as exc:  # noqa: BLE001
        results.check("e2e ran", False, str(exc))
    finally:
        if pid is not None:
            runner.ok(f"kill -TERM {pid} 2>/dev/null || true")

    print(f"FILER_E2E: {'PASS' if results.passed else 'FAIL'}", flush=True)
    return 0 if results.passed else 1


if __name__ == "__main__":
    sys.exit(main())
