//! REQ-576: pure continuous-quality gate — fuzz-target registry, coverage
//! baseline comparison, and hardware-benchmark regression checks.
//!
//! A CI host feeds this module the three things it already collects: the list
//! of fuzz targets it is willing to run continuously, the line-coverage
//! percentage from its coverage tool, and elapsed nanoseconds from a bench run
//! on real hardware. [`FuzzTargetRegistry`] records *which* targets are part of
//! the continuous rotation, [`CoverageBaseline`] compares a measured percentage
//! against a floor derived from a committed baseline plus a tolerance, and
//! [`BenchResult::regression_check`] compares a measured duration against a
//! committed [`BenchBaseline`]. [`QualityGate::evaluate`] folds all three into
//! one [`GateDecision`] with a single pass/fail answer and the blockers that
//! caused a failure.
//!
//! Everything here is policy-only: `std`-safe, deterministic, and free of
//! clocks, files, environment, processes and global state. The same inputs
//! always produce the same comparison and the same decision, which makes the
//! rules directly pin-able.
//!
//! HONEST SCOPE / RESIDUAL: this module does not execute a fuzzer, collect
//! coverage, run a benchmark, provision hardware, or edit any CI workflow.
//! It registers target *descriptions* and compares numbers a host supplies.
//! The baselines and tolerances are caller-owned constants; nothing here
//! establishes that they came from a trusted reference run. There is no
//! persistence or history, so "regression" always means "worse than the
//! baseline passed in", not "worse than yesterday". CI wiring is documented
//! in `docs/quality-gate.md`; the actual jobs are not implemented here.

use serde::Serialize;

use crate::visual_regression::{CaseDigest, Tolerance, VisualDiff};

/// Default tolerance for coverage comparisons, in percentage points (not
/// relative percent).
pub const DEFAULT_COVERAGE_TOLERANCE_PP: f64 = 2.0;

/// Default allowed slowdown for benchmark comparisons (10% slower than the
/// baseline is still considered acceptable).
pub const DEFAULT_BENCH_TOLERANCE_RATIO: f64 = 0.10;

/// Clamp a value into a closed interval, mapping any non-finite input to
/// `low`. Keeps every stored field finite and within its documented range.
fn clamp_finite(value: f64, low: f64, high: f64) -> f64 {
    if !value.is_finite() || value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

/// One target in the continuous fuzzing rotation.
///
/// The name is the `cargo fuzz run` binary name (e.g. `ame_source`), `corpus`
/// is the directory label CI seeds/commits, and `max_total_time_secs` is the
/// per-run budget handed to libFuzzer. `enabled` lets a target stay registered
/// while it is temporarily pulled from the rotation without losing its
/// corpus/budget description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FuzzTarget {
    name: String,
    corpus: String,
    max_total_time_secs: u32,
    enabled: bool,
}

impl FuzzTarget {
    /// Register a target. Empty names and zero-length budgets are rejected:
    /// a target CI cannot name or bound is not a usable continuous target.
    pub fn new(
        name: impl Into<String>,
        corpus: impl Into<String>,
        max_total_time_secs: u32,
    ) -> Result<Self, String> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err("fuzz target name must not be empty".to_owned());
        }
        if max_total_time_secs == 0 {
            return Err(format!("fuzz target `{name}` needs a non-zero time budget"));
        }
        Ok(Self {
            name,
            corpus: corpus.into(),
            max_total_time_secs,
            enabled: true,
        })
    }

    /// Enable or disable this target without changing its description.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn corpus(&self) -> &str {
        &self.corpus
    }

    pub fn max_total_time_secs(&self) -> u32 {
        self.max_total_time_secs
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }
}

/// The ordered set of fuzz targets CI runs continuously.
///
/// Registration is by unique name: registering the same name twice is an
/// error rather than a silent overwrite, so a duplicated job cannot hide a
/// typo in a target name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FuzzTargetRegistry {
    targets: Vec<FuzzTarget>,
}

