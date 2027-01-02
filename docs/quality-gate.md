# Quality gate: continuous fuzz, coverage and hardware bench (REQ-576)

`src/quality_gate.rs` is a pure, `std`-only policy module. It runs nothing by
itself: CI feeds it the numbers it collects and compares them with the gate
rules. This document describes the wiring now present in
`.github/workflows/fuzz.yml`, `.github/workflows/ci.yml` and
`.github/workflows/perf-baseline.yml`.

**Policy and CI wiring.** `src/quality_gate.rs` and the visual-regression
foundation are pure, `std`-only **decision models pinned by deterministic unit
tests** (7 pins each, in `src/quality_gate/tests.rs` and
`src/visual_regression.rs`). CI now feeds these models real measurements:
`.github/workflows/fuzz.yml` runs the registered fuzz targets continuously,
the `coverage` job in `.github/workflows/ci.yml` enforces the floors from
`.github/coverage-floor.json` via `scripts/coverage_floor.py`, and
`.github/workflows/perf-baseline.yml` runs `tests/perf_baselines.rs` on the
pinned stable hardware runner and compares its phases through
`BenchResult::regression_check`. The `Image`/`AssetImage` GPU snapshot suite in
`tests/image_visual_snapshots.rs` stores its PNG baselines under
`tests/visual/images/`, verifies the actual offscreen-rendered RGBA readback
through `visual_regression::compare_snapshots_cpu`, and pins the rendered
`SnapshotCase`/`SceneParams` digests in a sidecar JSON next to each PNG.
`tests/rendered_visual_gate.rs` samples the real rendered pixels for WCAG
contrast and accent budget (`visual_gate::measure_region_contrast`,
`measure_accent_budget`, `score_measured_contrast`) and feeds the resulting
`VisualSnapshotOutcome` into `QualityGate::evaluate_with_visuals`, so a pixel
regression becomes a gate blocker. A "regression" still means "worse than the
baseline passed in" with the configured tolerance, not an inference about the
cause.

## The three inputs

1. **Fuzz rotation** — `FuzzTargetRegistry`. `FuzzTargetRegistry::known_targets()`
   registers every target that actually exists under `fuzz/fuzz_targets/`
   (`ame_source`, `svg_markup`, `amec_pack`, `deep_link`, `rich_clipboard`,
   `locale_tags`, `incoming_share`, `pdf_info`, `markdown_lite`,
   `rich_text_html`, `gradle_kts`), each with a 60-second budget
   and its corpus path. Registration is by unique name; `scheduled()` returns only enabled
   targets in registration order.
2. **Coverage floor** — `CoverageBaseline::new(baseline_pct, tolerance_pp)`.
   The tolerance is in **percentage points**, not relative percent: a baseline
   of 80 with a tolerance of 2 accepts 78. `compare(measured_pct)` returns a
   `CoverageVerdict` (`Pass`, `Regression` or `Invalid`); invalid readings fail
   closed.
3. **Hardware bench baselines** — `BenchBaseline` (name, baseline nanoseconds,
   allowed slowdown ratio) paired with measured `BenchResult` values. A
   `BenchResult::regression_check` fails only when a result is *slower* than
   `baseline * (1 + tolerance)`; equality passes, faster passes, and a name
   mismatch is `Incomparable` (never a silent pass).

## Intended CI wiring

- **Fuzz job.** Add a nightly job that installs `cargo-fuzz` and, for each
  target in `FuzzTargetRegistry::known_targets().scheduled()`, runs
  `cargo +nightly fuzz run <name> -- -max_total_time=<secs>` before executing
  `cargo check --locked --all-targets`. Upload `fuzz/artifacts/` on a crash and
  minimize any new input before promoting it to a corpus fixture (see
  `fuzz/README.md`). The registry has no schedule of its own — the job is the
  only thing that starts a fuzzer.
- **Coverage job.** The existing `coverage` job already emits `lcov.info` via
  `cargo llvm-cov`. Compute the line percentage from that report, pass it to
  `CoverageBaseline::compare`, and fail the step when `passed()` is false.
  Commit the baseline and tolerance next to the job configuration; do not
  auto-advance the baseline on a red run, or a regression becomes the new
  reference.
