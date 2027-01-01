//! REQ-568: pure GPU timestamp profiling — per-pass GPU time in frame metrics,
//! with budget-violation detection.
//!
//! A renderer that has a GPU timestamp query (or any other raw pass timer)
//! feeds this module the ticks it observed. [`GpuPass`] keeps one pass's label
//! and its raw begin/end timestamps; [`GpuProfile`] is the frame-metrics
//! aggregate that carries those passes and derives total / worst / mean time;
//! [`GpuBudgetGuard`] compares the aggregate against a [`GpuBudget`] and
//! returns the exact passes (and the frame total) that are over budget.
//!
//! Everything here is policy-only: `std`-safe, deterministic, and free of
//! clocks, GPU calls, I/O and global state. The same raw timings always give
//! the same aggregate and the same violations, which makes both rules directly
//! pin-able. Durations are stored as raw query ticks (`u64` nanoseconds) and
//! converted to milliseconds only at the edges, so backwards or wrapped query
//! results saturate to zero instead of producing negative time.
//!
//! HONEST SCOPE / RESIDUAL: no real wgpu timestamp-query pool is created, no
//! query is written or read back, and no renderer pass is instrumented here.
//! The runtime's existing `FrameMetrics::gpu_submit_ms` stays a CPU-wall
//! submission proxy; this module neither mutates that struct nor claims to be
//! real GPU execution time on its own. A host must supply genuine query ticks
//! (and set an honest [`GpuProfile::timing_source`]) for the numbers to be real
//! GPU timestamps. No HUD/DSL/CLI wiring is included either.

use serde::Serialize;

/// Provenance label for timings that really came from a GPU timestamp query.
pub const GPU_TIMING_SOURCE_QUERY: &str = "gpu_timestamp_query";

/// Provenance label for per-pass durations supplied by the host without an
/// absolute query clock (e.g. a CPU-wall proxy).
pub const GPU_TIMING_SOURCE_HOST: &str = "host_supplied_pass_duration";

/// Raw nanoseconds to milliseconds.
fn ns_to_ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.0
}

/// One GPU pass's raw timing: a stable label plus the begin/end timestamp-query
/// ticks. Keeping the raw stamps (rather than only a duration) is what makes
/// the result an actual measurement rather than a pass/fail flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GpuPass {
    /// Stable renderer pass name, e.g. `shadow`, `opaque`, `post`, `ui`.
    pub name: String,
    /// Timestamp-query tick at pass begin (nanoseconds).
    pub start_ns: u64,
    /// Timestamp-query tick at pass end (nanoseconds).
    pub end_ns: u64,
}

impl GpuPass {
    pub fn new(name: impl Into<String>, start_ns: u64, end_ns: u64) -> Self {
        Self {
            name: name.into(),
            start_ns,
            end_ns,
        }
    }

    /// Build a pass from a duration alone, for hosts that have no absolute
    /// query clock. The begin stamp is pinned to zero so `duration_ns()` still
    /// reports exactly the supplied value.
    pub fn from_duration(name: impl Into<String>, duration_ns: u64) -> Self {
        Self::new(name, 0, duration_ns)
    }

    /// Elapsed ticks, saturating to zero when `end_ns < start_ns` (a wrapped or
    /// reset query counter must never produce negative GPU time).
    pub fn duration_ns(&self) -> u64 {
        self.end_ns.saturating_sub(self.start_ns)
    }

    /// Elapsed time in milliseconds.
    pub fn duration_ms(&self) -> f64 {
        ns_to_ms(self.duration_ns())
    }

    /// Whether the pass took no measurable time.
    pub fn is_empty(&self) -> bool {
        self.duration_ns() == 0
    }
}

/// Budget limits applied to one frame's GPU profile. Non-finite and
/// non-positive values mean "no budget" and are normalized to `None`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GpuBudget {
    /// Maximum total GPU time for the whole frame.
    pub frame_ms: Option<f64>,
    /// Maximum time any single pass may take.
    pub pass_ms: Option<f64>,
}

