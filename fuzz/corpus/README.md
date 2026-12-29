# Deterministic fuzz seed corpus

These directories are the committed seed corpus for the `cargo-fuzz` targets in
`fuzz/fuzz_targets/`:

- `ame_source/` seeds `.ame` parser/compiler inputs.
- `svg_markup/` seeds bounded SVG rasterizer inputs.

CI starts every fuzz run from these files. Keep entries small, deterministic,
and reviewed; promote minimized crash artifacts here only after the
corresponding fix lands (see `fuzz/README.md`).
