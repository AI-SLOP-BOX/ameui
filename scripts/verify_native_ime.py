#!/usr/bin/env python3
"""Verify OS-native IME integration using AmeUI's AME_DEBUG_IME=1 trace."""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DEFAULT_PROBE_AME = """app ImeLiveProbe {
  window {
    title: "IME Native Probe"
    size: 480, 240
    min_size: 320, 180
  }
  theme dark;
  bind query: String = ""

  view {
    Padding(16) {
      VStack(spacing: 12) {
        Text("IME Native Probe")
        TextField(query, "日本語入力テスト")
      }
    }
  }
}
"""


def parse_ime_trace(lines: list[str]) -> list[dict]:
    events: list[dict] = []
    for raw in lines:
        line = raw.strip()
        if not line.startswith("AME_DEBUG_IME:"):
            continue
        payload = line.split("AME_DEBUG_IME:", 1)[1].strip()
        events.append(json.loads(payload))
    return events


def assert_ime_trace(
    events: list[dict],
    require_ime_event: bool = True,
    expected_commit: str | None = None,
) -> dict:
    allowed_true = [e for e in events if e.get("kind") == "ime_allowed" and e.get("allowed") is True]
    cursor_areas = [e for e in events if e.get("kind") == "ime_cursor_area"]
    ime_events = [e for e in events if e.get("kind") == "ime_event"]

    if not allowed_true:
        raise AssertionError("No AME_DEBUG_IME ime_allowed=true event recorded")
    if not cursor_areas:
        raise AssertionError("No AME_DEBUG_IME ime_cursor_area event recorded")
    for area in cursor_areas:
        for key in ("x", "y", "width", "height"):
            val = float(area[key])
            if not math.isfinite(val):
                raise AssertionError(f"Non-finite cursor area field {key}={val}")
        if float(area["width"]) <= 0 or float(area["height"]) <= 0:
            raise AssertionError(f"Non-positive cursor area dimensions: {area}")

    if require_ime_event and not ime_events:
        raise AssertionError("No AME_DEBUG_IME ime_event recorded")
    if expected_commit is not None:
        commits = [
            e.get("text", "")
            for e in ime_events
            if e.get("phase") == "commit"
        ]
        if not any(expected_commit in text for text in commits):
            raise AssertionError(
                f"Expected commit containing {expected_commit!r}, got {commits!r}"
            )
    return {
        "allowed_count": len(allowed_true),
        "cursor_area_count": len(cursor_areas),
        "ime_event_count": len(ime_events),
    }


def run_self_test() -> int:
    sample = [
        'AME_DEBUG_IME: {"kind":"ime_allowed","allowed":true,"source":"text"}',
        'AME_DEBUG_IME: {"kind":"ime_cursor_area","x":32.0,"y":72.0,"width":2.0,"height":24.0}',
        'AME_DEBUG_IME: {"kind":"ime_event","phase":"enabled"}',
        'AME_DEBUG_IME: {"kind":"ime_event","phase":"preedit","text":"にほん","cursor_range":[0,9]}',
        'AME_DEBUG_IME: {"kind":"ime_event","phase":"commit","text":"日本"}',
    ]
    summary = assert_ime_trace(parse_ime_trace(sample), require_ime_event=True, expected_commit="日本")
    print(json.dumps({"self_test": "ok", **summary}, ensure_ascii=False))
    return 0


def free_xvfb_display() -> str:
    for number in range(99, 200):
        if not Path(f"/tmp/.X11-unix/X{number}").exists():
            return f":{number}"
    raise RuntimeError("could not find a free Xvfb display")


def target_debug_dir(repo_root: Path) -> Path:
    target_root = Path(os.environ.get("CARGO_TARGET_DIR") or (repo_root / "target"))
    if not target_root.is_absolute():
        target_root = repo_root / target_root
    return target_root / "debug"


