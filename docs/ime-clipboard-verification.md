# IME and clipboard runtime verification

`tests/platform_runtime_harness.rs` exercises the deterministic composition
timeline (preedit, update, commit, cancel, selection replacement) and rich
clipboard validation/fallback extraction on every OS in CI.

Native runtime checks remain opt-in because they require a logged-in desktop
session and real input methods:

- Run with `AMEUI_PLATFORM_SMOKE=1` to enable platform clipboard smoke checks.
- macOS: verify Japanese preedit/commit/cancel and HTML/RTF copy/paste between
  two applications.
- Windows: verify Microsoft IME composition and CF_HTML/RTF clipboard formats.
- Linux: verify IBus/Fcitx composition and `wl-copy`/`xclip` rich formats under
  both Wayland and X11 sessions.

On headless machines the deterministic harness is authoritative; document any
hardware-only gap in the release notes.