impl GpuBudget {
    pub fn new(frame_ms: Option<f64>, pass_ms: Option<f64>) -> Self {
        let clean = |value: Option<f64>| value.filter(|ms| ms.is_finite() && *ms > 0.0);
        Self {
            frame_ms: clean(frame_ms),
            pass_ms: clean(pass_ms),
        }
    }

    /// A guard that never flags a violation.
    pub fn unlimited() -> Self {
        Self::new(None, None)
    }
}

/// Which limit a [`GpuViolation`] refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GpuViolationKind {
    /// The sum of all pass durations exceeded the frame budget.
    FrameTotal,
    /// One pass exceeded the per-pass budget.
    Pass,
}

/// A single detected budget violation, carrying its measured value and limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GpuViolation {
    pub kind: GpuViolationKind,
    /// Offending pass name; empty for a frame-total violation.
    pub pass: String,
    pub measured_ms: f64,
    pub limit_ms: f64,
}

/// Result of a budget check. An empty `violations` list means "within budget".
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct GpuBudgetReport {
    pub violations: Vec<GpuViolation>,
}

impl GpuBudgetReport {
    /// True when no configured budget was exceeded.
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }

    pub fn violations(&self) -> &[GpuViolation] {
        &self.violations
    }

    /// Whether the whole frame was over its total budget.
    pub fn frame_exceeded(&self) -> bool {
        self.violations
            .iter()
            .any(|violation| violation.kind == GpuViolationKind::FrameTotal)
    }

    /// Names of the individual passes that were over budget, in frame order.
    pub fn offending_passes(&self) -> Vec<&str> {
        self.violations
            .iter()
            .filter(|violation| violation.kind == GpuViolationKind::Pass)
            .map(|violation| violation.pass.as_str())
            .collect()
    }
}

/// Compares a [`GpuProfile`] against a [`GpuBudget`]. Pure: same inputs, same
/// report, in a stable order (frame total first, then passes in frame order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuBudgetGuard {
    budget: GpuBudget,
}

impl GpuBudgetGuard {
    pub fn new(budget: GpuBudget) -> Self {
        Self { budget }
    }

    pub const fn budget(&self) -> GpuBudget {
        self.budget
    }

    /// Collect *every* violation. A frame can exceed its total budget while a
    /// different subset of passes exceeds the per-pass budget; both are
    /// reported rather than short-circuiting on the first failure.
    pub fn check(&self, profile: &GpuProfile) -> GpuBudgetReport {
        let mut violations = Vec::new();

        if let Some(limit) = self.budget.frame_ms {
            let total = profile.total_ms();
            if total > limit {
                violations.push(GpuViolation {
                    kind: GpuViolationKind::FrameTotal,
                    pass: String::new(),
                    measured_ms: total,
                    limit_ms: limit,
                });
            }
        }

        if let Some(limit) = self.budget.pass_ms {
            for pass in profile.over_budget_passes(limit) {
                violations.push(GpuViolation {
                    kind: GpuViolationKind::Pass,
                    pass: pass.name.clone(),
                    measured_ms: pass.duration_ms(),
                    limit_ms: limit,
                });
            }
        }

        GpuBudgetReport { violations }
    }
}

/// The GPU-side frame-metrics record: all raw pass timings for one frame plus
/// a provenance label saying what the numbers actually are.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GpuProfile {
    /// Frame index, so a profile can be correlated with `FrameMetrics`.
    pub frame_index: u64,
    /// Raw pass timings, in submission order.
    pub passes: Vec<GpuPass>,
    /// Honest label for the timing source (query ticks vs. host proxy).
    pub timing_source: &'static str,
}

impl GpuProfile {
    pub fn new(frame_index: u64) -> Self {
        Self {
            frame_index,
            passes: Vec::new(),
            timing_source: GPU_TIMING_SOURCE_QUERY,
        }
    }

    /// Override the provenance label, e.g. [`GPU_TIMING_SOURCE_HOST`] when only
    /// CPU-wall pass durations are available.
    pub fn with_source(mut self, timing_source: &'static str) -> Self {
        self.timing_source = timing_source;
        self
    }

