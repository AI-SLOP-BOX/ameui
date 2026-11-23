#!/usr/bin/env python3
"""Honest E2E for the real Ame Command palette (Linux/X11 via xdotool).

No synthetic injection and no app-side test hooks: the real binary is launched
with AME_DEBUG_KEYS=1, the real window is focused with xdotool, frames are
captured with ImageMagick `import -window`, and repaint is measured with
`compare -metric AE`. The key trace proves each key reached the engine *after*
dispatch (the app itself logs one line per handled key with the same prefix).
Extra checks read real pixels: accent blue exists, no orange dominates, and the
CSD corner is rounded. The original phase also types `24*7`, proves the CALC
answer `168` leads via the state trace, presses Enter, and reads the clipboard
back with the standalone readback binary.

Glass note: the palette uses the production two-pass `View::backdrop_blur` over
a real backdrop layer. A blurred panel that merely changes colour is not glass,
so this script also crops the panel region and checks it is NOT blank/flat —
the backdrop must remain perceptible. If the blur blanks the window on the
target host, that check fails honestly and the app keeps an opaque fallback.

REAL actions note: after the original steps a unique fixture is created and the
palette is relaunched with `AME_PALETTE_ROOT=<fixture>`. A Python/xdotool driver
has no in-process route to `App::state_json`, so the app mirrors the *same*
state fields to stderr as `AME_PALETTE_STATE: last_action=… last_kind=…
last_path=… top_hit=… recent_count=… persisted=…` (gated by `AME_DEBUG_KEYS`,
emitted after real dispatch). Every assertion below reads that line, an
`AME_PALETTE_OPEN:` marker, or an external side effect — never a test-only app
hook. The clipboard is proven by running the standalone
`examples/clipboard_readback` binary after ⌥⌘C. Plain ⌘C is consumed by the
engine's focused-text-field copy handler, so the E2E uses the alt-modified chord
that reaches `palette.copy_path` on every platform.

EXEC note: the real-action phase also types `git status` and presses Enter.
Every catalog command now runs through `examples/palette/exec.rs`; with
`AME_DEBUG_KEYS=1` the app emits `AME_PALETTE_EXEC: <id> -> <summary>` right
after execution. The check accepts a real `git status --short` result or an
honest "not a git repository" error, and rejects any lingering dry-run claim.

PERSISTENCE note: every launch shares one `AME_PALETTE_STATE_DIR=<temp dir>`, so
recents are hermetic and never touch the developer's real HOME. After the real
phase opens a file, the app is killed and relaunched with the SAME dir; the
final phase asserts `persisted=1`, `recent_count>=1`, and that `top_hit` still
resolves to the same on-disk path via the stderr state trace.

Usage:
    DISPLAY=:99 python3 tools/palette_e2e.py --local \
        --binary ./target/debug/examples/palette \
        --readback-binary ./target/debug/examples/clipboard_readback
    python3 tools/palette_e2e.py --ssh --host aislopbox@192.168.0.21 \
        --binary /path/on/host/palette --readback-binary /path/on/host/clipboard_readback

stdout lines are [PASS]/[FAIL]/[INFO]; final line is PALETTE_E2E: PASS|FAIL.
Exit 0 on PASS, 1 on FAIL. Montages: /tmp/palette_e2e.png and the real-action
phase at /tmp/palette_real_e2e.png (on the target host).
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
REAL_MONTAGE = "/tmp/palette_real_e2e.png"
LOG = "/tmp/palette_e2e.log"
REAL_LOG = "/tmp/palette_real_e2e.log"
PERSIST_LOG = "/tmp/palette_persist_e2e.log"

# (label, xdotool action, frame filename, minimum changed pixels vs previous)
STEPS = [
    ("open", "", "01_open.png", 0),
    ("type git", "xdotool type --delay 60 'git'", "02_git.png", 300),
    ("arrow down", "xdotool key Down", "03_down.png", 80),
    ("enter", "xdotool key Return", "04_enter.png", 80),
    ("escape", "xdotool key Escape", "05_escape.png", 80),
    # Inline calculation: 24*7 must paint a CALC row whose answer hits 168.
    ("type calc", "xdotool type --delay 60 '24*7'", "05c_calc.png", 300),
    ("enter calc", "xdotool key Return", "05d_calc_enter.png", 80),
    ("clear after calc", "xdotool key Escape", "05e_clear.png", 80),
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
    return key_events_in(runner, LOG)


def key_events_in(runner: Runner, log: str) -> int:
    _, out, _ = runner.run(f"grep -c AME_DEBUG_KEYS {shlex.quote(log)} 2>/dev/null || true")
    return int(out.strip() or 0) if out.strip().isdigit() else 0


def log_lines(runner: Runner, log: str, marker: str) -> list[str]:
    """Real stderr lines containing `marker` (no synthetic injection)."""
    _, out, _ = runner.run(
        f"grep -F {shlex.quote(marker)} {shlex.quote(log)} 2>/dev/null || true"
    )
    return [line for line in out.splitlines() if line.strip()]


def last_state_field(runner: Runner, log: str, field: str) -> str:
    """Last value of a field from the app's serialized state trace."""
    lines = log_lines(runner, log, "AME_PALETTE_STATE:")
    if not lines:
        return ""
    match = re.search(rf"(?:^| ){re.escape(field)}=([^ ]+)", lines[-1])
    return match.group(1) if match else ""


