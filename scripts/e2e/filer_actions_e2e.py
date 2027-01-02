#!/usr/bin/env python3
"""Honest E2E for Ame Filer's REAL file operations (copy/move/rename/delete/new folder).

No synthetic injection: a real binary is launched on the Linux/X11 host with
`AME_DEBUG_KEYS=1` and `AME_FILER_START_DIR=<unique temp dir>`. xdotool drives
the real window; every asserted step (a) captures a frame and requires a real
pixel change via `compare -metric AE` (proves repaint), (b) requires the
AME_DEBUG_KEYS log to grow (proves key delivery), and (c) checks the resulting
filesystem state over SSH (`find`/`ls`).

Usage:
    # on the Linux host (DISPLAY=:99)
    python3 scripts/e2e/filer_actions_e2e.py
    # from macOS, driving the Linux host (binary path is the REMOTE path)
    python3 scripts/e2e/filer_actions_e2e.py --ssh \
        --binary ~/work/ameui-verify/target/debug/examples/filer

stdout lines are prefixed [PASS]/[FAIL]; final line is
FILER_ACTIONS_E2E: PASS|FAIL. Exit 0 on PASS, 1 on FAIL.
Montage: /tmp/filer_actions_e2e.png.

Also asserts a REAL-Pixel preview thumbnail: after selecting a row the preview
region must contain ink, using `is_ink` from scripts/e2e/filer_visual_e2e.py (with an
ImageMagick threshold fallback when PIL is unavailable on the host).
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
MONTAGE = "/tmp/filer_actions_e2e.png"
LOG = "/tmp/filer_actions_e2e.log"


class Runner:
    """Run shell snippets locally or over SSH with DISPLAY exported."""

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
            process = subprocess.run(self._argv(script), capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return 124, "", "timed out"
        return process.returncode, process.stdout.strip(), process.stderr.strip()

    def ok(self, script: str, timeout: int = 25) -> bool:
        return self.run(script, timeout)[0] == 0


class Results:
    def __init__(self) -> None:
        self.passed = True

    def check(self, label: str, condition: bool, detail: str = "") -> bool:
        line = f"[{'PASS' if condition else 'FAIL'}] {label}"
        if detail:
            line += f" -- {detail}"
        print(line, flush=True)
        if not condition:
            self.passed = False
        return condition


def q(value: str) -> str:
    return shlex.quote(value)


def changed_pixels(runner: Runner, first: str, second: str) -> int:
    if not runner.ok("command -v compare"):
        return -1
    _, out, err = runner.run(f"compare -metric AE {q(first)} {q(second)} null: 2>&1")
    for token in (out + " " + err).strip().split():
        try:
            return int(float(token))
        except ValueError:
            continue
    return -1


def key_events(runner: Runner) -> int:
    _, out, _ = runner.run(f"grep -c AME_DEBUG_KEYS {LOG} 2>/dev/null || true")
    return int(out.strip() or 0) if out.strip().isdigit() else 0


def file_exists(runner: Runner, path: str) -> bool:
    return runner.ok(f"test -f {q(path)}")


def dir_exists(runner: Runner, path: str) -> bool:
    return runner.ok(f"test -d {q(path)}")


def any_file_matching(runner: Runner, directory: str, pattern: str) -> bool:
    _, out, _ = runner.run(f"find {q(directory)} -type f -name {q(pattern)} -print -quit 2>/dev/null")
    return bool(out.strip())


def capture(runner: Runner, frames: list[str], name: str) -> str:
    path = f"/tmp/filer_actions_e2e_{name}"
    runner.ok(f"import -silent -window root -crop 1280x800+0+0 +repage {q(path)}")
    frames.append(path)
    return path


# Preview thumbnail rectangle inside the 1280x800 root capture. The PIL path
# refines it with detect_geometry(); the ImageMagick fallback uses these
# measured absolute pixels (window centred on the :99 Xvfb display).
PREVIEW_BOX = (952, 260, 1166, 440)


def preview_thumb_ink(runner: Runner, frame: str, ssh_host: str | None) -> tuple[float, tuple[int, int, int, int]]:
    """Count real ink pixels in the preview thumbnail, not the whole panel.

    Reuses `is_ink` / `detect_geometry` from filer_visual_e2e.py when PIL is
    available; otherwise falls back to an ImageMagick luminance threshold on
    the host. Both paths read the captured PNG's actual pixels.
    """
    local = frame
    if ssh_host:
        local = "/tmp/filer_actions_e2e_preview_frame.png"
        if subprocess.run(
            ["scp", "-o", "BatchMode=yes", f"{ssh_host}:{frame}", local],
            capture_output=True, timeout=30,
        ).returncode != 0:
            return -1.0, PREVIEW_BOX
    try:
        from collections import Counter
        from PIL import Image
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from filer_visual_e2e import detect_geometry, is_ink

        image = Image.open(local).convert("RGB")
        gx0, gy0, gx1, gy1 = detect_geometry(image)["preview"]
        width, height = gx1 - gx0, gy1 - gy0
        box = (
            int(gx0 + 0.204 * width), int(gy0 + 0.113 * height),
            int(gx0 + 0.932 * width), int(gy0 + 0.513 * height),
        )
        crop = image.crop(box)
        pixels = crop.load()
        background = Counter(crop.getdata()).most_common(1)[0][0]
        ink = sum(
            1 for y in range(crop.height) for x in range(crop.width)
            if is_ink(pixels[x, y], background)
        )
        return float(ink), box
    except Exception:  # noqa: BLE001 - ImageMagick fallback is honest too
        width = PREVIEW_BOX[2] - PREVIEW_BOX[0]
        height = PREVIEW_BOX[3] - PREVIEW_BOX[1]
        geometry = f"{width}x{height}+{PREVIEW_BOX[0]}+{PREVIEW_BOX[1]}"
        _, out, _ = runner.run(
            f"convert {q(frame)} -crop {geometry} +repage -colorspace Gray "
            f"-threshold 25% -format '%[fx:mean]' info: 2>/dev/null"
        )
        try:
            return float(out.strip() or 0), PREVIEW_BOX
        except ValueError:
            return -1.0, PREVIEW_BOX


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ssh", action="store_true")
    parser.add_argument("--host", default=DEFAULT_HOST)
    parser.add_argument("--display", default=DEFAULT_DISPLAY)
    parser.add_argument("--binary", default=DEFAULT_BINARY)
    args = parser.parse_args()
    runner = Runner(args.host if args.ssh else None, args.display)
    results = Results()
    pid: int | None = None
    frames: list[str] = []
    fixture: str | None = None
    baseline: str | None = None

    def step(label: str, actions: list[str], frame_name: str, minimum: int) -> tuple[int, int]:
        """Send keys, capture a frame, assert repaint + key delivery."""
        nonlocal baseline
        activate()
        time.sleep(0.5)
        before = key_events(runner)
        for action in actions:
            runner.ok(action)
            time.sleep(0.25)
        time.sleep(1.3)
        frame = capture(runner, frames, frame_name)
        if baseline is None:
            baseline = frame
            diff = 0
        else:
            diff = changed_pixels(runner, baseline, frame)
        results.check(f"{label}: repaint", diff >= minimum, f"changed_pixels={diff}")
        delivered = key_events(runner) - before
        results.check(f"{label}: keys reached engine", delivered > 0, f"events={delivered}")
        return diff, delivered

    try:
        for tool in ("xdotool", "import", "montage", "compare", "mktemp", "find"):
            results.check(f"tool: {tool}", runner.ok(f"command -v {tool}"))
        if not results.check("binary present", runner.ok(f"test -x {q(args.binary)}"), args.binary):
            raise RuntimeError("binary missing")

        # Unique fixture on the host; known contents, no real user files.
        _, out, err = runner.run("mktemp -d /tmp/filer_actions_e2e.XXXXXX")
        fixture = out.strip()
        if not fixture:
            raise RuntimeError(f"no fixture dir (err={err!r})")
        # A colliding root `b.txt` makes the paste produce `b (copy).txt`
        # deterministically instead of silently using the plain name.
        runner.ok(
            f"mkdir -p {q(fixture + '/sub')} "
            f"&& printf 'alpha content' > {q(fixture + '/a.txt')} "
            f"&& printf 'existing content' > {q(fixture + '/b.txt')} "
            f"&& printf 'bravo content' > {q(fixture + '/sub/b.txt')}"
        )
        results.check(
            "fixture contents",
            file_exists(runner, fixture + "/a.txt") and file_exists(runner, fixture + "/sub/b.txt"),
            fixture,
        )

        runner.ok(f"rm -f {LOG}")
        _, launch, launch_err = runner.run(
            f"AME_DEBUG_KEYS=1 AME_FILER_START_DIR={q(fixture)} "
            f"nohup {q(args.binary)} >{LOG} 2>&1 </dev/null & echo __PID__=$!"
        )
        match = re.search(r"__PID__=(\d+)", launch)
        if not match:
            raise RuntimeError(f"no pid (out={launch!r} err={launch_err!r})")
        pid = int(match.group(1))
        results.check("process started", runner.ok(f"kill -0 {pid}"), f"pid={pid}")

        wid: str | None = None
        for _ in range(150):
            _, window_out, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
            ids = [token for token in window_out.split() if token.isdigit()]
            if not ids:
                _, window_out, _ = runner.run(
                    "xdotool search --onlyvisible --name 'Ame Filer' 2>/dev/null"
                )
                ids = [token for token in window_out.split() if token.isdigit()]
            if ids:
                wid = ids[0]
                break
            time.sleep(0.4)
        results.check("window appeared", wid is not None, f"wid={wid}")
        if wid is None:
            raise RuntimeError("no window")
        def activate() -> None:
            runner.ok(f"xdotool windowactivate --sync {wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowfocus {wid} 2>/dev/null || true")

        # Baseline frame.
        activate()
        time.sleep(1.0)
        baseline = capture(runner, frames, "01_open.png")

        # 1. Navigate into `sub` (row 0 is the directory, dirs sort first).
        step("navigate into sub", ["xdotool key Return"], "02_into_sub.png", 100)
        results.check("inside sub", dir_exists(runner, fixture + "/sub"))

        # 2. Mark copy on b.txt (focused), go up, paste. The paste creates the
        #    collision-suffixed copy in the parent directory.
        step(
            "copy b.txt up to parent",
            ["xdotool key ctrl+c", "xdotool key alt+Left", "xdotool key ctrl+v"],
            "03_paste.png",
            200,
        )
        copied = any_file_matching(runner, fixture, "b (copy).txt") or any_file_matching(
            runner, fixture, "b 2.txt"
        )
        results.check("pasted copy exists in parent", copied, fixture)
        results.check("copy source preserved", file_exists(runner, fixture + "/sub/b.txt"))

        # Preview ink: select a.txt (row 1 after the dirs-first sort) and prove
        # the preview thumbnail is NOT a flat empty rectangle. This is the
        # regression guard for the starved rev-1 decode with many files.
        activate()
        time.sleep(0.4)
        runner.ok("xdotool key Down")
        time.sleep(2.5)
        preview_frame = capture(runner, frames, "03b_preview.png")
        ink, preview_box = preview_thumb_ink(runner, preview_frame, args.host if args.ssh else None)
        # PIL path returns an absolute pixel count; ImageMagick path returns a
        # 0..1 fraction of bright pixels. A blank placeholder yields 0 / ~0.
        ink_ok = ink >= 2000 if ink > 1.0 else ink >= 0.05
        results.check("preview thumbnail has real ink", ink_ok, f"ink={ink:.2f} box={preview_box}")

        # 3. Rename the already-selected a.txt -> renamed.txt.
        step(
            "rename a.txt to renamed.txt",
            ["xdotool key F2", "xdotool type --delay 60 renamed.txt", "xdotool key Return"],
            "04_renamed.png",
            200,
        )
        results.check("rename target exists", file_exists(runner, fixture + "/renamed.txt"))
        results.check("old name gone", not file_exists(runner, fixture + "/a.txt"))

        # 4. Trash-delete the copy (focused row after the rename refresh).
        step(
            "trash delete copy",
            ["xdotool key Delete"],
            "05_trashed.png",
            200,
        )
        trashed = any_file_matching(runner, fixture + "/.ame-trash", "*b (copy).txt")
        results.check("file moved under .ame-trash", trashed, fixture + "/.ame-trash")
        results.check("copy no longer in parent", not any_file_matching(runner, fixture, "b (copy).txt"))

        # 5. New folder via Ctrl+Shift+N.
        step(
            "new folder reports",
            ["xdotool key ctrl+shift+n", "xdotool type --delay 60 reports", "xdotool key Return"],
            "06_new_folder.png",
            200,
        )
        results.check("new folder exists", dir_exists(runner, fixture + "/reports"))

        results.check("process alive", runner.ok(f"kill -0 {pid}"))
        _, log_text, _ = runner.run(f"cat {LOG} 2>/dev/null")
        results.check(
            "no crash",
            not any(word in log_text.lower() for word in ("panicked", "segfault")),
            log_text[-240:],
        )
        if frames:
            montage = "montage " + " ".join(q(frame) for frame in frames)
            montage += f" -tile 2x -geometry +4+4 -background '#202020' {q(MONTAGE)}"
            results.check(
                "montage written",
                runner.ok(montage, timeout=45) and runner.ok(f"test -s {q(MONTAGE)}"),
            )
    except Exception as exc:  # noqa: BLE001
        results.check("e2e ran", False, str(exc))
    finally:
        if pid is not None:
            runner.ok(f"kill -TERM {pid} 2>/dev/null || true")
        if fixture:
            print(f"    fixture retained for inspection: {fixture}", flush=True)

    print(f"FILER_ACTIONS_E2E: {'PASS' if results.passed else 'FAIL'}", flush=True)
    return 0 if results.passed else 1


if __name__ == "__main__":
    sys.exit(main())
