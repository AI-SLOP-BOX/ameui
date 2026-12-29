# IME and clipboard runtime verification

`tests/platform_runtime_harness.rs` exercises the deterministic composition
timeline (preedit, update, commit, cancel, selection replacement) and rich
clipboard validation/fallback extraction on every OS in CI:

```sh
cargo test --locked --test platform_runtime_harness
python3 scripts/verify_native_ime.py --self-test
```

## Real OS smoke harness

The live checks are opt-in because they need a logged-in desktop session and a
real input method. Build and run both the native clipboard round trip and the
live IME trace on the current OS with:

```sh
python3 scripts/smoke_ime_clipboard.py
```

The script builds `amec` and `examples/clipboard_smoke.rs`, then runs:

1. `AMEUI_PLATFORM_SMOKE=1 target/debug/examples/clipboard_smoke` — plain text,
   HTML with plain fallback, RTF, and Linux PRIMARY selection round trips.
2. `scripts/verify_native_ime.py --amec target/debug/amec --require-ime-event`
   — starts the built-in Japanese text-field probe and asserts that
   `AME_DEBUG_IME=1` emitted `ime_allowed=true`, a finite positive
   `ime_cursor_area`, and an IME event after native key injection.

Use `--skip-clipboard` or `--skip-ime` to run one half, and
`--expected-commit 日本` to require a specific committed string.

### macOS

Run from a Terminal with Accessibility permission for synthetic input:

```sh
python3 scripts/smoke_ime_clipboard.py --expected-commit 日本
```

- The IME probe is typed through System Events (`osascript`) after switching to
  the Japanese input source. Grant Terminal/System Events Accessibility access
  first.
- The clipboard example verifies NSPasteboard plain text, HTML, RTF, and the
  plain-text fallback from both rich flavors.
- Manual check: copy HTML/RTF from another app and paste into an AmeUI text
  field, then repeat with Japanese preedit/commit/cancel.

### Windows

Run from PowerShell in an interactive desktop session with Microsoft IME
configured for Japanese:

```powershell
python scripts\smoke_ime_clipboard.py --expected-commit 日本
```

- `verify_native_ime.py` finds the `IME Native Probe` window with Win32
  `FindWindow`, brings it to the foreground, and types using
  `System.Windows.Forms.SendKeys`.
- The clipboard example verifies `CF_UNICODETEXT`, `CF_HTML`, Rich Text Format,
  and the RTF plain-text fallback written through the `DataObject` path.
- Manual check: verify Microsoft IME preedit/commit/cancel and paste CF_HTML /
  Rich Text Format between two applications.

### Linux

Wayland and X11 are both supported. Real IME automation needs a compositor or
XWayland with `xdotool`; clipboard rich flavors and PRIMARY selection use
`wl-copy`/`wl-paste` (Wayland) or `xclip` (X11). Run inside the session with:

```sh
python3 scripts/smoke_ime_clipboard.py
```

For a headless X11 check with Xvfb:

```sh
Xvfb :99 -screen 0 1280x800x24 &
DISPLAY=:99 python3 scripts/smoke_ime_clipboard.py
```

If `wl-copy`/`xclip` are missing, the example reports `rtf`/`primary` in its
`skipped` list instead of pretending the OS round trip ran. Use
`wl-copy`/`wl-paste` under Wayland or install `xclip` under X11. The smoke
script picks the helper matching `WAYLAND_DISPLAY` first and falls back to the
other session tool. RTF plain-text fallback is not asserted on Linux because
`wl-copy`/`xclip` expose a single MIME target per selection owner.

- Deterministic Linux CI run: `cargo test --locked --test platform_runtime_harness`
  and `cargo test --locked --lib platform::rich_clipboard`.

## Manual desktop matrix

- macOS: verify Japanese preedit/commit/cancel and HTML/RTF copy/paste between
  two applications.
- Windows: verify Microsoft IME composition and CF_HTML/RTF clipboard formats.
- Linux: verify IBus/Fcitx composition and `wl-copy`/`xclip` rich formats under
  both Wayland and X11 sessions.

On headless machines the deterministic harness is authoritative; document any
hardware-only gap in the release notes.
