# Ame input fuzz targets

These `cargo-fuzz` targets exercise every untrusted-input boundary with
arbitrary bytes/UTF-8 input:

| Target | Boundary |
| --- | --- |
| `ame_source` | `.ame` parsing and compilation |
| `svg_markup` | SVG parsing and bounded rasterization |
| `amec_pack` | `.amec` binary package decoder and embedded path validation |
| `deep_link` | deep-link URL parser and validator |
| `rich_clipboard` | HTML/RTF plain-text extraction and payload validation |
| `locale_tags` | locale tag parsing and `Accept-Language` headers |
| `incoming_share` | shared text classification and shared file path validation |
| `pdf_info` | untrusted `pdfinfo` process output parsing |
| `markdown_lite` | lightweight Markdown block and inline parsing |
| `rich_text_html` | rich-text HTML parsing and HTML round-trip rendering |
| `gradle_kts` | `app/build.gradle.kts` and `AndroidManifest.xml` config parsing |

The checked-in corpora under `fuzz/corpus/<target>/` provide valid and
adversarial starting examples.

Requires a nightly Rust toolchain and `cargo-fuzz`:

```sh
cargo +nightly install cargo-fuzz
cargo +nightly fuzz run ame_source -- -max_total_time=60
cargo +nightly fuzz run svg_markup -- -max_total_time=60
cargo +nightly fuzz run amec_pack -- -max_total_time=60
cargo +nightly fuzz run deep_link -- -max_total_time=60
cargo +nightly fuzz run rich_clipboard -- -max_total_time=60
cargo +nightly fuzz run locale_tags -- -max_total_time=60
cargo +nightly fuzz run incoming_share -- -max_total_time=60
cargo +nightly fuzz run pdf_info -- -max_total_time=60
cargo +nightly fuzz run markdown_lite -- -max_total_time=60
cargo +nightly fuzz run rich_text_html -- -max_total_time=60
cargo +nightly fuzz run gradle_kts -- -max_total_time=60
```

## Continuous CI

`.github/workflows/fuzz.yml` runs every target in the matrix in two modes:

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
