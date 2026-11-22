# Launcher — a daily-usable Raycast-style launcher

`examples/launcher.rs` is a real native Ame UI application: a compact, keyboard-first
command launcher in the same visual family as Kagari / Kaze (dark, quiet cards,
thin dividers, restrained accent). It is intentionally self-contained but wires
every pure launcher module Ame ships, so it doubles as an integration example.

## Run

```sh
cargo run --example launcher
```

The window is **820 × 640**, dark, and full-bleed. A global hotkey is not wired
(the pure `global_hotkey` registry exists but has no real OS binding); the app is
meant to be launched from a terminal or a desktop shortcut for now.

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

`file:` / `action:` / `app:` query prefixes filter by category.

Queries and selection are owned by `launcher_input`; ranking by `launcher_model`;
recents persist through `launcher_recents::FileRecentStore`; the right-hand Quick
Look pane is rendered from `launcher_preview`; the palette comes from
`launcher_theme::raycast_dark()`.

## Safe-by-default execution

Enter/click executes a command through `launcher_actions::DesktopActionBackend`
**only** when `AME_LAUNCHER_LIVE=1`. By default a `MockActionBackend` dry-run
records the request in `state_json().last_action` and never starts a process.
This keeps E2E and demos safe; set the env var for real use.

## E2E

- `tools/launcher_e2e.py` — X11/Linux (`DISPLAY=:99`, `xdotool` + ImageMagick).
- `tools/launcher_e2e_mac.py` — native macOS (AppleScript + `screencapture`).

Both scripts drive the real window and **assert frame changes inside the window**,
not just that the key-sending command exited 0, so a dead keyboard yields FAIL.

## Honest residual

- No global OS hotkey / tray / single-instance IPC (pure models only).
- Quick Look shows model metadata, not real file contents or URL fetches.
- Theme translucency is declared but `CardStyled` paints opaque fills.
- Startup keyboard focus depends on the native window becoming the OS key window;
  on macOS this required an explicit `focus_window()` at map time.
