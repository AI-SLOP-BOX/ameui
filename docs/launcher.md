# Launcher — a daily-usable Raycast-style launcher

`examples/launcher.rs` is a real native Ame UI application: a compact, keyboard-first
command launcher in the same visual family as Kagari / Kaze (dark, quiet cards,
thin dividers, restrained accent). It is intentionally self-contained but wires
every pure launcher module Ame ships, so it doubles as an integration example.

## Run

```sh
cargo run --example launcher
```

The window is **820 × 640**, dark, and full-bleed. On macOS the engine installs
a real OS-global **Option+Space** monitor (`native_hotkey`, NSEvent) that calls
`App::on_global_hotkey` even while another app has focus; elsewhere, launch it
from a terminal or desktop shortcut. macOS Input Monitoring permission is
required for global monitors to receive other apps' keystrokes.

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

- The global hotkey is macOS-only; Windows/Linux global monitors are not wired.
- OS clipboard is a mock backend in the demo; real clipboard capture needs a host.
- Quick Look shows command metadata (human-facing), not real file bytes or URL fetches.
- Theme translucency/glass blur is declared but `CardStyled` paints opaque fills.
- Startup keyboard focus needs the native window to become the OS key window;
  mapped-time `focus_window()` and keyboard-triggered redraws were added to fix it.