    pub fn push(&mut self, pass: GpuPass) {
        self.passes.push(pass);
    }

    /// Record one pass from raw query ticks.
    pub fn record(&mut self, name: impl Into<String>, start_ns: u64, end_ns: u64) {
        self.push(GpuPass::new(name, start_ns, end_ns));
    }

    pub fn pass_count(&self) -> usize {
        self.passes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }

    /// Every pass duration in milliseconds, in frame order.
    pub fn pass_durations_ms(&self) -> Vec<f64> {
        self.passes.iter().map(GpuPass::duration_ms).collect()
    }

    /// Sum of the *pass durations* (saturating), not the wall span from the
    /// first begin stamp to the last end stamp.
    pub fn total_ns(&self) -> u64 {
        self.passes
            .iter()
            .fold(0_u64, |sum, pass| sum.saturating_add(pass.duration_ns()))
    }

    pub fn total_ms(&self) -> f64 {
        ns_to_ms(self.total_ns())
    }

    /// The slowest pass by raw duration, or `None` for an empty profile.
    pub fn worst_pass(&self) -> Option<&GpuPass> {
        self.passes
            .iter()
            .max_by(|a, b| a.duration_ns().cmp(&b.duration_ns()))
    }

    pub fn worst_pass_ms(&self) -> f64 {
        self.worst_pass().map_or(0.0, GpuPass::duration_ms)
    }

    /// Mean pass duration; zero for an empty profile.
    pub fn mean_pass_ms(&self) -> f64 {
        if self.passes.is_empty() {
            0.0
        } else {
            self.total_ms() / self.passes.len() as f64
        }
    }

    /// Passes whose duration exceeds `limit_ms`, in frame order. Invalid or
    /// non-positive limits select nothing. `measured == limit` is within budget.
    pub fn over_budget_passes(&self, limit_ms: f64) -> Vec<&GpuPass> {
        if !limit_ms.is_finite() || limit_ms <= 0.0 {
            return Vec::new();
        }
        self.passes
            .iter()
            .filter(|pass| pass.duration_ms() > limit_ms)
            .collect()
    }

    /// Compact text form for HUD / CLI logs; always mentions the recorded GPU
    /// time and the worst pass.
    pub fn summary(&self) -> String {
        match self.worst_pass() {
            Some(worst) => format!(
                "frame {}: {} passes, total={:.3}ms, worst={}({:.3}ms), source={}",
                self.frame_index,
                self.pass_count(),
                self.total_ms(),
                worst.name,
                worst.duration_ms(),
                self.timing_source,
            ),
            None => format!(
                "frame {}: 0 passes, total=0.000ms, source={}",
                self.frame_index, self.timing_source
            ),
        }
    }
}

