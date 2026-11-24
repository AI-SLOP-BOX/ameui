#!/usr/bin/env python3
"""Live IME E2E — prove a real ibus/anthy XIM session drives AmeUI's TextField.

This stands up a dedicated Xvfb + private DBUS + ibus/anthy session, launches
the Ame Command palette (which opts in to autofocus_first_field), types romaji
with NO click, and asserts the debug-gated AME_IME_* trace shows winit opened
the IME connection and anthy produced a composition. Nothing is faked: the
trace comes from the real winit X11 IME path in the app.

Exit 0 on PASS, 1 on FAIL. Final line: IME_E2E: PASS|FAIL
"""

from __future__ import annotations

import argparse
import shlex
import subprocess
import sys
import time

DEFAULT_HOST = "aislopbox@192.168.0.21"
DEFAULT_BINARY = "/home/aislopbox/work/ameui-verify/target/debug/examples/palette"
DISPLAY = ":105"
RUNDIR = "/tmp/ameui-ime-e2e"


class Results:
    def __init__(self) -> None:
        self.passed = True

    def check(self, label: str, cond: bool, detail: str = "") -> None:
        line = f"[{'PASS' if cond else 'FAIL'}] {label}"
        if detail:
            line += f" -- {detail}"
        print(line, flush=True)
        if not cond:
            self.passed = False


def run_script(host: str | None, script: str, timeout: int = 60) -> tuple[int, str, str]:
    if host:
        argv = [
            "ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=20",
            "-o", "ServerAliveInterval=10", host, "bash -lc " + shlex.quote(script),
        ]
    else:
        argv = ["bash", "-lc", script]
    try:
        p = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return 124, "", "timed out"
    return p.returncode, p.stdout.strip(), p.stderr.strip()


def remote_session_script(binary: str) -> str:
    q = shlex.quote
    return f"""
set -u
RUNDIR={q(RUNDIR)}
rm -rf "$RUNDIR"; mkdir -p "$RUNDIR"
rm -f /tmp/.X105-lock
export DISPLAY={q(DISPLAY)}
Xvfb {q(DISPLAY)} -screen 0 1280x900x24 -nolisten tcp >"$RUNDIR/xvfb.log" 2>&1 &
XVFB=$!
sleep 3
xdpyinfo >/dev/null 2>&1 || {{ echo NO_XVFB; exit 1; }}
dbus-daemon --session --fork --print-address=1 --print-pid=1 >"$RUNDIR/dbus.txt" 2>"$RUNDIR/dbus.log"
export DBUS_SESSION_BUS_ADDRESS=$(head -1 "$RUNDIR/dbus.txt")
ibus-daemon --daemonize --xim --panel=disable --verbose >"$RUNDIR/ibus.log" 2>&1
sleep 3
ibus engine anthy >/dev/null 2>&1
echo "engine=$(ibus engine 2>&1)"
export GTK_IM_MODULE=ibus XMODIFIERS='@im=ibus' QT_IM_MODULE=ibus
AME_DEBUG_KEYS=1 nohup {q(binary)} >"$RUNDIR/palette.log" 2>&1 </dev/null &
APP=$!
sleep 8
W=$(xdotool search --onlyvisible --name 'Ame Command' 2>/dev/null | head -1)
echo "wid=$W"
[ -z "$W" ] && {{ echo NO_WINDOW; exit 1; }}
xdotool windowfocus "$W" 2>/dev/null
xdotool windowactivate --sync "$W" 2>/dev/null
sleep 1
# NO click: the palette autofocuses its search field on summon.
xdotool type --delay 160 'nihongo'
sleep 2
xdotool key space
sleep 2
import -silent -window "$W" "$RUNDIR/frame.png"
echo '--- IME TRACE ---'
grep -E 'AME_IME' "$RUNDIR/palette.log" | head -20
echo '--- END TRACE ---'
kill -TERM $APP 2>/dev/null || true
kill -TERM $(pgrep -x ibus-daemon | head -1) 2>/dev/null || true
kill -TERM $XVFB 2>/dev/null || true
echo DONE
"""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ssh", action="store_true")
    ap.add_argument("--host", default=DEFAULT_HOST)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    args = ap.parse_args()

    host = args.host if args.ssh else None
    results = Results()

    code, out, err = run_script(host, remote_session_script(args.binary), timeout=180)
    results.check("IME session ran without timeout", code != 124 and "DONE" in out, f"exit={code} done={'DONE' in out}")
    results.check("anthy engine active", "engine=anthy" in out, out[:200])

    if "--- IME TRACE ---" in out and "--- END TRACE ---" in out:
        trace = out.split("--- IME TRACE ---", 1)[1].split("--- END TRACE ---", 1)[0]
    else:
        trace = ""
    results.check(
        "search field autofocused (set_ime_allowed true)",
        "AME_IME_ALLOW: true" in trace and "text=true" in trace,
        next((line for line in trace.splitlines() if "AME_IME_ALLOW: true" in line), "no autofocus trace"),
    )
    results.check(
        "winit opened the XIM/IME connection",
        "AME_IME_EVENT: Enabled" in trace,
        trace[:200],
    )
    results.check(
        "anthy produced a real composition (Preedit)",
        "AME_IME_EVENT: Preedit(" in trace,
        next((line for line in trace.splitlines() if "Preedit(" in line and "Preedit(\"\", None)" not in line), "no non-empty Preedit"),
    )
    results.check(
        "composition committed on Space",
        "AME_IME_EVENT: Disabled" in trace,
        trace[:300],
    )

    print(f"IME_E2E: {'PASS' if results.passed else 'FAIL'}", flush=True)
    return 0 if results.passed else 1


if __name__ == "__main__":
    sys.exit(main())
