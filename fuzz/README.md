# Ame input fuzz targets

These `cargo-fuzz` targets exercise `.ame` parsing/compilation and bounded SVG
rasterization with arbitrary UTF-8 input. The checked-in corpora provide valid
and adversarial starting examples.

Requires a nightly Rust toolchain and `cargo-fuzz`:

```sh
cargo +nightly install cargo-fuzz
cargo +nightly fuzz run ame_source -- -max_total_time=60
cargo +nightly fuzz run svg_markup -- -max_total_time=60
```

Fuzz artifacts and generated crash inputs belong under `fuzz/artifacts/` and
must be minimized and reviewed before being promoted to regression fixtures.
