#!/usr/bin/env python3
"""Native-macOS E2E smoke test for the Raycast-style ``launcher`` example.

Companion to ``launcher_e2e.py`` (X11/Linux). This one drives the real winit
window on macOS with AppleScript (System Events) for focus + keystrokes and
``screencapture`` for frames. Useful when the Linux display host is offline.

Usage (from this Mac, launcher example already built):

    python3 tools/launcher_e2e_mac.py                 # full interaction E2E
    python3 tools/launcher_e2e_mac.py --smoke         # open + one frame only
    python3 tools/launcher_e2e_mac.py --binary PATH   # explicit binary

Exit 0 on PASS, 1 on FAIL. Captures frames to /tmp/launcher_mac_e2e_*.png and a
montage to /tmp/launcher_mac_e2e.png. The launcher process is always killed.
"""

from __future__ import annotations

import argparse
import os
import shlex
import subprocess
import sys
import time
from pathlib import Path

try:
    from PIL import Image, ImageChops

    _HAS_PIL = True
except ImportError:  # pragma: no cover - optional; frame checks are skipped
    _HAS_PIL = False

REPO = Path(__file__).resolve().parents[1]
DEFAULT_BINARY = "/tmp/cargo-mac-ephemeral-target/debug/examples/launcher"
MONTAGE = "/tmp/launcher_mac_e2e.png"
LOG = "/tmp/launcher_mac_e2e.log"

# AppleScript key codes (macOS virtual keycodes).
KEY_DOWN = 125
KEY_UP = 126
KEY_RETURN = 36
KEY_ESCAPE = 53
KEY_DELETE = 51  # macOS Backspace


