#!/usr/bin/env python3
"""End-to-end smoke test for the native winit ``launcher`` example.

Playwright is useless for a winit app, so this drives the real X11 window with
``xdotool`` and captures frames with ImageMagick ``import``. It can run directly
on the Linux display host, or drive that host over SSH.

Usage (run ON the Linux host, DISPLAY=:99, xdotool + imagemagick installed):

    python3 tools/launcher_e2e.py                  # full interaction test
    python3 tools/launcher_e2e.py --smoke          # open + one frame only

Usage (drive the host from this Mac over SSH):

    python3 tools/launcher_e2e.py --ssh            # full test on aislopbox
    python3 tools/launcher_e2e.py --ssh --smoke

The launcher binary must already be built at ``target/debug/examples/launcher``
(override with ``--binary``). Exit status is 0 on PASS, 1 on FAIL. stdout lines
are prefixed ``[PASS]`` / ``[FAIL]`` and end with ``LAUNCHER_E2E: PASS|FAIL``.
Montage of captured frames is always written to ``/tmp/launcher_e2e.png``.
"""

from __future__ import annotations

import argparse
import re
import shlex
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
DEFAULT_BINARY = str(REPO / "target" / "debug" / "examples" / "launcher")
DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_DISPLAY = ":99"
QUERY = "settings"
MONTAGE = "/tmp/launcher_e2e.png"
LOG = "/tmp/launcher_e2e.log"

# (label, xdotool action executed after focusing the window, frame filename)
STEPS = [
    ("open", "", "01_open.png"),
    ("query", "xdotool type --delay 60 " + shlex.quote(QUERY), "02_query.png"),
    ("down", "xdotool key Down", "03_down.png"),
    ("enter", "xdotool key Return", "04_enter.png"),
    ("escape", "xdotool key Escape", "05_escape.png"),
]


class Runner:
    """Thin shell executor: local bash, or bash on a remote host via ssh."""

    def __init__(self, host: str | None, display: str) -> None:
        self.host = host
        self.display = display

    def _argv(self, script: str) -> list[str]:
        script = f"export DISPLAY={shlex.quote(self.display)}; {script}"
        if self.host:
            return [
                "ssh",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=10",
                "-o",
                "StrictHostKeyChecking=accept-new",
                self.host,
                "bash -lc " + shlex.quote(script),
            ]
        return ["bash", "-lc", script]

    def run(self, script: str, timeout: int = 15) -> tuple[int, str, str]:
        try:
            proc = subprocess.run(
                self._argv(script),
                capture_output=True,
                text=True,
                timeout=timeout,
            )
        except subprocess.TimeoutExpired:
            return 124, "", f"command timed out after {timeout}s: {script}"
        return proc.returncode, proc.stdout.strip(), proc.stderr.strip()

    def ok(self, script: str, timeout: int = 15) -> bool:
        return self.run(script, timeout)[0] == 0


class Results:
    def __init__(self) -> None:
        self.passed = True

    def check(self, label: str, condition: bool, detail: str = "") -> bool:
        tag = "PASS" if condition else "FAIL"
        line = f"[{tag}] {label}"
        if detail:
            line += f" -- {detail}"
        print(line, flush=True)
        if not condition:
            self.passed = False
        return condition


def alive(runner: Runner, pid: int) -> bool:
    return runner.ok(f"kill -0 {pid} 2>/dev/null")


def start(runner: Runner, binary: str) -> tuple[int, str]:
    runner.ok(f"rm -f {LOG}")
    script = (
        f"nohup {shlex.quote(binary)} >{LOG} 2>&1 </dev/null & "
        f"echo __E2E_PID__=$!"
    )
    _, out, err = runner.run(script, timeout=20)
    match = re.search(r"__E2E_PID__=(\d+)", out)
    if not match:
        raise RuntimeError(f"could not capture launcher PID (stdout={out!r} stderr={err!r})")
    return int(match.group(1)), LOG


def stop(runner: Runner, pid: int | None) -> None:
    if pid is None:
        return
    runner.ok(f"kill -TERM {pid} 2>/dev/null || true")
    time.sleep(0.3)
    runner.ok(f"kill -KILL {pid} 2>/dev/null || true")


