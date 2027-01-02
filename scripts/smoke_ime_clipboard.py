#!/usr/bin/env python3
"""Run the real OS IME and clipboard smoke harness on the current desktop.

Requires a logged-in desktop session (Linux may use Xvfb + xdotool/xclip).
Builds `amec` and the `clipboard_smoke` example, then executes:

  1. `examples/clipboard_smoke.rs` with `AMEUI_PLATFORM_SMOKE=1`
     (text, HTML, RTF, and Linux PRIMARY selection round trips)
  2. `scripts/verify_native_ime.py` against the live `amec run` window
     using the native input automation for macOS / Windows / Linux
"""

from __future__ import annotations

import argparse
import contextlib
import os
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path


def free_xvfb_display() -> str:
    for number in range(99, 120):
        if not Path(f"/tmp/.X11-unix/X{number}").exists():
            return f":{number}"
    raise RuntimeError("could not find a free Xvfb display")


@contextlib.contextmanager
def ensure_display(env: dict[str, str]):
    if platform.system() != "Linux" or env.get("DISPLAY") or env.get("WAYLAND_DISPLAY"):
        yield env
        return
    xvfb = shutil.which("Xvfb")
    if not xvfb:
        raise RuntimeError(
            "no DISPLAY/WAYLAND_DISPLAY and Xvfb is not installed; "
            "run inside a desktop session or install xvfb"
        )
    display = free_xvfb_display()
    proc = subprocess.Popen(
        [xvfb, display, "-screen", "0", "1280x800x24"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    time.sleep(0.6)
    env["DISPLAY"] = display
    try:
        yield env
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()


def run_step(command: list[str], env: dict[str, str], repo_root: Path) -> int:
    print("$", " ".join(command), flush=True)
    completed = subprocess.run(command, cwd=repo_root, env=env, check=False)
    return completed.returncode


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-ime", action="store_true")
    parser.add_argument("--skip-clipboard", action="store_true")
    parser.add_argument("--amec", help="Path to an already-built amec binary")
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--keys", default="nihon")
    parser.add_argument("--expected-commit")
    parser.add_argument("--startup-sec", type=float, default=1.5)
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    env = os.environ.copy()
    env.setdefault("AMEUI_PLATFORM_SMOKE", "1")

    if not args.no_build:
        for build in (
            ["cargo", "build", "--locked", "-p", "amec", "--bin", "amec"],
            ["cargo", "build", "--locked", "--example", "clipboard_smoke"],
        ):
            print("$", " ".join(build), flush=True)
            if subprocess.run(build, cwd=repo_root, check=False).returncode != 0:
                print("cargo build failed", file=sys.stderr)
                return 1

    target_root = Path(os.environ.get("CARGO_TARGET_DIR") or (repo_root / "target"))
    if not target_root.is_absolute():
        target_root = repo_root / target_root
    amec = Path(args.amec) if args.amec else target_root / "debug" / (
        "amec.exe" if platform.system() == "Windows" else "amec"
    )
    example_name = "clipboard_smoke.exe" if platform.system() == "Windows" else "clipboard_smoke"
    example = target_root / "debug" / "examples" / example_name
    failures: list[str] = []

    with contextlib.redirect_stdout(sys.stdout):
        with ensure_display(env):
            if not args.skip_clipboard:
                if not example.exists():
                    failures.append(f"clipboard example binary missing: {example}")
                elif run_step([str(example)], env, repo_root) != 0:
                    failures.append("clipboard smoke failed")
            if not args.skip_ime:
                if not amec.exists():
                    failures.append(f"amec binary missing: {amec}")
                else:
                    ime_cmd = [
                        sys.executable,
                        str(repo_root / "scripts" / "verify_native_ime.py"),
                        "--amec",
                        str(amec),
                        "--keys",
                        args.keys,
                        "--startup-sec",
                        str(args.startup_sec),
                        "--require-ime-event",
                    ]
                    if args.expected_commit:
                        ime_cmd.extend(["--expected-commit", args.expected_commit])
                    if run_step(ime_cmd, env, repo_root) != 0:
                        failures.append("native IME smoke failed")

    if failures:
        for failure in failures:
            print(f"FAIL: {failure}", file=sys.stderr)
        return 1
    print("IME/clipboard smoke passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