impl Default for GpuProfile {
    fn default() -> Self {
        Self::new(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five passes with gaps and a trailing zero-length pass. Sum of durations
    /// = 17.5ms, but the wall span (last end - first begin) = 29ms, so an
    /// implementation that confuses the two is caught by the aggregation pin.
    fn sample_profile() -> GpuProfile {
        let mut profile = GpuProfile::new(42);
        profile.record("shadow", 1_000_000, 2_000_000); // 1.0ms
        profile.record("opaque", 3_000_000, 4_000_000); // 1.0ms
        profile.record("post", 5_000_000, 9_000_000); // 4.0ms
        profile.record("ui", 10_000_000, 21_500_000); // 11.5ms
        profile.record("empty", 30_000_000, 30_000_000); // 0.0ms
        profile
    }

    /// PIN (REQ-568, aggregation): the aggregate is derived from the raw
    /// per-pass timestamps. Total must be the sum of pass durations (not the
    /// first-to-last wall span), worst must be the slowest pass (not the first
    /// or last one), and every raw stamp/name must survive into frame metrics.
    #[test]
    fn profile_aggregates_raw_pass_timings_into_total_worst_and_mean() {
        let profile = sample_profile();

        assert_eq!(profile.frame_index, 42);
        assert_eq!(profile.pass_count(), 5);
        assert!(!profile.is_empty());
        assert_eq!(profile.pass_durations_ms(), vec![1.0, 1.0, 4.0, 11.5, 0.0]);
        assert_eq!(profile.total_ns(), 17_500_000);
        assert_eq!(profile.total_ms(), 17.5);
        assert_ne!(
            profile.total_ms(),
            ns_to_ms(30_000_000 - 1_000_000),
            "total must sum pass durations, not measure first-begin..last-end"
        );

        let worst = profile.worst_pass().expect("profile has passes");
        assert_eq!(worst.name, "ui");
        assert_eq!(worst.start_ns, 10_000_000);
        assert_eq!(worst.end_ns, 21_500_000);
        assert_eq!(worst.duration_ns(), 11_500_000);
        assert_eq!(profile.worst_pass_ms(), 11.5);
        assert_eq!(profile.mean_pass_ms(), 3.5);

        // Raw per-pass GPU time is really recorded in the frame-metrics record.
        assert_eq!(profile.passes[3].name, "ui");
        assert_eq!(profile.passes[3].start_ns, 10_000_000);
        assert_eq!(profile.passes[3].end_ns, 21_500_000);
        assert_eq!(profile.passes[4].duration_ms(), 0.0);
        assert!(profile.passes[4].is_empty());

        let summary = profile.summary();
        assert!(summary.contains("17.500"), "{summary}");
        assert!(summary.contains("worst=ui(11.500ms)"), "{summary}");
        assert!(summary.contains(GPU_TIMING_SOURCE_QUERY), "{summary}");
    }

    /// PIN (REQ-568, aggregation edge cases): empty aggregates are zeroed, and
    /// a wrapped/backwards query tick saturates to zero instead of underflowing
    /// into a huge or negative duration.
    #[test]
    fn empty_profile_and_wrapped_timestamp_are_safe() {
        let empty = GpuProfile::new(0);
        assert!(empty.is_empty());
        assert_eq!(empty.pass_count(), 0);
        assert_eq!(empty.total_ns(), 0);
        assert_eq!(empty.total_ms(), 0.0);
        assert_eq!(empty.worst_pass(), None);
        assert_eq!(empty.worst_pass_ms(), 0.0);
        assert_eq!(empty.mean_pass_ms(), 0.0);
        assert!(empty.pass_durations_ms().is_empty());
        assert!(empty.summary().contains("0 passes"));

        let mut profile = GpuProfile::new(1);
        profile.record("wrapped", 9_000_000, 8_500_000); // end < start
        profile.push(GpuPass::from_duration("synthetic", 2_000_000));
        assert_eq!(profile.passes[0].duration_ns(), 0);
        assert_eq!(profile.passes[0].duration_ms(), 0.0);
        assert!(profile.passes[0].is_empty());
        assert_eq!(profile.passes[1].start_ns, 0);
        assert_eq!(profile.passes[1].end_ns, 2_000_000);
        assert_eq!(profile.total_ms(), 2.0);
        assert_eq!(profile.worst_pass().unwrap().name, "synthetic");
    }

    /// PIN (REQ-568, violation detection): the guard reports the frame-total
    /// violation and *every* over-budget pass, with their measured values and
    /// limits. A guard that stops at the first failure, or reports only the
    /// worst pass, fails the two-pass assertion.
    #[test]
    fn guard_flags_frame_total_and_every_over_budget_pass() {
        let profile = sample_profile();
        let guard = GpuBudgetGuard::new(GpuBudget::new(Some(16.0), Some(3.0)));
        let report = guard.check(&profile);

        assert!(!report.passed());
        assert_eq!(report.violations().len(), 3);
        assert!(report.frame_exceeded());

        let frame = &report.violations()[0];
        assert_eq!(frame.kind, GpuViolationKind::FrameTotal);
        assert!(frame.pass.is_empty());
        assert_eq!(frame.measured_ms, 17.5);
        assert_eq!(frame.limit_ms, 16.0);

        let pass_violations: Vec<_> = report
            .violations()
            .iter()
            .filter(|violation| violation.kind == GpuViolationKind::Pass)
            .collect();
        assert_eq!(pass_violations.len(), 2);
        assert_eq!(pass_violations[0].pass, "post");
        assert_eq!(pass_violations[0].measured_ms, 4.0);
        assert_eq!(pass_violations[0].limit_ms, 3.0);
        assert_eq!(pass_violations[1].pass, "ui");
        assert_eq!(pass_violations[1].measured_ms, 11.5);
        assert_eq!(pass_violations[1].limit_ms, 3.0);
        assert_eq!(report.offending_passes(), vec!["post", "ui"]);

        // The aggregate query the guard relies on agrees with the report.
        let over: Vec<_> = profile
            .over_budget_passes(3.0)
            .iter()
            .map(|pass| pass.name.as_str())
            .collect();
        assert_eq!(over, vec!["post", "ui"]);
    }

    /// PIN (REQ-568, violation boundaries): `measured == limit` is within
    /// budget, no/invalid budget is never a violation, and a frame-only budget
    /// does not implicitly flag individual passes.
    #[test]
    fn budget_boundary_is_inclusive_and_unlimited_budget_passes() {
        let mut profile = GpuProfile::new(7);
        profile.record("exact", 0, 3_000_000); // exactly 3ms
        let guard = GpuBudgetGuard::new(GpuBudget::new(Some(3.0), Some(3.0)));
        let report = guard.check(&profile);
        assert!(report.passed(), "measured == limit must not be a violation");
        assert!(report.violations().is_empty());
        assert!(!report.frame_exceeded());
        assert!(profile.over_budget_passes(3.0).is_empty());

        let unlimited = GpuBudgetGuard::new(GpuBudget::new(Some(f64::NAN), Some(-1.0)));
        assert_eq!(unlimited.budget(), GpuBudget::unlimited());
        assert!(unlimited.check(&sample_profile()).passed());

        let frame_only = GpuBudgetGuard::new(GpuBudget::new(Some(16.0), None));
        let report = frame_only.check(&sample_profile());
        assert_eq!(report.violations().len(), 1);
        assert!(report.frame_exceeded());
        assert!(report.offending_passes().is_empty());

        let pass_only = GpuBudgetGuard::new(GpuBudget::new(None, Some(3.0)));
        let report = pass_only.check(&sample_profile());
        assert_eq!(report.violations().len(), 2);
        assert!(!report.frame_exceeded());
        assert_eq!(report.offending_passes(), vec!["post", "ui"]);
    }

    /// PIN (REQ-568, metrics carrier): serializing the profile keeps the raw
    /// per-pass timestamps and the frame index, so the GPU time is a real
    /// measurement artifact rather than an in-memory-only pass/fail flag.
    #[test]
    fn serialized_profile_carries_raw_per_pass_timings() {
        let profile = sample_profile().with_source(GPU_TIMING_SOURCE_HOST);
        let value = serde_json::to_value(&profile).expect("profile serializes");

        assert_eq!(value["frame_index"].as_u64(), Some(42));
        assert_eq!(
            value["timing_source"].as_str(),
            Some(GPU_TIMING_SOURCE_HOST)
        );
        assert_eq!(value["passes"].as_array().unwrap().len(), 5);
        assert_eq!(value["passes"][3]["name"].as_str(), Some("ui"));
        assert_eq!(value["passes"][3]["start_ns"].as_u64(), Some(10_000_000));
        assert_eq!(value["passes"][3]["end_ns"].as_u64(), Some(21_500_000));

        let report = GpuBudgetGuard::new(GpuBudget::new(Some(16.0), Some(3.0))).check(&profile);
        let value = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(value["violations"][0]["kind"].as_str(), Some("FrameTotal"));
        assert_eq!(value["violations"][1]["kind"].as_str(), Some("Pass"));
        assert_eq!(value["violations"][1]["pass"].as_str(), Some("post"));
        assert_eq!(value["violations"][2]["pass"].as_str(), Some("ui"));
    }
}
