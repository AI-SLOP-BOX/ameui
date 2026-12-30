# `amec` CLI Quick Reference

Practical reference for the `amec` subcommands and flags used in AmeUI's docs,
editor setup, and verification scripts (`scripts/check_examples.sh`,
`scripts/acceptance.sh`, `editors/README.md`).

> **Note:** On `main` (`fbde5759`), `amec` build fixes are tracked in `#483` /
> open PR `#565`.

## Building `amec`

```sh
cargo build --locked --offline --bin amec
# or release build for editor LSP:
cargo build --release --bin amec
```

## Subcommands

### `amec check <file.ame>`
Parse and statically validate a `.ame` file:

```sh
target/debug/amec check examples/host_bound_counter.ame
```

### `amec tree <file.ame>`
Inspect the lowered `ViewTree` produced from a `.ame` source:

```sh
target/debug/amec tree examples/host_bound_counter.ame
```

### `amec measure <file.ame> [options]`
Run headless layout measurement, overflow/clip checks, quality audits, and
optional assertions/snapshots.

Common flags verified in repo scripts and issues:

| Flag | Purpose |
|---|---|
| `--width <px> --height <px>` | Override viewport dimensions (e.g. `--width 400 --height 240`) |
| `--viewport <WxH>` | Alternate viewport specification (e.g. `--viewport 640x480`) |
| `--bindings <key=val>` | Set initial app bindings |
| `--output json\|summary\|quiet` | Select report output format (`quiet` is implemented on `main` `fbde5759`; see `#574`) |
| `--snapshot <path.png>` | Write rendered headless snapshot |
| `--assert-a11y-complete` | Fail if interactive controls lack accessible names |
| `--dump-a11y` | Include `a11y_audit` in the JSON report |
| `--sweep-scroll` | Sweep scrollable containers |
| `--assert-no-jitter` | Verify passive re-measurement stays stable (composes with `--sweep-scroll`) |
| `--assert-touch-targets` | Fail on interactive controls below the touch floor (default 44dp) |
| `--min-touch-target <px>` | Override the touch-target floor; use `36` for standard desktop density |
| `--max-low-contrast-texts <n>` | Allowed low-contrast text count |
| `--min-contrast-ratio <ratio>` | Override contrast threshold (e.g. `1.0`) |
| `--assert-no-missing-glyphs` | Fail on any missing glyph |
| `--max-missing-glyphs <n>` | Allowed missing-glyph count |
| `--assert-text <text>` | Exact match against visible label/accessibility name (see `#570` caveat below) |
| `--assert-text-contains <sub >` | Substring match against visible label/accessibility name (see `#570` caveat below) |
| `--list-targets` | List interactive targets in the measured report |

Known caveats on `main`:
- `#570`: `--assert-text` / `--assert-text-contains` currently match the truncated (~48-char) `node.label` and `accessibility_name`.
- `#573`: `CommandPalette` does not yet expose child text/a11y nodes or interactive targets.

### `amec record <file.ame> [options]`
Capture a lossless PNG frame sequence (`frame_*.png`) from a headless render:

```sh
target/debug/amec record examples/ameui_showcase.ame \
  --out-dir "$out_dir" --fps 30 --frames 2 --width 320 --height 200
```

### `amec lsp [--stdio]`
Run the built-in Language Server Protocol server over stdio
(`src/bin/amec/lsp.rs` → `ame_ui::lsp_server::run_stdio()`). Editor configs
live in [../editors/README.md](../editors/README.md).
