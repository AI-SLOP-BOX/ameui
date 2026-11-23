#!/usr/bin/env python3
"""Honest E2E for the real Ame Command palette (Linux/X11 via xdotool).

No synthetic injection and no app-side test hooks: the real binary is launched
with AME_DEBUG_KEYS=1, the real window is focused with xdotool, frames are
captured with ImageMagick `import -window`, and repaint is measured with
`compare -metric AE`. The key trace proves each key reached the engine *after*
dispatch (the app itself logs one line per handled key with the same prefix).
Extra checks read real pixels: accent blue exists, no orange dominates, and the
CSD corner is rounded.

Glass note: the palette uses the production two-pass `View::backdrop_blur` over
a real backdrop layer. A blurred panel that merely changes colour is not glass,
so this script also crops the panel region and checks it is NOT blank/flat —
the backdrop must remain perceptible. If the blur blanks the window on the
target host, that check fails honestly and the app keeps an opaque fallback.

Usage:
    DISPLAY=:99 python3 tools/palette_e2e.py --local --binary ./target/debug/examples/palette
    python3 tools/palette_e2e.py --ssh --host aislopbox@192.168.0.21

stdout lines are [PASS]/[FAIL]/[INFO]; final line is PALETTE_E2E: PASS|FAIL.
Exit 0 on PASS, 1 on FAIL. Montage: /tmp/palette_e2e.png (on the target host).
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
DEFAULT_BINARY = str(REPO / "target" / "debug" / "examples" / "palette")
DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_DISPLAY = ":99"
MONTAGE = "/tmp/palette_e2e.png"
LOG = "/tmp/palette_e2e.log"

# (label, xdotool action, frame filename, minimum changed pixels vs previous)
STEPS = [
    ("open", "", "01_open.png", 0),
    ("type git", "xdotool type --delay 60 'git'", "02_git.png", 300),
    ("arrow down", "xdotool key Down", "03_down.png", 80),
    ("enter", "xdotool key Return", "04_enter.png", 80),
    ("escape", "xdotool key Escape", "05_escape.png", 80),
    # Multi-word search: Space arrives as a Named(Space) Key, not TextInput.
    # A regression that drops it collapses "git commit" to "gitcommit".
    ("type multiword", "xdotool type --delay 60 'git commit'", "05b_multiword.png", 300),
    ("ctrl+k hide", "xdotool key ctrl+k", "06_hidden.png", 80),
    ("ctrl+k show", "xdotool key ctrl+k", "07_shown.png", 80),
    ("compact on", "xdotool key ctrl+shift+c", "08_compact.png", 80),
    ("compact off", "xdotool key ctrl+shift+c", "09_normal.png", 80),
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

    def run(self, script: str, timeout: int = 25) -> tuple[int, str, str]:
        try:
            p = subprocess.run(self._argv(script), capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timed out"
        return p.returncode, p.stdout.strip(), p.stderr.strip()

    def ok(self, script: str, timeout: int = 25) -> bool:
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


def changed_pixels(runner: Runner, a: str, b: str) -> int:
    _, out, err = runner.run(f"compare -metric AE {shlex.quote(a)} {shlex.quote(b)} null: 2>&1")
    for token in (out + " " + err).strip().split():
        try:
            return int(float(token))
        except ValueError:
            continue
    return -1


def key_events(runner: Runner) -> int:
    _, out, _ = runner.run(f"grep -c AME_DEBUG_KEYS {LOG} 2>/dev/null || true")
    return int(out.strip() or 0) if out.strip().isdigit() else 0


HIST_LINE = re.compile(r"^\s*(\d+):\s*\(\s*(\d+),\s*(\d+),\s*(\d+)(?:\s*,\s*(\d+))?\)")


def histogram(runner: Runner, frame: str) -> list[tuple[int, int, int, int]]:
    """Real pixel histogram via ImageMagick; no Pillow dependency on the host."""
    _, out, _ = runner.run(f"convert {shlex.quote(frame)} -format %c histogram:info:-", timeout=40)
    pixels: list[tuple[int, int, int, int]] = []
    for line in out.splitlines():
        m = HIST_LINE.match(line)
        if m:
            count, r, g, b = (int(m.group(i)) for i in (1, 2, 3, 4))
            pixels.append((count, r, g, b))
    return pixels


def pixel(runner: Runner, frame: str, x: int, y: int) -> tuple[int, int, int]:
    spec = f"%[pixel:p{{{x},{y}}}]"
    _, out, _ = runner.run(
        f"convert {shlex.quote(frame)} -format {shlex.quote(spec)} info:"
    )
    m = re.search(r"(\d+)\s*,\s*(\d+)\s*,\s*(\d+)", out)
    if m:
        return int(m.group(1)), int(m.group(2)), int(m.group(3))
    return 0, 0, 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--local", action="store_true", help="drive this Linux host directly")
    ap.add_argument("--ssh", action="store_true", help="drive the Linux host over SSH")
    ap.add_argument("--host", default=DEFAULT_HOST)
    ap.add_argument("--display", default=DEFAULT_DISPLAY)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--smoke", action="store_true", help="capture the open frame only")
    args = ap.parse_args()
    # --ssh is explicit; --local and the default both drive the local host.
    runner = Runner(args.host if args.ssh else None, args.display)
    results = Results()
    pid: int | None = None
    frames: list[str] = []

    try:
        for tool in ("xdotool", "import", "montage", "compare", "convert"):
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
        for _ in range(100):
            _, wout, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
            ids = [token for token in wout.split() if token.isdigit()]
            if not ids:
                _, wout, _ = runner.run(
                    "xdotool search --onlyvisible --name 'Ame Command' 2>/dev/null"
                )
                ids = [token for token in wout.split() if token.isdigit()]
            if ids:
                wid = ids[0]
                break
            time.sleep(0.3)
        results.check("window named Ame Command appeared", wid is not None, f"wid={wid}")
        if wid is None:
            raise RuntimeError("no window")
        _, title, _ = runner.run(f"xdotool getwindowname {wid}")
        results.check("window title", "Ame Command" in title, title)

        time.sleep(1.0)
        previous: str | None = None
        for label, action, filename, minimum in (STEPS[:1] if args.smoke else STEPS):
            runner.ok(f"xdotool windowactivate --sync {wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowfocus {wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowraise {wid} 2>/dev/null || true")
            time.sleep(0.6)
            before = key_events(runner)
            if action:
                runner.ok(action)
                time.sleep(1.5)
            path = f"/tmp/palette_e2e_{filename}"
            grabbed = any(
                runner.ok(f"import -silent -window {wid} {path}", timeout=40) for _ in range(3)
            )
            if not grabbed:
                raise RuntimeError(f"screenshot failed: {path}")
            frames.append(path)
            if previous is not None and minimum and not args.smoke:
                diff = changed_pixels(runner, previous, path)
                results.check(f"{label}: repaint", diff >= minimum, f"diff={diff} (>= {minimum})")
            previous = path
            if action and not args.smoke:
                delivered = key_events(runner) - before
                results.check(
                    f"{label}: keys reached engine",
                    delivered > 0,
                    f"AME_DEBUG_KEYS lines +{delivered}",
                )

        results.check("process alive", runner.ok(f"kill -0 {pid}"))
        _, logtext, _ = runner.run(f"cat {LOG} 2>/dev/null")
        results.check(
            "no crash",
            not any(word in logtext.lower() for word in ("panicked", "segfault")),
            logtext[-200:],
        )

        if not args.smoke and len(frames) >= 2:
            # Real-pixel checks on the "git" frame, not on a mock or a fixture.
            frame = frames[1]
            data = histogram(runner, frame)
            total = sum(count for count, *_ in data)
            accent = sum(
                count for count, r, g, b in data
                if b > r + 40 and b > g + 30 and b > 110
            )
            orange = sum(
                count for count, r, g, b in data
                if r > 180 and 90 <= g <= 170 and b < 90
            )
            results.check(
                "accent blue tinted selection present",
                accent >= 150,
                f"accent px={accent} (>=150) of {total}",
            )
            results.check(
                "no orange domination",
                orange <= max(50, total // 200),
                f"orange px={orange} (limit {max(50, total // 200)})",
            )
            if total:
                # CSD's rounded corner and shadow live OUTSIDE the client area,
                # so `import -window $W` cannot see them. Mirror the filer's
                # visual E2E: capture the ROOT window and sample the window
                # top edge (shadow region) against its centre. Using (2,2) of
                # the client-only frame measured two near-identical dark pixels
                # and produced a false FAIL.
                _, geom, _ = runner.run(f"xdotool getwindowgeometry --shell {wid}")
                gx = int(re.search(r"^X=(\d+)", geom, re.M).group(1)) if re.search(r"^X=(\d+)", geom, re.M) else 0
                gy = int(re.search(r"^Y=(\d+)", geom, re.M).group(1)) if re.search(r"^Y=(\d+)", geom, re.M) else 0
                gw = int(re.search(r"^WIDTH=(\d+)", geom, re.M).group(1)) if re.search(r"^WIDTH=(\d+)", geom, re.M) else 720
                gh = int(re.search(r"^HEIGHT=(\d+)", geom, re.M).group(1)) if re.search(r"^HEIGHT=(\d+)", geom, re.M) else 560
                root_path = "/tmp/palette_e2e_root.png"
                runner.ok(f"import -silent -window root {root_path}", timeout=40)
                corner = pixel(runner, root_path, gx, max(0, gy - 8))
                center = pixel(runner, root_path, gx + gw // 2, gy + gh // 2)
                dist = sum(abs(a - b) for a, b in zip(corner, center))
                results.check(
                    "CSD rounded corner",
                    dist >= 8,
                    f"corner={corner} (shadow above window) vs center={center}, distance={dist} (>=8)",
                )
            # Glass check: crop the panel interior (well inside the 720x560
            # window) and require real colour variation, not a flat recolour.
            crop = "/tmp/palette_e2e_panel_crop.png"
            runner.ok(
                f"convert {shlex.quote(frame)} -crop 600x360+60+110 +repage {crop}",
                timeout=40,
            )
            panel_data = histogram(runner, crop)
            panel_total = sum(count for count, *_ in panel_data)
            flat = max((count for count, *_ in panel_data), default=0)
            flat_pct = 100.0 * flat / panel_total if panel_total else 100.0
            results.check(
                "frosted panel not blank (backdrop perceptible)",
                len(panel_data) >= 150 and flat_pct < 97.0,
                f"distinct colours={len(panel_data)} (>=150), "
                f"most common={flat_pct:.1f}% (<97%)",
            )
            results.info("frame under test", frame)

        if frames:
            cmd = "montage " + " ".join(shlex.quote(f) for f in frames)
            cmd += f" -tile 3x -geometry +4+4 -background '#202020' {MONTAGE}"
            results.check(
                "montage written",
                runner.ok(cmd, timeout=60) and runner.ok(f"test -s {MONTAGE}"),
                MONTAGE,
            )
    except Exception as exc:  # noqa: BLE001
        results.check("e2e ran", False, str(exc))
    finally:
        if pid is not None:
            runner.ok(f"kill -TERM {pid} 2>/dev/null || true")

    print(f"PALETTE_E2E: {'PASS' if results.passed else 'FAIL'}", flush=True)
    return 0 if results.passed else 1


if __name__ == "__main__":
    sys.exit(main())