impl FuzzTargetRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every target that exists under `fuzz/fuzz_targets/`. All start
    /// enabled; a host may disable one before evaluating the gate.
    pub fn known_targets() -> Self {
        const TARGETS: [&str; 11] = [
            "ame_source",
            "svg_markup",
            "amec_pack",
            "deep_link",
            "rich_clipboard",
            "locale_tags",
            "incoming_share",
            "pdf_info",
            "markdown_lite",
            "rich_text_html",
            "gradle_kts",
        ];
        let mut registry = Self::new();
        for name in TARGETS {
            registry
                .register(FuzzTarget::new(name, format!("fuzz/corpus/{name}"), 60).expect("valid"))
                .expect("unique");
        }
        registry
    }

    /// Add a target. Duplicate names are rejected so the rotation cannot
    /// silently run the same target twice under two descriptions.
    pub fn register(&mut self, target: FuzzTarget) -> Result<(), String> {
        if self.targets.iter().any(|known| known.name == target.name) {
            return Err(format!(
                "fuzz target `{}` is already registered",
                target.name
            ));
        }
        self.targets.push(target);
        Ok(())
    }

    /// Exact-name lookup. A target named `ame_source_extra` is *not* a match
    /// for `ame_source`.
    pub fn get(&self, name: &str) -> Option<&FuzzTarget> {
        self.targets.iter().find(|target| target.name == name)
    }

    pub fn targets(&self) -> &[FuzzTarget] {
        &self.targets
    }

    /// Enabled targets in registration order — the rotation CI should run.
    pub fn scheduled(&self) -> Vec<&FuzzTarget> {
        self.targets
            .iter()
            .filter(|target| target.enabled)
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }
}

/// Verdict of a coverage comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CoverageVerdict {
    /// Measured coverage is at or above the allowed floor.
    Pass,
    /// Measured coverage fell below the allowed floor.
    Regression,
    /// The measurement was not a usable percentage; treated as a failure.
    Invalid,
}

/// Committed coverage floor and the tolerance allowed around it.
///
/// The tolerance is expressed in **percentage points**, not relative percent:
/// a baseline of 80% with a tolerance of 2pp accepts 78%, and computes the
/// same floor at 50% baseline as 48%. Values are normalized on construction
/// so a bad tolerance cannot accidentally widen the floor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CoverageBaseline {
    baseline_pct: f64,
    tolerance_pp: f64,
}

impl CoverageBaseline {
    pub fn new(baseline_pct: f64, tolerance_pp: f64) -> Self {
        Self {
            baseline_pct: clamp_finite(baseline_pct, 0.0, 100.0),
            tolerance_pp: clamp_finite(tolerance_pp, 0.0, 100.0),
        }
    }

    pub fn baseline_pct(&self) -> f64 {
        self.baseline_pct
    }

    pub fn tolerance_pp(&self) -> f64 {
        self.tolerance_pp
    }

    /// Lowest measured percentage that still passes, never below zero.
    pub fn allowed_floor_pct(&self) -> f64 {
        (self.baseline_pct - self.tolerance_pp).max(0.0)
    }

    /// Compare a measured percentage (0..=100) against this baseline.
    /// Non-finite or out-of-range measurements are `Invalid` and fail closed.
    pub fn compare(&self, measured_pct: f64) -> CoverageComparison {
        if !measured_pct.is_finite() || !(0.0..=100.0).contains(&measured_pct) {
            return CoverageComparison {
                baseline_pct: self.baseline_pct,
                measured_pct,
                tolerance_pp: self.tolerance_pp,
                delta_pp: 0.0,
                verdict: CoverageVerdict::Invalid,
            };
        }
        let delta_pp = measured_pct - self.baseline_pct;
        let verdict = if measured_pct >= self.allowed_floor_pct() {
            CoverageVerdict::Pass
        } else {
            CoverageVerdict::Regression
        };
        CoverageComparison {
            baseline_pct: self.baseline_pct,
            measured_pct,
            tolerance_pp: self.tolerance_pp,
            delta_pp,
            verdict,
        }
    }
}

