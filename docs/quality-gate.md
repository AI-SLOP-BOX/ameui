# Quality gate: continuous fuzz, coverage and hardware bench (REQ-576)

`src/quality_gate.rs` is a pure, `std`-only policy module. It runs nothing by
itself: CI feeds it the numbers it already collects and calls
`QualityGate::evaluate` to get one `GateDecision` (`passed()` plus the blockers
that explain a red result). This document describes how the existing jobs in
`.github/workflows/ci.yml` would wire those numbers in. **No workflow file is
changed here** — the jobs below are the intended wiring, not something this
module implements.

**Policy, not execution.** The quality gate and the visual-regression foundation
below are pure, `std`-only **decision models pinned by deterministic unit tests**
(7 pins each, in `src/quality_gate_tests.rs` and `src/visual_regression.rs`).
They register target *descriptions*, compare caller-supplied numbers, and digest
caller-supplied pixels. They do **not** run a real fuzzer, collect real coverage,
run a benchmark, provision hardware, capture a framebuffer, or write a workflow.
A "regression" here means only "worse than the baseline passed in", never a
measured phenomenon; trust in these rules comes from the pins, not from an
observed run.

## The three inputs

1. **Fuzz rotation** — `FuzzTargetRegistry`. `FuzzTargetRegistry::known_targets()`
   registers the two targets that actually exist under `fuzz/fuzz_targets/`
   (`ame_source`, `svg_markup`), each with a 60-second budget and its corpus
   path. Registration is by unique name; `scheduled()` returns only enabled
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
`src/visual_regression.rs`; 5 pins in `src/snapshot_policy.rs`, shared with the
`PerfRecord`/`PerfReport` coverage described in
[performance-baselines.md](../performance-baselines.md#pinned-performance-policy-foundations-not-measurements)):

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
- **`src/snapshot_policy.rs` (REQ-551) scene digest/diff.** `SceneParams`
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

- No CI workflow, fuzz invocation, coverage collection or benchmark harness is
  added or edited by this change.
- No hardware runner is provisioned and no baselines/tolerances are chosen
  from a trusted reference run; those values are caller-owned constants.
- There is no persistence or history: a "regression" only means "worse than
  the baseline passed in", not "worse than the previous run".
- The fuzz targets themselves are the pre-existing ones in `fuzz/`; this
  module only describes them and does not add new targets or corpora.
- The visual-regression foundation adds no capture pipeline: no framebuffer
  readback, PNG baseline storage/manifest I/O, or cross-platform AA/perceptual
  tolerance model. See the residuals in
  [VisualRegression digest + diff](#visualregression--digest--diff-req-575--req-551).