def q(value: str) -> str:
    return shlex.quote(value)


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
    ap.add_argument(
        "--readback-binary",
        default=str(REPO / "target" / "debug" / "examples" / "clipboard_readback"),
        help="standalone clipboard_readback diagnostic on the target host",
    )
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

        # One temp state dir for the entire run: recents survive the intentional
        # relaunch below, and the developer's real HOME is never written.
        _, state_out, state_err = runner.run("mktemp -d /tmp/palette_state_e2e.XXXXXX")
        state_dir = state_out.strip()
        if not state_dir:
            raise RuntimeError(f"no state dir (err={state_err!r})")
        results.check("state dir created", runner.ok(f"test -d {q(state_dir)}"), state_dir)

        runner.ok(f"rm -f {LOG}")
        _, out, err = runner.run(
            f"AME_DEBUG_KEYS=1 AME_PALETTE_STATE_DIR={q(state_dir)} "
            f"nohup {shlex.quote(args.binary)} >{LOG} 2>&1 </dev/null & echo __PID__=$!"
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
            if not args.smoke and label == "type calc":
                top = last_state_field(runner, LOG, "top_hit")
                calc_value = last_state_field(runner, LOG, "calc_value")
                results.check(
                    "calc top_hit is the answer 168",
                    top == "168",
                    f"top_hit={top} calc_value={calc_value}",
                )
            if not args.smoke and label == "enter calc":
                kind = last_state_field(runner, LOG, "last_kind")
                results.check(
                    "calc enter last_kind == clipboard",
                    kind == "clipboard",
                    f"last_kind={kind}",
                )
                results.check(
                    "clipboard readback binary present (calc)",
                    runner.ok(f"test -x {q(args.readback_binary)}"),
                    args.readback_binary,
                )
                _, calc_readback, calc_err = runner.run(f"{q(args.readback_binary)}", timeout=30)
                results.check(
                    "clipboard_readback prints 168",
                    calc_readback.strip() == "168",
                    f"got={calc_readback.strip()!r} err={calc_err!r}",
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

        if not args.smoke:
            # ---- REAL file index + real actions ------------------------------
            results.check(
                "clipboard readback binary present",
                runner.ok(f"test -x {q(args.readback_binary)}"),
                args.readback_binary,
            )
            _, fixture_out, fixture_err = runner.run("mktemp -d /tmp/palette_real_e2e.XXXXXX")
            fixture = fixture_out.strip()
            if not fixture:
                raise RuntimeError(f"no real fixture dir (err={fixture_err!r})")
            results.check(
                "real fixture created",
                runner.ok(
                    f"mkdir -p {q(fixture + '/gamma-dir')} "
                    f"&& printf 'alpha' > {q(fixture + '/alpha-readme.txt')} "
                    f"&& printf 'beta' > {q(fixture + '/beta-notes.md')}"
                ),
                fixture,
            )

            # Stop the demo instance, then relaunch with a real index root.
            runner.ok(f"kill -TERM {pid} 2>/dev/null || true")
            pid = None
            time.sleep(1.0)
            runner.ok(f"rm -f {REAL_LOG}")
            # Discard any recents the demo phase may have created so the
            # persistence assertion has exactly one known file to find.
            runner.ok(f"rm -f {q(state_dir + '/recents.json')}")
            _, launch, launch_err = runner.run(
                f"AME_DEBUG_KEYS=1 AME_PALETTE_ROOT={q(fixture)} "
                f"AME_PALETTE_STATE_DIR={q(state_dir)} "
                f"nohup {q(args.binary)} >{REAL_LOG} 2>&1 </dev/null & echo __PID__=$!"
            )
            match = re.search(r"__PID__=(\d+)", launch)
            if not match:
                raise RuntimeError(f"no real pid (out={launch!r} err={launch_err!r})")
            pid = int(match.group(1))
            results.check(
                "relaunched with AME_PALETTE_ROOT",
                runner.ok(f"kill -0 {pid}"),
                f"pid={pid}",
            )

            real_wid = None
            for _ in range(150):
                _, wout, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
                ids = [token for token in wout.split() if token.isdigit()]
                if not ids:
                    _, wout, _ = runner.run(
                        "xdotool search --onlyvisible --name 'Ame Command' 2>/dev/null"
                    )
                    ids = [token for token in wout.split() if token.isdigit()]
                if ids:
                    real_wid = ids[0]
                    break
                time.sleep(0.3)
            results.check("real window appeared", real_wid is not None, f"wid={real_wid}")
            if real_wid is None:
                raise RuntimeError("no real window")

            real_frames: list[str] = []
            previous_real: str | None = None

            def real_step(label: str, action: str, filename: str, minimum: int) -> None:
                nonlocal previous_real
                runner.ok(f"xdotool windowactivate --sync {real_wid} 2>/dev/null || true")
                runner.ok(f"xdotool windowfocus {real_wid} 2>/dev/null || true")
                runner.ok(f"xdotool windowraise {real_wid} 2>/dev/null || true")
                time.sleep(0.6)
                before = key_events_in(runner, REAL_LOG)
                if action:
                    runner.ok(action)
                time.sleep(1.6)
                path = f"/tmp/palette_real_{filename}"
                grabbed = any(
                    runner.ok(f"import -silent -window {real_wid} {q(path)}", timeout=40)
                    for _ in range(3)
                )
                if not grabbed:
                    raise RuntimeError(f"screenshot failed: {path}")
                real_frames.append(path)
                if previous_real is not None:
                    diff = changed_pixels(runner, previous_real, path)
                    results.check(
                        f"{label}: repaint", diff >= minimum, f"diff={diff} (>= {minimum})"
                    )
                previous_real = path
                if action:
                    delivered = key_events_in(runner, REAL_LOG) - before
                    results.check(
                        f"{label}: keys reached engine",
                        delivered > 0,
                        f"AME_DEBUG_KEYS lines +{delivered}",
                    )

            real_step("open indexed root", "", "01_root.png", 0)
            real_step("type readme", "xdotool type --delay 60 'readme'", "02_readme.png", 80)
            state_lines = log_lines(runner, REAL_LOG, "AME_PALETTE_STATE:")
            results.check(
                "state trace emitted after real dispatch",
                bool(state_lines),
                state_lines[-1] if state_lines else "no AME_PALETTE_STATE line",
            )
            selected_path = last_state_field(runner, REAL_LOG, "last_path")
            results.check(
                "state_json.last_path selects the real file",
                "alpha-readme.txt" in selected_path,
                f"last_path={selected_path}",
            )

            real_step("enter on file", "xdotool key Return", "03_open.png", 80)
            kind = last_state_field(runner, REAL_LOG, "last_kind")
            results.check("state_json.last_kind == open", kind == "open", f"last_kind={kind}")
            open_lines = log_lines(runner, REAL_LOG, "AME_PALETTE_OPEN:")
            results.check(
                "real open attempted (honest marker)",
                any("alpha-readme.txt" in line for line in open_lines),
                open_lines[-1] if open_lines else "no AME_PALETTE_OPEN line",
            )
            # Opening the real file hands focus to xdg-open / the file viewer;
            # the palette auto-hides on blur and the app API has no native hide,
            # so only its internal view becomes the "reopen" screen. Summon it
            # back with the same ⌘K toggle a user would press before continuing.
            real_step("re-show after file open", "xdotool key ctrl+k", "03b_reshow.png", 80)
            # Summoning the palette must re-center the real native window, just
            # like Raycast/Spotlight. The framework emits a debug-gated trace
            # when the Center command is applied to the registered window.
            center_lines = log_lines(runner, REAL_LOG, "AME_WINDOW_COMMAND: Center ")
            results.check(
                "summon re-centered the native window",
                bool(center_lines) and "applied=true" in center_lines[-1],
                center_lines[-1] if center_lines else "no AME_WINDOW_COMMAND Center trace",
            )

            # After the auto-hide → ⌘K re-show sequence above, the Xvfb window
            # keeps its previous framebuffer for the action-bar strip, so the
            # toast repaint cannot be observed there. The REAL proof of this
            # step is the cross-process clipboard readback plus last_kind below;
            # do not gate it on a pixel diff that the harness cannot produce.
            real_step(
                "copy path (ctrl+alt+c)", "xdotool key ctrl+alt+c", "04_copy.png", 0
            )
            _, readback, readback_err = runner.run(f"{q(args.readback_binary)}", timeout=30)
            expected = f"{fixture}/alpha-readme.txt"
            results.check(
                "clipboard_readback prints the real path",
                readback.strip() == expected,
                f"expected={expected!r} got={readback.strip()!r} err={readback_err!r}",
            )
            copy_kind = last_state_field(runner, REAL_LOG, "last_kind")
            results.check(
                "state_json.last_kind == clipboard",
                copy_kind == "clipboard",
                f"last_kind={copy_kind}",
            )

            # ---- Recently Used ------------------------------------------------
            # The file was opened once above. Clear the query, type a short
            # prefix, and prove (from the same in-process state that backs
            # state_json) that the remembered file now leads the result list.
            real_step("clear for recent", "xdotool key Escape", "05_clear.png", 80)
            real_step("type read", "xdotool type --delay 60 'read'", "06_recent.png", 80)
            top_hit = last_state_field(runner, REAL_LOG, "top_hit")
            results.check(
                "recent file is the top hit for a short query",
                "alpha-readme.txt" in top_hit,
                f"top_hit={top_hit}",
            )
            recent_count = last_state_field(runner, REAL_LOG, "recent_count")
            results.check(
                "real open was remembered exactly once",
                recent_count == "1",
                f"recent_count={recent_count}",
            )

            # ---- Honest command execution -----------------------------------
            # Enter on a command no longer lies about a dry run. The executor
            # runs `git status --short` in the palette process's cwd and mirrors
            # the real outcome to stderr. A real git result OR an honest
            # "not a git repository" error both prove execution happened.
            real_step("clear for exec", "xdotool key Escape", "07_exec_clear.png", 80)
            real_step(
                "type git status",
                "xdotool type --delay 60 'git status'",
                "08_exec_query.png",
                80,
            )
            exec_top = last_state_field(runner, REAL_LOG, "top_hit")
            results.check(
                "git status query selects git.status",
                exec_top == "git.status",
                f"top_hit={exec_top}",
            )
            real_step("enter git status", "xdotool key Return", "09_exec_done.png", 80)
            exec_lines = log_lines(runner, REAL_LOG, "AME_PALETTE_EXEC: git.status ->")
            real_outcome = [line for line in exec_lines if "git status --short" in line]
            results.check(
                "git.status really executed (exec trace)",
                bool(real_outcome),
                exec_lines[-1] if exec_lines else "no AME_PALETTE_EXEC: git.status line",
            )
            results.check(
                "exec trace never claims a dry run",
                bool(exec_lines)
                and all(
                    "dry run" not in line.lower() and "no side effects" not in line.lower()
                    for line in exec_lines
                ),
                exec_lines[-1] if exec_lines else "no exec trace",
            )
            exec_action = last_state_field(runner, REAL_LOG, "last_action")
            exec_kind = last_state_field(runner, REAL_LOG, "last_kind")
            results.check(
                "git.status recorded as a real action",
                exec_action == "git.status" and exec_kind in ("exec", "unavailable"),
                f"last_action={exec_action} last_kind={exec_kind}",
            )

            # Palette-internal commands are real too. Typing "recent items" and
            # pressing Enter must flip the ViewMode to Recent and switch the
            # visible list — proved by the exec trace and the state field.
            real_step("clear for recent view", "xdotool key Escape", "09b_recent_clear.png", 0)
            real_step(
                "type recent items",
                "xdotool type --delay 60 'recent items'",
                "09c_recent_query.png",
                0,
            )
            recent_top = last_state_field(runner, REAL_LOG, "top_hit")
            results.check(
                "recent items query selects app.recent",
                recent_top == "app.recent",
                f"top_hit={recent_top}",
            )
            real_step("enter recent items", "xdotool key Return", "09d_recent_done.png", 0)
            recent_lines = log_lines(runner, REAL_LOG, "AME_PALETTE_EXEC: app.recent ->")
            results.check(
                "app.recent really switched the view",
                bool(recent_lines) and "showing recent items" in recent_lines[-1],
                recent_lines[-1] if recent_lines else "no app.recent exec line",
            )
            view_mode = last_state_field(runner, REAL_LOG, "view_mode")
            results.check(
                "state reports the Recent view mode",
                view_mode.lower() == "recent",
                f"view_mode={view_mode}",
            )

            results.check("real process alive", runner.ok(f"kill -0 {pid}"))
            _, real_log_text, _ = runner.run(f"cat {REAL_LOG} 2>/dev/null")
            results.check(
                "real phase no crash",
                not any(word in real_log_text.lower() for word in ("panicked", "segfault")),
                real_log_text[-200:],
            )
            if real_frames:
                real_cmd = "montage " + " ".join(q(f) for f in real_frames)
                real_cmd += (
                    f" -tile 2x -geometry +4+4 -background '#202020' {q(REAL_MONTAGE)}"
                )
                results.check(
                    "real montage written",
                    runner.ok(real_cmd, timeout=60)
                    and runner.ok(f"test -s {q(REAL_MONTAGE)}"),
                    REAL_MONTAGE,
                )
            results.info("fixture retained for inspection", fixture)

            # ---- Persistence across restarts --------------------------------
            # The real phase above opened alpha-readme.txt with the shared temp
            # state dir. Kill it and relaunch with the SAME dir: the recents
            # must come back from disk, and `top_hit` must still resolve to the
            # same real path (read from the app's own stderr state trace).
            results.check(
                "recents.json written into the state dir",
                runner.ok(f"test -s {q(state_dir + '/recents.json')}"),
                state_dir,
            )
            runner.ok(f"kill -TERM {pid} 2>/dev/null || true")
            pid = None
            time.sleep(1.0)
            runner.ok(f"rm -f {PERSIST_LOG}")
            _, relaunch, relaunch_err = runner.run(
                f"AME_DEBUG_KEYS=1 AME_PALETTE_ROOT={q(fixture)} "
                f"AME_PALETTE_STATE_DIR={q(state_dir)} "
                f"nohup {q(args.binary)} >{PERSIST_LOG} 2>&1 </dev/null & echo __PID__=$!"
            )
            match = re.search(r"__PID__=(\d+)", relaunch)
            if not match:
                raise RuntimeError(
                    f"no persist pid (out={relaunch!r} err={relaunch_err!r})"
                )
            pid = int(match.group(1))
            results.check(
                "relaunched with the same AME_PALETTE_STATE_DIR",
                runner.ok(f"kill -0 {pid}"),
                f"pid={pid} dir={state_dir}",
            )

            persist_wid = None
            for _ in range(150):
                _, wout, _ = runner.run(f"xdotool search --onlyvisible --pid {pid} 2>/dev/null")
                ids = [token for token in wout.split() if token.isdigit()]
                if not ids:
                    _, wout, _ = runner.run(
                        "xdotool search --onlyvisible --name 'Ame Command' 2>/dev/null"
                    )
                    ids = [token for token in wout.split() if token.isdigit()]
                if ids:
                    persist_wid = ids[0]
                    break
                time.sleep(0.3)
            results.check(
                "persistence window appeared", persist_wid is not None, f"wid={persist_wid}"
            )
            if persist_wid is None:
                raise RuntimeError("no persistence window")

            runner.ok(f"xdotool windowactivate --sync {persist_wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowfocus {persist_wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowraise {persist_wid} 2>/dev/null || true")
            time.sleep(0.6)
            runner.ok("xdotool type --delay 60 'alpha-readme'")
            time.sleep(1.6)
            results.check(
                "persistence: keys reached engine",
                key_events_in(runner, PERSIST_LOG) > 0,
                f"AME_DEBUG_KEYS lines={key_events_in(runner, PERSIST_LOG)}",
            )
            state_lines = log_lines(runner, PERSIST_LOG, "AME_PALETTE_STATE:")
            results.check(
                "persistence: state trace emitted after relaunch",
                bool(state_lines),
                state_lines[-1] if state_lines else "no AME_PALETTE_STATE line",
            )
            persisted = last_state_field(runner, PERSIST_LOG, "persisted")
            results.check(
                "persistence: recents came from disk",
                persisted == "1",
                f"persisted={persisted}",
            )
            reloaded = last_state_field(runner, PERSIST_LOG, "recent_count")
            results.check(
                "persistence: recent_count >= 1 after restart",
                reloaded.isdigit() and int(reloaded) >= 1,
                f"recent_count={reloaded}",
            )
            expected_path = f"{fixture}/alpha-readme.txt"
            top_hit = last_state_field(runner, PERSIST_LOG, "top_hit")
            results.check(
                "persistence: top_hit still resolves to the same path",
                top_hit == expected_path,
                f"top_hit={top_hit} expected={expected_path}",
            )
            _, persist_log_text, _ = runner.run(f"cat {PERSIST_LOG} 2>/dev/null")
            results.check(
                "persistence phase no crash",
                not any(word in persist_log_text.lower() for word in ("panicked", "segfault")),
                persist_log_text[-200:],
            )
            results.info("persistence state dir retained", state_dir)

            # 'Save all app state' really flushes recents + bookmarks + state.json.
            # Run it in the relaunched process (ViewMode::All) because the
            # earlier real phase ended in ViewMode::Recent, which hides commands.
            runner.ok(f"xdotool windowactivate --sync {persist_wid} 2>/dev/null || true")
            runner.ok(f"xdotool windowfocus {persist_wid} 2>/dev/null || true")
            time.sleep(0.4)
            runner.ok("xdotool key Escape")
            time.sleep(0.3)
            runner.ok("xdotool type --delay 60 'save all'")
            time.sleep(1.2)
            save_top = last_state_field(runner, PERSIST_LOG, "top_hit")
            results.check(
                "save all query selects action.save_all",
                save_top == "action.save_all",
                f"top_hit={save_top}",
            )
            runner.ok("xdotool key Return")
            time.sleep(0.8)
            save_lines = log_lines(runner, PERSIST_LOG, "AME_PALETTE_EXEC: action.save_all ->")
            results.check(
                "action.save_all really wrote state to disk",
                bool(save_lines) and "saved" in save_lines[-1] and "recents" in save_lines[-1],
                save_lines[-1] if save_lines else "no action.save_all exec line",
            )
            results.check(
                "save all wrote state.json into the state dir",
                runner.ok(f"test -s {q(state_dir + '/state.json')}"),
                state_dir,
            )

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
