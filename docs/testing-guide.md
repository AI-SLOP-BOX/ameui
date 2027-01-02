# Testing & Headless Verification Guide

AmeUI uses headless layout measurement, quality audits, and integration test
targets so UI regressions can be caught without launching a desktop window.
This guide mirrors the exact checks run by `scripts/check_examples.sh` and
`scripts/acceptance.sh`.

## 1. Compiling & measuring `.ame` apps

Build `amec` once (or pass `AMEC=/path/to/amec` to `scripts/check_examples.sh`):

```sh
cargo build --locked --offline -p amec --bin amec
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
- `cargo test --locked --offline --workspace --bins`
- `cargo test --locked --offline --examples`
- `cargo test --locked --offline --test measurement`
- `cargo test --locked --offline -p amec --test codegen_cli`
- `cargo test --locked --offline -p amec --test cli_e2e`
- `cargo test --locked --offline -p amec --test cli_ime_escape`
- `cargo test --locked --offline --test acceptance_dead_capability`

## 5. Visual snapshots, fuzzing, coverage and performance gates

### Image / AssetImage visual regression snapshots

`tests/image_visual_snapshots.rs` renders a deterministic 8x2 striped PNG in
the headless GPU harness as both an inline `Image` data URI and an
`AssetImage` asset, covering `Contain`, `Cover`, `Fill`, rounded corners, and
tint multiplication. Committed baselines live in `tests/visual/images/`; each
PNG is paired with a JSON sidecar carrying the `SnapshotCase` and rendered
`SceneParams` digests plus the `Tolerance` policy. Comparisons run the decoded
baseline and the real GPU readback through
`visual_regression::compare_snapshots_cpu`. Failed comparisons print
changed-pixel counts and the baseline path. Update baselines (and sidecars)
only for intentional rendering changes:

```sh
UPDATE_VISUAL_BASELINES=1 cargo test --test image_visual_snapshots
cargo test --test image_visual_snapshots
cargo test --test rendered_visual_gate
```

`tests/rendered_visual_gate.rs` paints a small panel through the same headless
GPU harness and measures WCAG contrast, accent budget, and accent grid
alignment from the actual readback pixels through `visual_gate`, then feeds a
rendered-frame diff into `quality_gate` to prove a pixel regression blocks the
gate decision.

### Coverage floor gate

The Linux `coverage` CI job runs `cargo llvm-cov`, then
`scripts/coverage_floor.py` reads `lcov.info` and enforces the floors in
`.github/coverage-floor.json`:

```sh
python3 -m unittest scripts/test_coverage_floor.py -v
python3 scripts/coverage_floor.py lcov.info --config .github/coverage-floor.json \
  --summary-json coverage-summary.json --summary-md coverage-summary.md \
  --base origin/main
```

The gate checks aggregate line/function floors, per-core-module floors
(`src/lang/`, `src/widgets/`, `src/image/`, `src/testing/`), and line/function
floors for changed Rust files on pull requests (files with at least 20
executable lines). `src/bin/`, `tests/`, `examples/`, `fuzz/`, and `crates/`
are excluded from the aggregate; see `.github/coverage-floor.json`. The summary
is written to the GitHub step summary and uploaded as an artifact.

### Continuous fuzzing

`tests/fuzz_smoke.rs` runs a deterministic bounded mutation sweep on every
`cargo test` run. `.github/workflows/fuzz.yml` runs the `cargo-fuzz` targets
`ame_source`, `svg_markup`, `amec_pack`, `deep_link`, `rich_clipboard`,
`locale_tags`, `incoming_share`, and `pdf_info` for 45 seconds per target on
pull requests that change parser/SVG/image/platform/locale code and for 300
seconds per target daily. Crash inputs
are uploaded as artifacts; reproduction and promotion steps are documented in
`fuzz/README.md`.

### Stable-hardware performance baselines

`tests/perf_baselines.rs` measures the five phases (tree build, layout, scene,
GPU submit, whole frame) for 500-row and 2,000-row workspace catalog scenarios
and compares each p50 against `tests/fixtures/perf_baselines.json` with a 15%
noise tolerance through `quality_gate::BenchResult::regression_check`.
`.github/workflows/perf-baseline.yml` runs it in release mode on the pinned
`[self-hosted, linux, x64, ameui-perf]` runner and uploads the report. Update
budgets only on that runner:

```sh
AMEUI_UPDATE_PERF_BASELINES=1 cargo test --release --test perf_baselines -- --ignored --nocapture
cargo test --release --test perf_baselines -- --ignored --nocapture
```

## 6. Adapter & schema gates

- Versioned schema references in `docs/*.md`, `README.md`, and
  `kotlin/README.md` must point at existing files in `schemas/`,
  `schemas/archive/`, or `docs/history/schemas/`.
- Shipped host adapters must match `ViewTree::CURRENT_VERSION` and
  `HOST_PROTOCOL_VERSION`:
  ```sh
  python3 scripts/check_adapter_versions.py --self-test
  python3 scripts/check_adapter_versions.py
  ```

### CI runner classes

- `.github/workflows/ci.yml` runs its Linux, macOS, and Windows jobs on
  GitHub-hosted `ubuntu-latest`, `macos-latest`, and `windows-latest` runners.
  The macOS `verify` entry exercises `aarch64-apple-darwin`; the
  `mobile-cross-check` macOS entry cross-checks `aarch64-apple-ios` and runs
  `xcrun simctl list devices available`, which depends on the Xcode selected
  by the hosted macOS image (it does not boot a simulator). The
  `android-emulator-smoke` job runs `scripts/android_emulator_smoke.sh`,
  which builds the Android starter APK with `cargo-ndk` + the Gradle wrapper,
  boots a headless `android-35` x86_64 emulator, installs and launches
  `dev.ameui.starter/.MainActivity`, and fails on a crash or an activity that
  does not reach the foreground. The `ios-simulator-smoke` job runs
  `scripts/ios_simulator_smoke.sh`, which builds the iOS starter static
  library for `aarch64-apple-ios-sim`, assembles a minimal Swift host into a
  simulator app bundle, boots an iPhone simulator, launches
  `dev.ameui.starter`, and fails on a crash, an early runtime exit, or a
  stopped heartbeat.
- `.github/workflows/perf-baseline.yml` is the only self-hosted job, pinned to
  the `[self-hosted, linux, x64, ameui-perf]` label set. That runner must be
  provisioned with Rust stable, `pkg-config`, `libfontconfig1-dev`, the Linux
  window-system headers, Mesa/Vulkan drivers, and the hardware the committed
  budgets were recorded on. It runs on push to `main`, weekly, and manual
  dispatch — never on pull requests.
- `release.yml` build jobs use GitHub-hosted runners for the three release
  targets; the publish job uses `ubuntu-latest`.

## 6. Known current testing caveats

See [docs/troubleshooting.md](troubleshooting.md) for active issues:
- `#570`: `--assert-text` / `--assert-text-contains` currently match only the
  truncated (~48-char) `node.label` and `accessibility_name`.
