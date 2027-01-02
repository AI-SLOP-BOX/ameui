# `amec` CLI Quick Reference

Practical reference for the `amec` subcommands and flags used in AmeUI's docs,
editor setup, and verification scripts (`scripts/check_examples.sh`,
`scripts/acceptance.sh`, `editors/README.md`).

## Building `amec`

```sh
cargo build --locked --offline -p amec --bin amec
# or release build for editor LSP:
cargo build --release -p amec --bin amec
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
| `--output json\|summary\|compact\|quiet` | Select report output format or suppress stdout |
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
| `--assert-text-contains <substring>` | Substring match against visible label/accessibility name (see `#570` caveat below) |
| `--list-targets` | List interactive targets in the measured report |

Known caveat:
- `#570`: `--assert-text` / `--assert-text-contains` currently match the truncated (~48-char) `node.label` and `accessibility_name`.

### `amec record <file.ame> [options]`
Capture a lossless PNG frame sequence (`frame_*.png`) from a headless render:

```sh
target/debug/amec record examples/ameui_showcase.ame \
  --out-dir "$out_dir" --fps 30 --frames 2 --width 320 --height 200
```

### `amec frames <dir-or-frame> [options]`
Temporal and histogram QC for a rendered frame sequence (PNG directory, single
PNG, or raw RGBA8 buffers with `--raw WxH`). Prints per-frame and aggregate
metrics — mean/max luma, clipped white/black ratios, 16-bin luma histogram,
dominant-colour ratio, region statistics, mean absolute luma diff to the
previous frame (flicker), static-pair and black-frame detection — and exits
nonzero when any threshold gate fails:

```sh
target/debug/amec frames /tmp/frames \
  --min-mean-luma 8 --max-clipped-white-ratio 0.05 \
  --max-flicker 12 --min-motion 0.1 --max-black-frames 0 \
  --max-single-color-ratio 0.9 --format json
```

| Flag | Purpose |
|---|---|
| `--format json\|text` | Report format (default `json`) |
| `--output <path>` | Also write the JSON report |
| `--raw <WxH>` | Treat input files as raw RGBA8 buffers |
| `--region [<name>=]<x>,<y>,<w>,<h>` | Measure a named region (repeatable) |
| `--clip-white <n>` / `--clip-black <n>` | Luma thresholds for clipping (default 250 / 5) |
| `--black-frame-luma <f>` | Mean-luma threshold for black frames (default 2.0) |
| `--color-tolerance <n>` | Per-channel tolerance for single-colour buckets |
| `--min-mean-luma <f>` / `--max-mean-luma <f>` | Per-frame mean-luma bounds |
| `--min-max-luma <f>` | Per-frame peak-luma floor |
| `--max-clipped-white-ratio <r>` / `--max-clipped-black-ratio <r>` | Clipped-pixel ratio budgets |
| `--max-flicker <f>` | Consecutive-frame mean absolute luma diff budget |
| `--min-motion <f>` | Require at least one consecutive diff ≥ f (fails static sequences) |
| `--max-static-frames <n>` | Allowed count of identical consecutive frame pairs |
| `--max-black-frames <n>` | Allowed count of black frames |
| `--max-single-color-ratio <r>` | Dominant-colour coverage budget per frame |
| `--min-region-luma <f>` / `--max-region-luma <f>` | Region mean-luma bounds |
| `--max-region-single-color-ratio <r>` | Dominant-colour coverage budget per region |

Run `target/debug/amec frames --help` for the full option list and thresholds.

### `amec lsp [--stdio]`
Run the built-in Language Server Protocol server over stdio
(`crates/amec/src/amec/lsp.rs` → `ame_ui::lsp_server::run_stdio()`). Editor configs
live in [../editors/README.md](../editors/README.md).