impl Default for CoverageBaseline {
    fn default() -> Self {
        Self::new(0.0, DEFAULT_COVERAGE_TOLERANCE_PP)
    }
}

/// Result of one [`CoverageBaseline::compare`] call, kept as evidence for the
/// gate decision and for CI logs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CoverageComparison {
    pub baseline_pct: f64,
    pub measured_pct: f64,
    pub tolerance_pp: f64,
    /// `measured - baseline` in percentage points; positive means an increase.
    /// Zero when the measurement was `Invalid`.
    pub delta_pp: f64,
    pub verdict: CoverageVerdict,
}

impl CoverageComparison {
    pub fn passed(&self) -> bool {
        self.verdict == CoverageVerdict::Pass
    }
}

/// A committed hardware-bench reference: the stable bench name, its baseline
/// elapsed time in nanoseconds, and the allowed slowdown ratio.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchBaseline {
    name: String,
    elapsed_ns: u64,
    tolerance_ratio: f64,
}

impl BenchBaseline {
    pub fn new(
        name: impl Into<String>,
        elapsed_ns: u64,
        tolerance_ratio: f64,
    ) -> Result<Self, String> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err("bench baseline name must not be empty".to_owned());
        }
        Ok(Self {
            name,
            elapsed_ns,
            // Negative / non-finite tolerance means "no slack", never
            // "unlimited slack".
            tolerance_ratio: clamp_finite(tolerance_ratio, 0.0, f64::MAX),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn elapsed_ns(&self) -> u64 {
        self.elapsed_ns
    }

    pub fn tolerance_ratio(&self) -> f64 {
        self.tolerance_ratio
    }
}

/// Verdict of a benchmark regression check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BenchVerdict {
    /// Within the allowed slowdown (or faster than the baseline).
    Pass,
    /// Slower than the baseline by more than the allowed ratio.
    Regression,
    /// The measurement cannot be compared to this baseline (different bench,
    /// or a duplicate baseline): treated as a failure.
    Incomparable,
}

/// One hardware-bench measurement from a runner: a stable name, the elapsed
/// nanoseconds, and optionally the number of samples it was averaged over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BenchResult {
    name: String,
    elapsed_ns: u64,
    sample_count: u32,
}

impl BenchResult {
    pub fn new(name: impl Into<String>, elapsed_ns: u64) -> Result<Self, String> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err("bench result name must not be empty".to_owned());
        }
        Ok(Self {
            name,
            elapsed_ns,
            sample_count: 0,
        })
    }

    pub fn with_samples(mut self, sample_count: u32) -> Self {
        self.sample_count = sample_count;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn elapsed_ns(&self) -> u64 {
        self.elapsed_ns
    }

    pub fn elapsed_ms(&self) -> f64 {
        self.elapsed_ns as f64 / 1_000_000.0
    }

    /// Check this measurement against a committed baseline. A slower result
    /// only regresses once it exceeds `baseline * (1 + tolerance_ratio)`;
    /// equality is accepted and a faster result always passes. A name mismatch
    /// is `Incomparable` rather than a silent pass.
    pub fn regression_check(&self, baseline: &BenchBaseline) -> BenchComparison {
        let allowed_ns = baseline.elapsed_ns as f64 * (1.0 + baseline.tolerance_ratio);
        let verdict = if self.name != baseline.name {
            BenchVerdict::Incomparable
        } else if self.elapsed_ns as f64 > allowed_ns {
            BenchVerdict::Regression
        } else {
            BenchVerdict::Pass
        };
        let ratio =
            (baseline.elapsed_ns > 0).then(|| self.elapsed_ns as f64 / baseline.elapsed_ns as f64);
        BenchComparison {
            name: baseline.name.clone(),
            baseline_ns: baseline.elapsed_ns,
            measured_ns: self.elapsed_ns,
            allowed_ns,
            ratio,
            verdict,
        }
    }
}