- **Hardware bench job.** Run the timed scenarios on a self-hosted runner with
  real hardware, record elapsed nanoseconds per bench name, and feed them to
  `QualityGate::evaluate` alongside the coverage percentage. Any
  `BenchVerdict::Regression` or `Incomparable` result, or a missing
  measurement, becomes a blocker. Keep the numbers on the same device and
  toolchain as the committed baseline — comparing across hardware is not
  meaningful.
- **Gate step.** Build the `QualityGate` from the three pieces above, call
  `evaluate(coverage_pct, &bench_results)`, and fail the workflow when
  `decision.passed()` is false. Serialize the `GateDecision` to the job log or
  an artifact: it carries the measured values, `delta_pp`, ratios and blockers,
  so a failure is explainable rather than a bare boolean.

## VisualRegression digest + diff (REQ-575 / REQ-551)

A visual-regression baseline needs two things: a stable identity for the case
that produced it, and a deterministic rule for comparing two candidate images.
Two pure modules provide those, both pinned by unit tests (7 pins in
`src/visual_regression.rs`; 5 pins in `src/infra/snapshot_policy.rs`, shared with the
`PerfRecord`/`PerfReport` coverage described in
[performance-baselines.md](performance-baselines.md#pinned-performance-policy-foundations-not-measurements)):

- **`src/visual_regression.rs` (REQ-575).** `SnapshotCase` (name + pixel
  `ImageSize` + theme) folds into a stable 128-bit `CaseDigest` via
  `case_digest`, so equivalent cases hash identically across processes while a
  change to any field changes the key. `compare_snapshots_cpu` walks two flat
  RGBA8 buffers and returns a `VisualDiff` (changed-pixel count, largest channel
  delta, and the axis-aligned `PixelRect` bounding the change); a size mismatch
  or malformed buffer is reported as data, never a panic. `Tolerance` is the
  policy half — a per-channel dead zone, `ignore_alpha`, and a
  `max_changed_pixels` residual budget — with `Tolerance::exact()` as the
  default.
  **Honest scope:** identity + comparison policy only — no GPU/framebuffer
  readback, no PNG/asset I/O, no baseline-manifest storage, no perceptual/SSIM
  metric, and no cross-platform anti-aliasing tolerance model.
- **`src/infra/snapshot_policy.rs` (REQ-551) scene digest/diff.** `SceneParams`
  (theme, width, height, scale, ordered `SceneItem`s) is hashed by
  `capture_digest` into a 128-bit `SnapshotDigest` using a fixed, domain-tagged
  FNV-1a two-lane hash with canonical `f32` bits. `diff_report` /
  `snapshots_match` compare a baseline with a new capture and return a
  `DigestDiff` carrying `differing_bits`, `equal()`, and a log-ready `summary()`.
  Digest equality means "these captures are expected to be byte-identical
  images", **not** "we looked at the pixels". Residuals: no real multi-OS GPU
  snapshot, no PNG encoding, and no pixel readback.

This is the visual-quality analogue of the `QualityGate` above: both are pure
decision models whose trust comes from pins and caller-supplied baselines, not
from anything measured or captured here.

## Residual / not covered here

- The pinned hardware runner itself is provisioned outside the repository; the
  workflow declares the `[self-hosted, linux, x64, ameui-perf]` label and the
  baseline is only comparable on that machine.
- There is no persistence or history: a "regression" only means "worse than
  the baseline passed in", not "worse than the previous run".
- The fuzz targets themselves remain the pre-existing ones in `fuzz/`; the
  workflow runs them and uploads crash artifacts, and the seed corpus lives in
  `fuzz/corpus/`.
- The visual-regression foundation adds no cross-platform AA/perceptual
  tolerance model; the Image/AssetImage snapshot suite uses a small
  per-channel dead zone and changed-pixel budget. See the residuals in
  [VisualRegression digest + diff](#visualregression-digest--diff-req-575--req-551).
