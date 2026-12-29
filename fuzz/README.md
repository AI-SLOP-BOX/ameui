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

## Continuous CI

`.github/workflows/fuzz.yml` runs both targets in two modes:

- **Pull-request smoke** (also `workflow_dispatch`): 45 seconds per target when
  `fuzz/`, the `.ame` parser/lowering, SVG, or image code changes, or the
  workflow itself changes.
- **Scheduled continuous run**: every day at 04:23 UTC with a 300-second budget
  per target.

Crash inputs produced by libFuzzer are uploaded from `fuzz/artifacts/<target>/`
on failure and retained for 30 days. The deterministic seed corpus is committed
under `fuzz/corpus/<target>/`; libFuzzer starts every run from those files, and
`tests/fuzz_smoke.rs` additionally runs a reproducible mutation sweep on every
normal `cargo test` run.

## Reproducing a crash

1. Download the `fuzz-artifacts-<target>` artifact from the failed workflow run.
2. Re-run the single input locally:

   ```sh
   cargo +nightly fuzz run ame_source fuzz/artifacts/ame_source/crash-<hash>
   ```

3. Minimize it before committing:

   ```sh
   cargo +nightly fuzz tmin ame_source fuzz/artifacts/ame_source/crash-<hash>
   ```

## Promoting a crash to a regression seed

Fuzz artifacts and generated crash inputs belong under `fuzz/artifacts/` and
must be minimized and reviewed before being promoted to regression fixtures.

After the root cause is fixed, copy the **minimized** input into the matching
`fuzz/corpus/<target>/` directory with a descriptive name (for example
`nested-unclosed-string.ame` or `svg-self-closing-attr.svg`), keep it small,
and commit it together with the fix. The corpus file then guards every later CI
fuzz run, and a deterministic regression test should be added next to the
parser/SVG test module when the input can be expressed as a unit test.