/// Result of one [`BenchResult::regression_check`], kept as gate evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchComparison {
    pub name: String,
    pub baseline_ns: u64,
    pub measured_ns: u64,
    /// Largest elapsed time (ns) that still passes.
    pub allowed_ns: f64,
    /// `measured / baseline`; `None` when the baseline time is zero.
    pub ratio: Option<f64>,
    pub verdict: BenchVerdict,
}

impl BenchComparison {
    pub fn passed(&self) -> bool {
        self.verdict == BenchVerdict::Pass
    }
}

/// One real rendered-frame visual snapshot comparison fed into the gate.
///
/// The frame bytes have already been decoded and compared by
/// `visual_regression::compare_snapshots_cpu`; this type carries that result
/// together with the case identity and tolerance policy so the quality gate
/// blocks on an actual visual regression rather than on a boolean hint.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualSnapshotOutcome {
    pub name: String,
    pub case_digest: CaseDigest,
    pub tolerance: Tolerance,
    pub diff: VisualDiff,
}

impl VisualSnapshotOutcome {
    pub fn new(
        name: impl Into<String>,
        case_digest: CaseDigest,
        tolerance: Tolerance,
        diff: VisualDiff,
    ) -> Self {
        Self {
            name: name.into(),
            case_digest,
            tolerance,
            diff,
        }
    }

    pub fn passed(&self) -> bool {
        self.diff.within(&self.tolerance)
    }

    pub fn comparison(&self) -> VisualSnapshotComparison {
        let passed = self.passed();
        VisualSnapshotComparison {
            name: self.name.clone(),
            case_digest: self.case_digest.to_hex(),
            passed,
            changed_pixels: self.diff.changed_pixels,
            max_channel_delta: self.diff.max_channel_delta,
            summary: self.diff.summary(),
        }
    }
}

/// Serializable, log-ready evidence for one rendered visual snapshot check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VisualSnapshotComparison {
    pub name: String,
    pub case_digest: String,
    pub passed: bool,
    pub changed_pixels: u64,
    pub max_channel_delta: u8,
    pub summary: String,
}

/// Everything CI needs to decide whether the quality gate is green.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QualityGate {
    fuzz: FuzzTargetRegistry,
    coverage: CoverageBaseline,
    benches: Vec<BenchBaseline>,
}

impl QualityGate {
    pub fn new(
        fuzz: FuzzTargetRegistry,
        coverage: CoverageBaseline,
        benches: Vec<BenchBaseline>,
    ) -> Self {
        Self {
            fuzz,
            coverage,
            benches,
        }
    }

    pub fn fuzz(&self) -> &FuzzTargetRegistry {
        &self.fuzz
    }

    pub fn coverage(&self) -> &CoverageBaseline {
        &self.coverage
    }

    pub fn benches(&self) -> &[BenchBaseline] {
        &self.benches
    }

    /// Fold every check into one decision. The gate passes only when the
    /// fuzz rotation is non-empty, coverage passes, and every baseline has a
    /// matching measurement that is not a regression. Missing measurements
    /// and invalid readings fail closed and are reported as blockers.
    pub fn evaluate(&self, coverage_pct: f64, measured: &[BenchResult]) -> GateDecision {
        self.evaluate_with_visuals(coverage_pct, measured, &[])
    }