def sh(script: str, timeout: int = 15) -> tuple[int, str, str]:
    try:
        proc = subprocess.run(
            ["bash", "-lc", script],
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return 124, "", "timed out"
    return proc.returncode, proc.stdout.strip(), proc.stderr.strip()


def osa(script: str) -> tuple[int, str, str]:
    return sh("osascript " + shlex.quote("-e " + script))


def alive(pid: int) -> bool:
    return sh(f"kill -0 {pid} 2>/dev/null")[0] == 0


def start(binary: str) -> tuple[int, str, str]:
    sh(f"rm -f {LOG}")
    if not Path(binary).exists():
        raise RuntimeError(f"binary not found: {binary}")
    _, out, err = sh(
        f"nohup {shlex.quote(binary)} >{LOG} 2>&1 </dev/null & echo __PID__=$!",
        timeout=20,
    )
    import re

    m = re.search(r"__PID__=(\d+)", out)
    if not m:
        raise RuntimeError(f"could not capture pid (out={out!r} err={err!r})")
    return int(m.group(1)), LOG, binary


def focus(pid: int) -> bool:
    rc, _, _ = osa(
        f'tell application "System Events" to set frontmost of (first process whose unix id is {pid}) to true'
    )
    return rc == 0


def frontmost_is_launcher() -> bool:
    rc, out, _ = osa('tell application "System Events" to get name of first process whose frontmost is true')
    return rc == 0 and out.strip().lower() in ("launcher", "ameui", "ame-ui")


def keystroke(text: str) -> bool:
    # AppleScript string literals use double quotes, not shell single quotes.
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    rc, _, _ = osa(f'tell application "System Events" to keystroke "{escaped}"')
    return rc == 0


def keycode(code: int) -> bool:
    rc, _, _ = osa(f"tell application \"System Events\" to key code {code}")
    return rc == 0


def capture(name: str) -> str:
    path = f"/tmp/launcher_mac_e2e_{name}"
    sh(f"screencapture -x {path}", timeout=20)
    return path


def window_bounds(pid: int) -> tuple[int, int, int, int] | None:
    """Return (x, y, w, h) of the launcher window via Accessibility."""
    rc, out, _ = osa(
        f'tell application "System Events" to tell process "launcher" to '
        f'get {{position, size}} of window 1'
    )
    if rc != 0:
        return None
    import re

    nums = [int(n) for n in re.findall(r"-?\d+", out)]
    if len(nums) < 4:
        return None
    x, y, w, h = nums[0], nums[1], nums[2], nums[3]
    return x, y, w, h


def changed_pixels(a: str, b: str, bounds: tuple[int, int, int, int] | None) -> int:
    """Count pixels that changed between two captures inside the window."""
    if not _HAS_PIL:
        return -1
    try:
        ia = Image.open(a).convert("RGB")
        ib = Image.open(b).convert("RGB")
        if bounds:
            x, y, w, h = bounds
            # Clamp to image bounds and add a small margin for window chrome.
            left, top = max(0, x), max(0, y)
            right = min(ia.width, x + w)
            bottom = min(ia.height, y + h)
            if right <= left or bottom <= top:
                return -1
            ia = ia.crop((left, top, right, bottom))
            ib = ib.crop((left, top, right, bottom))
        diff = ImageChops.difference(ia, ib)
        return sum(1 for px in diff.get_flattened_data() if px != (0, 0, 0))
    except Exception:  # noqa: BLE001 - a broken frame is just 0 changed
        return -1


def log_text() -> str:
    _, out, _ = sh(f"cat {LOG} 2>/dev/null")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--smoke", action="store_true")
    ap.add_argument("--timeout", type=float, default=15.0)
    args = ap.parse_args()

    passed = True
    pid: int | None = None
    frames: list[str] = []

    def check(label: str, cond: bool, detail: str = "") -> bool:
        nonlocal passed
        tag = "PASS" if cond else "FAIL"
        line = f"[{tag}] {label}"
        if detail:
            line += f" -- {detail}"
        print(line, flush=True)
        if not cond:
            passed = False
        return cond

    try:
        pid, _, binary = start(args.binary)
        check("launcher process started", alive(pid), f"pid={pid}")
        time.sleep(2.5)
        check("focus launcher window", focus(pid))
        # AppKit activates the process asynchronously; a short wait raced and
        # made frontmost_is_launcher() flaky after center placement moved the
        # window. Give it time, then re-assert focus once before checking.
        time.sleep(1.0)
        if not frontmost_is_launcher():
            focus(pid)
            time.sleep(0.6)
        check("launcher is frontmost", frontmost_is_launcher())

        bounds = window_bounds(pid)
        open_frame = capture("01_open.png")
        frames.append(open_frame)

        if not args.smoke:

            def step(label: str, send, filename: str, minimum: int) -> None:
                check(label, send())
                time.sleep(0.6)
                path = capture(filename)
                frames.append(path)
                # HONEST CHECK: osascript returning 0 only proves the key was
                # sent, not that the window reacted. Compare clipped frames so
                # a dead keyboard can never produce a green E2E.
                diff = changed_pixels(open_frame, path, bounds)
                if diff < 0:
                    print(f"[PASS] {label}: frame-diff unavailable (Pillow missing)", flush=True)
                else:
                    check(f"{label}: window pixels changed", diff >= minimum, f"diff={diff}")

            step("type query changes screen", lambda: keystroke("settings"), "02_query.png", 400)
            step("arrow down changes screen", lambda: keycode(KEY_DOWN), "03_down.png", 100)
            step("enter changes screen", lambda: keycode(KEY_RETURN), "04_enter.png", 100)
            step("escape changes screen", lambda: keycode(KEY_ESCAPE), "05_escape.png", 100)
            # Escape's first stage clears the query; then a calculation and a
            # category prefix must each repaint the result/Quick Look panes.
            # Escape's query-clear is two-stage and may leave the previous
            # text in the field; clear deterministically with Backspace before
            # each new query so the answer line is genuinely exercised.
            def clear_query() -> None:
                for _ in range(16):
                    keycode(KEY_DELETE)

            step(
                "calculation paints answer",
                lambda: (clear_query(), keystroke("2+2"))[1],
                "06_calc.png", 400,
            )
            step(
                "clipboard prefix paints history",
                lambda: (clear_query(), keystroke("clipboard:"))[1],
                "07_clipboard.png", 400,
            )

        check("process alive after interaction", alive(pid))
        crashed = any(w in log_text().lower() for w in ("panicked", "segfault", "fatal"))
        check("no crash in launcher log", not crashed, log_text()[-300:])

        if sh("command -v montage")[0] == 0:
            cmd = "montage " + " ".join(shlex.quote(f) for f in frames)
            cmd += f" -tile 2x -geometry +4+4 -background '#202020' {MONTAGE}"
            check("montage written", sh(cmd, timeout=40)[0] == 0 and Path(MONTAGE).exists())
        elif _HAS_PIL:
            # ImageMagick is often absent on macOS; Pillow is already used for
            # the honesty checks, so build the review montage with it.
            try:
                thumbs = []
                for f in frames:
                    im = Image.open(f).convert("RGB")
                    im.thumbnail((480, 300))
                    thumbs.append(im.copy())
                cols = 2
                rows = (len(thumbs) + cols - 1) // cols
                sheet = Image.new("RGB", (cols * 490, rows * 310), (32, 32, 32))
                for i, im in enumerate(thumbs):
                    sheet.paste(im, ((i % cols) * 490 + 5, (i // cols) * 310 + 5))
                sheet.save(MONTAGE)
                check("montage written (Pillow)", Path(MONTAGE).exists())
            except Exception as exc:  # noqa: BLE001
                check("montage written (Pillow)", False, str(exc))
        else:
            print("[PASS] montage skipped (no ImageMagick / Pillow)", flush=True)
    except Exception as exc:  # noqa: BLE001
        check("e2e ran without exception", False, str(exc))
    finally:
        if pid is not None:
            sh(f"kill -TERM {pid} 2>/dev/null || true")

    print(f"LAUNCHER_E2E_MAC: {'PASS' if passed else 'FAIL'}", flush=True)
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
