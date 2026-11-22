# Launcher — a daily-usable Raycast-style launcher

`examples/launcher.rs` is a real native Ame UI application: a compact, keyboard-first
command launcher in the same visual family as Kagari / Kaze (dark, quiet cards,
thin dividers, restrained accent). It is intentionally self-contained but wires
every pure launcher module Ame ships, so it doubles as an integration example.

## Run

```sh
cargo run --example launcher
```

The window is **820 × 640**, dark, and uses real **CSD** on macOS: no native
titlebar, 14px rounded corners with a soft AppKit drop shadow, and drag from
blank toolbar space (`WindowConfig { csd: true, titlebar_hidden: true }`). The
panel uses a two-tone opaque fill plus a 1px glass bezel (`View::Opacity` on a
hairline), the selected row has a left accent bar, and the footer uses
pill-shaped keycaps. `View::backdrop_blur` is deliberately NOT used here: on
this host its two-pass capture/composite blanks the entire view tree (an engine
issue), so the glass look is achieved with always-opaque layers that render
reliably. A `launcher_visual_gate` scores the shipped look 1.00 on objective
spacing/hierarchy/accent/contrast criteria (vs <0.6 for a flat default look).
On macOS the engine installs a real OS-global **Option+Space** monitor
(`native_hotkey`, NSEvent) that calls `App::on_global_hotkey` even while another
app has focus; elsewhere, launch it from a terminal or desktop shortcut. macOS
Input Monitoring permission is required for global monitors to receive other
apps' keystrokes.

## Interaction

| Key | Effect |
| --- | --- |
| type | fuzzy-search commands (`launcher_model` ranking) |
| `↑` / `↓`, `ctrl+n/p`, `ctrl+j/k` | move selection (wrap) |
| `Home` / `End`, `PgUp` / `PgDn` | jump / page |
| `Tab` | next result |
| `↵` | open the selected command |
| `esc` | clear query first, then dismiss |
| `cmd+k` | clear query and reset selection |

`file:` / `action:` / `app:` / `clipboard:` query prefixes filter by category.
Typing an expression (`2+2`) or a conversion (`100 cm to m`) shows an inline
answer above the results.

The command set includes the **real installed applications** scanned from
`/Applications` and `~/.local/share/applications` (via `launcher_filesystem`);
12 demo commands and clipboard-history paste commands fill out the list.
Queries and selection are owned by `launcher_input`; ranking by `launcher_model`
with `launcher_frecency` boosting frequently/recently used commands; recents
persist through `launcher_recents::FileRecentStore`; the right-hand Quick Look
pane is rendered from `launcher_preview`; the palette comes from
`launcher_theme::raycast_dark()`.

## Safe-by-default execution

Enter/click executes a command through `launcher_actions::DesktopActionBackend`
**only** when `AME_LAUNCHER_LIVE=1`. By default a `MockActionBackend` dry-run
records the request in `state_json().last_action` and never starts a process.
This keeps E2E and demos safe; set the env var for real use.

## E2E

- `tools/launcher_e2e.py` — X11/Linux (`DISPLAY=:99`, `xdotool` + ImageMagick).
- `tools/launcher_e2e_mac.py` — native macOS (AppleScript + `screencapture`).

Both scripts drive the real window and **assert honesty**: the query step must
paint new pixels, later keys must reach the engine (via `AME_DEBUG_KEYS=1` on
Linux), frame captures are PID-scoped to avoid stale windows, and the scripts
wait for software-rendered redraws. A dead keyboard yields FAIL.

## Honest residual

- CSD (rounded corners, native shadow + drag) and the global hotkey are
  macOS-only; Windows/Linux keep native chrome and have no global monitor.
- `View::backdrop_blur` is NOT used in the launcher: on this host its capture
  pass blanks the whole view tree. The engine fix (restore the child scene
  after capture) is a separate task; the launcher uses always-opaque layers so
  it renders reliably. `CardStyled` also only accepts opaque `#RRGGBB`, so true
  translucency needs a separate paint path.
- OS clipboard is sampled once at startup via `arboard`; headless hosts fall back
  to a mock. There is no background watcher for clipboard changes.
- Real app icons come from macOS `NSWorkspace`; Linux/Windows rows fall back to
  a glyph. Icon rasterization is startup-only and takes ~1s per app.
- Quick Look shows human-facing command metadata, not real file bytes or URL fetches.
- Theme translucency/glass blur is declared but `CardStyled` paints opaque fills.
- Startup keyboard focus needs the native window to become the OS key window;
  mapped-time `focus_window()` and keyboard-triggered redraws were added to fix it.
- On a desktop harness that keeps OS frontmost (e.g. an editor), macOS synthetic
  keystrokes can be swallowed before reaching the app. The Linux E2E is the
  authoritative key-delivery gate; the macOS E2E is reliable when run from a plain
  terminal with the launcher frontmost.