    /// Fold the same checks plus real rendered visual-snapshot comparisons into
    /// one decision. A snapshot outside its tolerance (or a size mismatch)
    /// becomes a blocker, so the gate is tied to actual rendered pixels.
    pub fn evaluate_with_visuals(
        &self,
        coverage_pct: f64,
        measured: &[BenchResult],
        visuals: &[VisualSnapshotOutcome],
    ) -> GateDecision {
        let mut blockers = Vec::new();

        if self.fuzz.scheduled().is_empty() {
            blockers.push("no enabled continuous fuzz targets".to_owned());
        }

        let coverage = self.coverage.compare(coverage_pct);
        if !coverage.passed() {
            blockers.push(format!(
                "coverage {:?}: measured {:.3}% vs allowed floor {:.3}%",
                coverage.verdict,
                coverage.measured_pct,
                self.coverage.allowed_floor_pct()
            ));
        }

        let mut comparisons = Vec::new();
        for baseline in &self.benches {
            let matching: Vec<_> = measured
                .iter()
                .filter(|result| result.name() == baseline.name())
                .collect();
            match matching.as_slice() {
                [] => {
                    // No measurement for a committed baseline is a failure,
                    // not a skipped check.
                    comparisons.push(BenchComparison {
                        name: baseline.name().to_owned(),
                        baseline_ns: baseline.elapsed_ns(),
                        measured_ns: 0,
                        allowed_ns: baseline.elapsed_ns() as f64
                            * (1.0 + baseline.tolerance_ratio()),
                        ratio: None,
                        verdict: BenchVerdict::Incomparable,
                    });
                    blockers.push(format!("missing bench measurement: {}", baseline.name()));
                }
                [result] => {
                    let comparison = result.regression_check(baseline);
                    if !comparison.passed() {
                        blockers.push(format!(
                            "bench `{}` {:?}: {} ns vs allowed {:.1} ns",
                            baseline.name(),
                            comparison.verdict,
                            comparison.measured_ns,
                            comparison.allowed_ns
                        ));
                    }
                    comparisons.push(comparison);
                }
                _ => {
                    // Two measurements for one baseline make the comparison
                    // ambiguous; refuse to pick one arbitrarily.
                    comparisons.push(BenchComparison {
                        name: baseline.name().to_owned(),
                        baseline_ns: baseline.elapsed_ns(),
                        measured_ns: 0,
                        allowed_ns: baseline.elapsed_ns() as f64
                            * (1.0 + baseline.tolerance_ratio()),
                        ratio: None,
                        verdict: BenchVerdict::Incomparable,
                    });
                    blockers.push(format!(
                        "ambiguous bench measurement for: {}",
                        baseline.name()
                    ));
                }
            }
        }

        let mut visual_comparisons = Vec::with_capacity(visuals.len());
        for outcome in visuals {
            let comparison = outcome.comparison();
            if !comparison.passed {
                blockers.push(format!(
                    "visual snapshot `{}` regression: {}",
                    comparison.name, comparison.summary
                ));
            }
            visual_comparisons.push(comparison);
        }

        GateDecision {
            passed: blockers.is_empty(),
            fuzz_target_count: self.fuzz.scheduled().len(),
            coverage,
            benches: comparisons,
            visuals: visual_comparisons,
            blockers,
        }
    }
}

/// The single pass/fail answer from [`QualityGate::evaluate`], with the
/// evidence needed to explain it in a CI log.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateDecision {
    passed: bool,
    fuzz_target_count: usize,
    coverage: CoverageComparison,
    benches: Vec<BenchComparison>,
    visuals: Vec<VisualSnapshotComparison>,
    blockers: Vec<String>,
}

impl GateDecision {
    pub fn passed(&self) -> bool {
        self.passed
    }

    pub fn fuzz_target_count(&self) -> usize {
        self.fuzz_target_count
    }

    pub fn coverage(&self) -> &CoverageComparison {
        &self.coverage
    }

    pub fn benches(&self) -> &[BenchComparison] {
        &self.benches
    }

    pub fn visuals(&self) -> &[VisualSnapshotComparison] {
        &self.visuals
    }

    pub fn blockers(&self) -> &[String] {
        &self.blockers
    }
}

#[cfg(test)]
#[path = "quality_gate/tests.rs"]
mod quality_gate_tests;