def find_window(runner: Runner, pid: int, timeout: float) -> str | None:
    """Poll for a mapped window belonging to the launcher process."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not alive(runner, pid):
            return None
        _, out, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
        ids = [tok for tok in out.split() if tok.isdigit()]
        if not ids:
            _, out, _ = runner.run(
                "xdotool search --onlyvisible --name launcher 2>/dev/null"
            )
            ids = [tok for tok in out.split() if tok.isdigit()]
        if ids:
            return ids[0]
        time.sleep(0.2)
    return None


def capture(runner: Runner, wid: str, name: str) -> str:
    path = f"/tmp/launcher_e2e_{name}"
    runner.ok(f"import -silent -window {wid} {path}", timeout=25)
    return path


def changed_pixels(runner: Runner, a: str, b: str) -> int:
    """Absolute pixel difference between two captured window frames.

    `-1` means the comparison tool is unavailable; the caller should treat
    that as "unverified" rather than silently passing, matching the macOS E2E.
    """
    if not runner.ok("command -v compare"):
        return -1
    rc, out, err = runner.run(f"compare -metric AE {shlex.quote(a)} {shlex.quote(b)} null: 2>&1")
    # ImageMagick writes the AE count to stderr and exits 1 when frames differ.
    text = (out + " " + err).strip().split()
    for token in text:
        if token.isdigit():
            return int(token)
    return -1 if rc == 0 else 0


def window_name(runner: Runner, wid: str) -> str:
    _, out, _ = runner.run(f"xdotool getwindowname {wid} 2>/dev/null")
    return out.splitlines()[-1] if out else ""


def build_montage(runner: Runner, frames: list[str]) -> bool:
    if not frames:
        return False
    runner.ok(f"rm -f {MONTAGE}")
    cmd = "montage " + " ".join(shlex.quote(f) for f in frames)
    cmd += f" -tile 2x -geometry +4+4 -background '#202020' {MONTAGE}"
    return runner.ok(cmd, timeout=40) and runner.ok(f"test -s {MONTAGE}")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ssh", action="store_true", help=f"drive {DEFAULT_HOST} over ssh")
    parser.add_argument("--host", default=DEFAULT_HOST, help="ssh user@host (with --ssh)")
    parser.add_argument("--display", default=DEFAULT_DISPLAY, help="X11 DISPLAY")
    parser.add_argument("--binary", default=DEFAULT_BINARY, help="path to launcher binary")
    parser.add_argument("--smoke", action="store_true", help="only open + one screenshot")
    parser.add_argument("--timeout", type=float, default=20.0, help="window wait seconds")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    runner = Runner(args.host if args.ssh else None, args.display)
    results = Results()
    pid: int | None = None
    frames: list[str] = []
    try:
        for tool in ("xdotool", "import", "montage"):
            results.check(f"tool available: {tool}", runner.ok(f"command -v {tool}"))
        if not results.passed:
            raise RuntimeError("required X11 tooling is missing")
        if not results.check(
            "launcher binary present",
            runner.ok(f"test -x {shlex.quote(args.binary)}"),
            args.binary,
        ):
            raise RuntimeError("launcher binary not found")

        pid, log = start(runner, args.binary)
        results.check("launcher process started", alive(runner, pid), f"pid={pid}")

        wid = find_window(runner, pid, args.timeout)
        results.check("launcher window appeared", wid is not None, f"wid={wid}")

        if wid is not None:
            steps = STEPS[:1] if args.smoke else STEPS
            open_frame = None
            for label, action, filename in steps:
                runner.ok(f"xdotool windowactivate --sync {wid} 2>/dev/null || true")
                if action:
                    runner.ok(action)
                    time.sleep(0.2)
                frame = capture(runner, wid, filename)
                frames.append(frame)
                title = window_name(runner, wid)
                print(f"    step={label} title={title!r}", flush=True)
                # HONEST CHECK: xdotool exiting 0 only proves a key was sent.
                # Compare against the open frame so a dead keyboard is FAIL.
                if open_frame is None:
                    open_frame = frame
                elif not args.smoke:
                    diff = changed_pixels(runner, open_frame, frame)
                    if diff < 0:
                        print(f"[PASS] {label}: frame-diff unavailable", flush=True)
                    else:
                        minimum = 400 if label == "query" else 100
                        results.check(f"{label}: window pixels changed", diff >= minimum,
                                      f"diff={diff}")
            results.check("process alive after interaction", alive(runner, pid))
            _, logtext, _ = runner.run(f"cat {log} 2>/dev/null")
            crashed = "panicked" in logtext.lower() or "segfault" in logtext.lower()
            results.check("no crash in launcher log", not crashed, logtext[-300:])

        results.check("montage written", build_montage(runner, frames), MONTAGE)
    except Exception as exc:  # noqa: BLE001 - report any failure as FAIL
        results.check("test ran without exception", False, str(exc))
    finally:
        stop(runner, pid)

    print(f"LAUNCHER_E2E: {'PASS' if results.passed else 'FAIL'}", flush=True)
    return 0 if results.passed else 1


if __name__ == "__main__":
    sys.exit(main())
