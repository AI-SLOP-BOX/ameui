# Testing & Headless Verification Guide

AmeUI uses headless layout measurement, quality audits, and integration test
targets so UI regressions can be caught without launching a desktop window.
This guide mirrors the exact checks run by `scripts/check_examples.sh` and
`scripts/acceptance.sh`.

## 1. Compiling & measuring `.ame` apps

Build `amec` once (or pass `AMEC=/path/to/amec` to `scripts/check_examples.sh`):

```sh
cargo build --locked --offline --bin amec
```

Basic syntax/type check and headless layout measurement (authored viewport and
narrow `400x240` overflow check):

```sh
target/debug/amec check examples/slider_style.ame
target/debug/amec measure examples/slider_style.ame
target/debug/amec measure examples/slider_style.ame --width 400 --height 240
```

Examples with `lazy: true` (lazy virtual lists that rely on a host-pushed
window) are skipped by `scripts/check_examples.sh`'s measure loop.

## 2. Quality audits (`amec measure`)

| Check | Example command |
|---|---|
| Accessibility completeness | `amec measure examples/slider_style.ame --assert-a11y-complete` |
| Negative a11y audit probe | `amec measure tests/fixtures/quality_audit_probe.ame --assert-a11y-complete` (expected to fail naming `a11y_complete`) |
| Dump a11y audit JSON | `amec measure examples/slider_style.ame --dump-a11y` |
| Scroll sweep + no jitter | `amec measure examples/table_column_widths.ame --sweep-scroll --assert-no-jitter` |
| Text contrast budget | `amec measure tests/fixtures/quality_contrast_probe.ame --max-low-contrast-texts 0` (expected to fail naming `text_contrast`) |
| Relaxed contrast ratio | `amec measure tests/fixtures/quality_contrast_probe.ame --max-low-contrast-texts 0 --min-contrast-ratio 1.0` |
| Missing glyphs budget | `amec measure tests/fixtures/quality_glyph_probe.ame --assert-no-missing-glyphs` (expected to fail naming `missing_glyphs`) |
| Missing glyphs allowance | `amec measure tests/fixtures/quality_glyph_probe.ame --max-missing-glyphs 3` |

## 3. Recording PNG frame sequences

Verify the recorder, headless harness, and PNG writer end to end:

```sh
out_dir="$(mktemp -d)"
target/debug/amec record examples/ameui_showcase.ame \
  --out-dir "$out_dir" --fps 30 --frames 2 --width 320 --height 200
```

Expect `frame_*.png` outputs matching `--frames`.

## 4. Cargo test targets

`ACCEPTANCE.md` (C2) and `scripts/check_examples.sh` run these targets
explicitly because `--lib` does not cover binaries, examples, or integration
tests:

- `cargo test --locked --offline --lib`
- `cargo test --locked --offline --bins`
- `cargo test --locked --offline --examples`
- `cargo test --locked --offline --test measurement`
- `cargo test --locked --offline --test codegen_cli`
- `cargo test --locked --offline --test cli_e2e`
- `cargo test --locked --offline --test cli_ime_escape`
- `cargo test --locked --offline --test acceptance_dead_capability`

## 5. Adapter & schema gates

- Versioned schema references in `docs/*.md`, `README.md`, and
  `kotlin/README.md` must point at existing files in `schemas/` or
  `docs/history/schemas/`.
- Shipped host adapters must match `ViewTree::CURRENT_VERSION` and
  `HOST_PROTOCOL_VERSION`:
  ```sh
  python3 scripts/check_adapter_versions.py --self-test
  python3 scripts/check_adapter_versions.py
  ```

## 6. Known current testing caveats

See [docs/troubleshooting.md](troubleshooting.md) for active issues:
- `#570`: `--assert-text` / `--assert-text-contains` currently match only the
  truncated (~48-char) `node.label` and `accessibility_name`.
- `#573`: `CommandPalette` does not yet expose child text/a11y nodes or
  interactive targets to `amec measure`.
- `#483`: `amec` build on `main` depends on PR `#565`.
- `scripts/acceptance.sh` and `scripts/check_examples.sh` reference
  `req547_cli` on `main` until PR `#577` merges.