def run_live(args: argparse.Namespace) -> int:
    repo_root = Path(__file__).resolve().parent.parent
    if args.amec:
        amec_bin = Path(args.amec)
    else:
        name = "amec.exe" if platform.system() == "Windows" else "amec"
        amec_bin = target_debug_dir(repo_root) / name
    if not amec_bin.exists():
        raise FileNotFoundError(f"amec binary not found: {amec_bin}")

    temp_dir = Path(tempfile.mkdtemp(prefix="ame_ime_probe_"))
    try:
        ame_path = Path(args.ame) if args.ame else temp_dir / "ime_live_probe.ame"
        if not args.ame:
            ame_path.write_text(DEFAULT_PROBE_AME, encoding="utf-8")

        env = os.environ.copy()
        env["AME_DEBUG_IME"] = "1"
        env.setdefault("AME_DEBUG_KEYS", "1")

        sys_name = platform.system()
        xvfb_proc = None
        if sys_name == "Linux" and not env.get("DISPLAY"):
            if not shutil.which("Xvfb"):
                raise RuntimeError("DISPLAY is unset and Xvfb is not installed")
            display = free_xvfb_display()
            xvfb_proc = subprocess.Popen(
                ["Xvfb", display, "-screen", "0", "800x600x24"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            env["DISPLAY"] = display
            time.sleep(0.6)

        proc = subprocess.Popen(
            [str(amec_bin), "run", str(ame_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        try:
            time.sleep(args.startup_sec)
            if sys_name == "Linux" and shutil.which("xdotool"):
                search = subprocess.run(
                    ["xdotool", "search", "--name", "IME Native Probe"],
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )
                window_ids = [line.strip() for line in search.stdout.splitlines() if line.strip()]
                if window_ids:
                    window_id = window_ids[-1]
                    subprocess.run(
                        ["xdotool", "windowfocus", "--sync", window_id],
                        env=env,
                        check=False,
                        timeout=5,
                    )
                    subprocess.run(
                        [
                            "xdotool",
                            "mousemove",
                            "--window",
                            window_id,
                            "120",
                            "90",
                            "click",
                            "1",
                        ],
                        env=env,
                        check=False,
                        timeout=5,
                    )
                else:
                    subprocess.run(
                        ["xdotool", "mousemove", "240", "120", "click", "1"],
                        env=env,
                        check=False,
                        timeout=5,
                    )
                time.sleep(0.3)
                subprocess.run(
                    ["xdotool", "type", "--delay", "30", args.keys],
                    env=env,
                    check=False,
                    timeout=15,
                )
                subprocess.run(["xdotool", "key", "Return"], env=env, check=False, timeout=5)
            elif sys_name == "Darwin":
                script = (
                    'tell application "System Events"\n'
                    '  delay 0.2\n'
                    '  keystroke tab\n'
                    f'  keystroke "{args.keys}"\n'
                    '  key code 36\n'
                    'end tell\n'
                )
                subprocess.run(["osascript", "-e", script], check=False, timeout=15)
            elif sys_name == "Windows":
                keys = args.keys.replace("'", "''")
                script = (
                    "Add-Type -AssemblyName System.Windows.Forms; "
                    "Add-Type @'\n"
                    "using System;\n"
                    "using System.Runtime.InteropServices;\n"
                    "public class AmeImeWindow {\n"
                    "  [DllImport(\"user32.dll\", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);\n"
                    "  [DllImport(\"user32.dll\")] public static extern bool SetForegroundWindow(IntPtr h);\n"
                    "  [DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int n);\n"
                    "}\n"
                    "'@; "
                    "$h = [AmeImeWindow]::FindWindow($null, 'IME Native Probe'); "
                    "if ($h -ne [IntPtr]::Zero) { "
                    "[AmeImeWindow]::ShowWindow($h, 9) | Out-Null; "
                    "[AmeImeWindow]::SetForegroundWindow($h) | Out-Null; "
                    "Start-Sleep -Milliseconds 350 }; "
                    "[System.Windows.Forms.SendKeys]::SendWait('{TAB}'); "
                    "Start-Sleep -Milliseconds 150; "
                    f"[System.Windows.Forms.SendKeys]::SendWait('{keys}'); "
                    "[System.Windows.Forms.SendKeys]::SendWait('{ENTER}')"
                )
                subprocess.run(
                    ["powershell", "-NoProfile", "-Sta", "-Command", script],
                    check=False,
                    timeout=20,
                )
            time.sleep(0.6)
        finally:
            proc.terminate()
            try:
                _, stderr = proc.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                _, stderr = proc.communicate()
            if xvfb_proc is not None:
                xvfb_proc.terminate()
                try:
                    xvfb_proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    xvfb_proc.kill()
                    xvfb_proc.wait()

        events = parse_ime_trace(stderr.splitlines())
        summary = assert_ime_trace(
            events,
            require_ime_event=args.require_ime_event,
            expected_commit=args.expected_commit,
        )
        print(json.dumps({"live_test": "ok", **summary}, ensure_ascii=False))
        return 0
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify OS-native IME via AME_DEBUG_IME=1")
    parser.add_argument("--self-test", action="store_true", help="Verify log parser/assertions offline")
    parser.add_argument("--check-log", help="Validate an existing stderr log file")
    parser.add_argument("--ame", help="Path to .ame file (defaults to built-in ImeLiveProbe)")
    parser.add_argument("--amec", help="Path to amec binary")
    parser.add_argument("--keys", default="nihon", help="Keys to type into the live window")
    parser.add_argument("--expected-commit", help="Expected committed IME substring")
    parser.add_argument("--require-ime-event", action="store_true")
    parser.add_argument("--startup-sec", type=float, default=1.5)
    args = parser.parse_args()

    if args.self_test:
        return run_self_test()
    if args.check_log:
        lines = Path(args.check_log).read_text(encoding="utf-8").splitlines()
        summary = assert_ime_trace(
            parse_ime_trace(lines),
            require_ime_event=args.require_ime_event,
            expected_commit=args.expected_commit,
        )
        print(json.dumps({"check_log": "ok", **summary}, ensure_ascii=False))
        return 0
    return run_live(args)


if __name__ == "__main__":
    sys.exit(main())
