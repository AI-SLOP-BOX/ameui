//! REQ-551: stable image-snapshot identity across themes/sizes, plus a small
//! performance-measurement report (frame time and cache hits).
//!
//! A visual-regression baseline is only meaningful when the *inputs* that are
//! supposed to produce the same pixels have a stable identity, and when a
//! deliberate theme/size change is guaranteed to change that identity. This is
//! a self-contained, `std`-only *policy* slice of that contract: it hashes the
//! scene parameters a renderer would consume and exposes comparison helpers,
//! but it performs **no GPU capture, no PNG encoding and no pixel readback**.
//! Hosts feed it the same scene description they hand to the renderer; equality
//! of two [`SnapshotDigest`] values means "these captures are expected to be
//! byte-identical images", not "we looked at the pixels".
//!
//! Determinism is explicit rather than inherited from `std::collections`'s
//! `DefaultHasher`: [`capture_digest`] uses a fixed FNV-1a-based two-lane hash
//! with length-prefixed, domain-tagged fields and canonical `f32`-to-bits
//! conversion. The same [`SceneParams`] therefore produce the same 16 bytes on
//! every call, on every process and on every target, without a dependency on a
//! particular standard-library version.
//!
//! The performance half is deliberately honest too: [`PerfRecord::frame_ms`]
//! is a caller-supplied measurement (CPU wall time where no GPU timestamp query
//! exists) and cache hits/misses are caller-supplied counters. Nothing here
//! measures a real frame by itself; it validates budgets and assembles a
//! [`PerfReport`] that *carries* the timing for tools/consumers.
//!
//! Residuals (see module docs of `inspect_hud` for the timing labels): no real
//! multi-OS GPU snapshot, no anti-aliasing tolerance model, and no automated
//! cross-platform pixel comparison are implemented here.

use serde::Serialize;

/// FNV-1a 64-bit offset basis (public domain hash constants).
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Independent offset for the second lane; the two lanes are avalanced and
/// concatenated into a 128-bit digest so single-field changes are visible as
/// many differing bits.
const LANE_B_OFFSET: u64 = 0x9e37_79b9_7f4a_7c15;
const LANE_B_PRIME: u64 = 0x0000_0100_0000_01b5;

/// 128-bit identity of one captured scene's parameters.
///
/// The bytes are the canonical digest value: they can be stored as a baseline
/// key, compared directly, or rendered as lowercase hex via [`Self::to_hex`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SnapshotDigest([u8; 16]);

impl SnapshotDigest {
    /// The raw 16 digest bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Lowercase 32-character hex form, suitable for a baseline manifest.
    pub fn to_hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            out.push(char::from_digit((byte >> 4) as u32, 16).expect("hex nibble"));
            out.push(char::from_digit((byte & 0x0f) as u32, 16).expect("hex nibble"));
        }
        out
    }

    /// Parse a canonical hex digest (with or without a `0x` prefix).
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.strip_prefix("0x").unwrap_or(text);
        if text.len() != 32 {
            return None;
        }
        let mut bytes = [0u8; 16];
        for (slot, pair) in bytes.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
            let hi = (pair[0] as char).to_digit(16)?;
            let lo = (pair[1] as char).to_digit(16)?;
            *slot = ((hi << 4) | lo) as u8;
        }
        Some(Self(bytes))
    }

    /// Number of bits that differ between two digests (`0..=128`).
    pub fn bit_distance(self, other: Self) -> u16 {
        self.0
            .iter()
            .zip(other.0.iter())
            .map(|(&a, &b)| (a ^ b).count_ones() as u16)
            .sum()
    }
}

impl std::fmt::Display for SnapshotDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Kind of a single drawable in a scene. The string form is part of the digest,
/// so two scenes that only differ in draw-call kind cannot collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SceneItemKind {
    #[default]
    Rect,
    Text,
    Image,
}

impl SceneItemKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Text => "text",
            Self::Image => "image",
        }
    }
}

/// One stable, identifiable drawable in the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneItem {
    /// Renderer-stable identity (not a hash-map iteration order).
    pub id: String,
    pub kind: SceneItemKind,
    /// Logical-pixel rectangle `[x, y, width, height]`.
    pub rect: [f32; 4],
    /// Packed RGBA paint value; included so a theme palette change is visible.
    pub color: u32,
}

impl SceneItem {
    pub fn new(id: impl Into<String>, kind: SceneItemKind, rect: [f32; 4], color: u32) -> Self {
        Self {
            id: id.into(),
            kind,
            rect,
            color,
        }
    }
}

impl Default for SceneItem {
    fn default() -> Self {
        Self::new("item", SceneItemKind::Rect, [0.0; 4], 0)
    }
}

/// Everything a renderer needs to know to reproduce a snapshot.
///
/// Field order in `items` is significant (it is the renderer's paint order),
/// while field order in this struct is not: every field is hashed under its own
/// domain tag.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneParams {
    pub theme: String,
    pub width: u32,
    pub height: u32,
    /// Device pixel ratio / presentation scale.
    pub scale: f32,
    pub items: Vec<SceneItem>,
}

impl SceneParams {
    pub fn new(theme: impl Into<String>, width: u32, height: u32, scale: f32) -> Self {
        Self {
            theme: theme.into(),
            width,
            height,
            scale,
            items: Vec::new(),
        }
    }

    /// Append one drawable (builder style, preserving paint order).
    pub fn with_item(mut self, item: SceneItem) -> Self {
        self.items.push(item);
        self
    }
}

impl Default for SceneParams {
    fn default() -> Self {
        Self::new("default", 0, 0, 1.0)
    }
}

/// Compute the stable identity of `params`.
///
/// Pure: no global state, no clock, no allocation in the hash itself, and no
/// dependence on map iteration order. Equivalent parameter values always give
/// byte-identical digests; a change to any hashed field changes them.
pub fn capture_digest(params: &SceneParams) -> SnapshotDigest {
    let mut h = SceneHasher::new();
    // Version tag: a future layout change can bump this so old baselines never
    // silently compare as equal under new semantics.
    h.field("format", b"ameui.scene_digest.v1");
    h.str("theme", &params.theme);
    h.u64("width", u64::from(params.width));
    h.u64("height", u64::from(params.height));
    h.f32("scale", params.scale);
    h.u64("item_count", params.items.len() as u64);
    for (index, item) in params.items.iter().enumerate() {
        h.u64("item_index", index as u64);
        h.str("item_id", &item.id);
        h.str("item_kind", item.kind.as_str());
        h.f32("item_x", item.rect[0]);
        h.f32("item_y", item.rect[1]);
        h.f32("item_w", item.rect[2]);
        h.f32("item_h", item.rect[3]);
        h.u64("item_color", u64::from(item.color));
    }
    h.finish()
}

/// Result of comparing two digests, e.g. a stored baseline and a new capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestDiff {
    pub expected: SnapshotDigest,
    pub actual: SnapshotDigest,
    /// Bit count of the XOR of the two digests; `0` means byte-identical.
    pub differing_bits: u16,
}

impl DigestDiff {
    /// Whether the two captures are expected to be byte-identical images.
    pub const fn equal(&self) -> bool {
        self.differing_bits == 0
    }

    /// Human-readable one-line report for CI logs and baseline manifests.
    pub fn summary(&self) -> String {
        if self.equal() {
            format!("stable {} (0 differing bits)", self.expected.to_hex())
        } else {
            format!(
                "changed {} -> {} ({} differing bits)",
                self.expected, self.actual, self.differing_bits
            )
        }
    }
}

/// Compare a baseline digest with a freshly captured one.
pub fn diff_report(expected: SnapshotDigest, actual: SnapshotDigest) -> DigestDiff {
    DigestDiff {
        expected,
        actual,
        differing_bits: expected.bit_distance(actual),
    }
}

/// Convenience predicate: do two digests identify an identical capture?
pub fn snapshots_match(expected: SnapshotDigest, actual: SnapshotDigest) -> bool {
    diff_report(expected, actual).equal()
}

// ---- deterministic hashing ----------------------------------------------

/// Canonical `f32` bit pattern: all NaNs share one value so "same input" is not
/// defeated by a NaN payload from a different platform or calculation.
fn canonical_f32_bits(value: f32) -> u64 {
    if value.is_nan() {
        u64::from(f32::NAN.to_bits())
    } else {
        u64::from(value.to_bits())
    }
}

/// Avalanche mixer applied to each lane before the digest is emitted.
fn mix(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^= value >> 33;
    value
}

struct SceneHasher {
    lane_a: u64,
    lane_b: u64,
}

impl SceneHasher {
    fn new() -> Self {
        Self {
            lane_a: FNV_OFFSET,
            lane_b: LANE_B_OFFSET,
        }
    }

    /// Hash one named field. Both the name and the payload are length-prefixed,
    /// so the byte stream is unambiguous and domain-separated by field name.
    fn field(&mut self, label: &str, data: &[u8]) {
        self.raw(label.as_bytes());
        self.raw(&[0xff]);
        self.raw(&(data.len() as u64).to_le_bytes());
        self.raw(data);
    }

    fn raw(&mut self, data: &[u8]) {
        for &byte in data {
            self.lane_a = (self.lane_a ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
            self.lane_b = (self.lane_b ^ u64::from(byte)).wrapping_mul(LANE_B_PRIME);
        }
    }

    fn u64(&mut self, label: &str, value: u64) {
        self.field(label, &value.to_le_bytes());
    }

    fn f32(&mut self, label: &str, value: f32) {
        self.u64(label, canonical_f32_bits(value));
    }

    fn str(&mut self, label: &str, value: &str) {
        self.field(label, value.as_bytes());
    }

    fn finish(self) -> SnapshotDigest {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&mix(self.lane_a).to_le_bytes());
        bytes[8..].copy_from_slice(&mix(self.lane_b).to_le_bytes());
        SnapshotDigest(bytes)
    }
}

// ---- performance measurement -------------------------------------------

/// Whether a record's `frame_ms` fits its configured budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetStatus {
    /// No budget was configured; nothing to compare against.
    NoBudget,
    /// The measured frame fits the budget.
    Within,
    /// The measured frame exceeded the budget.
    Exceeded,
}

/// One measured frame: timing plus the cache counters collected for it.
///
/// `frame_ms` is a caller-supplied measurement; this module never starts a
/// timer. Negative / non-finite timings are sanitized to `0.0` so a report is
/// always JSON- and budget-safe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PerfRecord {
    pub frame_ms: f64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub frame_budget_ms: Option<f64>,
}

impl PerfRecord {
    pub fn new(frame_ms: f64, cache_hits: u64, cache_misses: u64) -> Self {
        Self {
            frame_ms: sanitize_ms(frame_ms),
            cache_hits,
            cache_misses,
            frame_budget_ms: None,
        }
    }

    /// Attach a per-frame budget (`<= 0` / non-finite values mean no budget).
    pub fn with_budget(mut self, frame_budget_ms: f64) -> Self {
        if frame_budget_ms.is_finite() && frame_budget_ms > 0.0 {
            self.frame_budget_ms = Some(frame_budget_ms);
        } else {
            self.frame_budget_ms = None;
        }
        self
    }

    pub fn cache_requests(&self) -> u64 {
        self.cache_hits.saturating_add(self.cache_misses)
    }

    /// Cache hit fraction in `0.0..=1.0`; `0.0` when there were no requests.
    pub fn cache_hit_rate(&self) -> f64 {
        hit_rate(self.cache_hits, self.cache_misses)
    }

    pub fn budget_status(&self) -> BudgetStatus {
        match self.frame_budget_ms {
            Some(budget) if self.frame_ms > budget => BudgetStatus::Exceeded,
            Some(_) => BudgetStatus::Within,
            None => BudgetStatus::NoBudget,
        }
    }

    /// True when no configured budget was exceeded (including "no budget").
    pub fn within_budget(&self) -> bool {
        self.budget_status() != BudgetStatus::Exceeded
    }
}

fn sanitize_ms(value: f64) -> f64 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        0.0
    }
}

fn hit_rate(hits: u64, misses: u64) -> f64 {
    let requests = hits.saturating_add(misses);
    if requests == 0 {
        0.0
    } else {
        hits as f64 / requests as f64
    }
}

/// A labeled set of frame measurements, serializable for `amec measure`.
///
/// The `records` vector carries `frame_ms` and `cache_hits` explicitly, which
/// is what makes the report an actual measurement artifact rather than just a
/// pass/fail flag.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PerfReport {
    pub label: String,
    pub records: Vec<PerfRecord>,
}

impl PerfReport {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            records: Vec::new(),
        }
    }

    pub fn push(&mut self, record: PerfRecord) {
        self.records.push(record);
    }

    pub fn frame_count(&self) -> usize {
        self.records.len()
    }

    /// Every measured frame time, in insertion order.
    pub fn frame_timings(&self) -> Vec<f64> {
        self.records.iter().map(|record| record.frame_ms).collect()
    }

    pub fn worst_frame_ms(&self) -> f64 {
        self.records
            .iter()
            .map(|record| record.frame_ms)
            .fold(0.0_f64, f64::max)
    }

    pub fn mean_frame_ms(&self) -> f64 {
        if self.records.is_empty() {
            0.0
        } else {
            self.records
                .iter()
                .map(|record| record.frame_ms)
                .sum::<f64>()
                / self.records.len() as f64
        }
    }

    pub fn total_cache_hits(&self) -> u64 {
        self.records
            .iter()
            .fold(0_u64, |sum, record| sum.saturating_add(record.cache_hits))
    }

    pub fn total_cache_misses(&self) -> u64 {
        self.records
            .iter()
            .fold(0_u64, |sum, record| sum.saturating_add(record.cache_misses))
    }

    pub fn cache_hit_rate(&self) -> f64 {
        hit_rate(self.total_cache_hits(), self.total_cache_misses())
    }

    /// Number of frames that exceeded their configured budget.
    pub fn exceeded_budgets(&self) -> usize {
        self.records
            .iter()
            .filter(|record| record.budget_status() == BudgetStatus::Exceeded)
            .count()
    }

    pub fn all_within_budget(&self) -> bool {
        self.exceeded_budgets() == 0
    }

    /// Compact text form for CLI output; always mentions the frame timing.
    pub fn summary(&self) -> String {
        format!(
            "{}: {} frames, frame_ms=[{}], worst={:.3}ms, cache_hits={}, hit_rate={:.1}%",
            self.label,
            self.frame_count(),
            self.frame_timings()
                .iter()
                .map(|ms| format!("{ms:.3}"))
                .collect::<Vec<_>>()
                .join(","),
            self.worst_frame_ms(),
            self.total_cache_hits(),
            self.cache_hit_rate() * 100.0,
        )
    }
}

impl Default for PerfReport {
    fn default() -> Self {
        Self::new("measurement")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(theme: &str, width: u32, height: u32, scale: f32) -> SceneParams {
        SceneParams::new(theme, width, height, scale).with_item(SceneItem::new(
            "title",
            SceneItemKind::Text,
            [8.0, 12.0, 200.0, 24.0],
            0xff00_0000,
        ))
    }

    /// PIN (REQ-551 completion condition, determinism): the same scene inputs,
    /// built as distinct values in distinct allocations, must produce
    /// byte-identical digests on every call. An implementation that uses a
    /// random seed, a clock, pointer identity or map iteration order fails.
    #[test]
    fn identical_inputs_produce_byte_identical_digests() {
        let first = scene("light", 1280, 720, 1.5);
        let second = scene("light", 1280, 720, 1.5); // separate Strings/Vec/items
        assert_eq!(first, second, "the fixture itself must be equivalent");

        let baseline = capture_digest(&first);
        for _ in 0..16 {
            let again = capture_digest(&second);
            assert_eq!(again.as_bytes(), baseline.as_bytes());
            assert_eq!(again.to_hex(), baseline.to_hex());
            assert_eq!(again, SnapshotDigest::from_hex(&baseline.to_hex()).unwrap());
        }

        // No state leaks between calls: hashing a different scene in between
        // must not perturb a repeat capture of the original.
        let other = capture_digest(&scene("dark", 1280, 720, 1.5));
        assert_ne!(other, baseline);
        assert_eq!(capture_digest(&first), baseline);

        let diff = diff_report(baseline, capture_digest(&second));
        assert!(diff.equal());
        assert_eq!(diff.differing_bits, 0);
        assert!(snapshots_match(baseline, capture_digest(&second)));
        assert!(diff.summary().contains("0 differing bits"));
        assert_eq!(baseline.to_hex().len(), 32);
    }

    /// PIN (REQ-551 completion condition, sensitivity): changing the theme or
    /// the size must yield a *different* digest, with a non-zero bit distance.
    /// An implementation that hashes only pixel dimensions (theme-blind) or
    /// only a palette name (size-blind) fails one of these assertions.
    #[test]
    fn theme_and_size_changes_produce_different_digests() {
        let baseline = capture_digest(&scene("light", 1280, 720, 1.0));

        let cases: [(&str, SceneParams); 5] = [
            ("theme", scene("dark", 1280, 720, 1.0)),
            ("width", scene("light", 1440, 720, 1.0)),
            ("height", scene("light", 1280, 900, 1.0)),
            ("scale", scene("light", 1280, 720, 2.0)),
            (
                "item",
                scene("light", 1280, 720, 1.0).with_item(SceneItem::new(
                    "card",
                    SceneItemKind::Rect,
                    [0.0, 0.0, 40.0, 40.0],
                    0xff11_2233,
                )),
            ),
        ];
        for (label, params) in cases {
            let digest = capture_digest(&params);
            let diff = diff_report(baseline, digest);
            assert_ne!(digest, baseline, "{label} change must alter the digest");
            assert!(!diff.equal(), "{label}: diff_report must report changed");
            assert!(
                diff.differing_bits > 0,
                "{label}: bit distance must be non-zero"
            );
            assert!(!snapshots_match(baseline, digest));
            assert!(diff.summary().contains("changed"));
        }

        // A palette-only change (item color) is visible too: same geometry and
        // theme, different paint, so a baseline cannot mask a theme regression.
        let mut recolored = scene("light", 1280, 720, 1.0);
        recolored.items[0].color = 0xff00_ff00;
        assert_ne!(capture_digest(&recolored), baseline);
    }

    /// PIN (REQ-551 completion condition, perf record): the measurement report
    /// carries frame timing (and cache statistics), not just a pass/fail flag.
    /// Serialization is asserted field-by-field so a report that drops timing
    /// fails even if its counters still look plausible.
    #[test]
    fn perf_report_carries_frame_timing_and_cache_stats() {
        let mut report = PerfReport::new("amec measure --inspect");
        report.push(PerfRecord::new(8.25, 9, 1).with_budget(16.67));
        report.push(PerfRecord::new(12.5, 4, 6).with_budget(16.67));

        assert_eq!(report.frame_count(), 2);
        assert_eq!(report.frame_timings(), vec![8.25, 12.5]);
        assert_eq!(report.worst_frame_ms(), 12.5);
        assert_eq!(report.mean_frame_ms(), 10.375);
        assert_eq!(report.total_cache_hits(), 13);
        assert_eq!(report.total_cache_misses(), 7);
        assert!((report.cache_hit_rate() - 13.0 / 20.0).abs() < 1e-12);
        assert!(report.all_within_budget());
        assert_eq!(report.exceeded_budgets(), 0);

        // The text form mentions the measurement explicitly.
        let text = report.summary();
        assert!(text.contains("frame_ms="), "{text}");
        assert!(text.contains("8.250"), "{text}");

        // The serialized report really carries the timing and cache fields.
        let value = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(value["records"][0]["frame_ms"].as_f64(), Some(8.25));
        assert_eq!(value["records"][1]["frame_ms"].as_f64(), Some(12.5));
        assert_eq!(value["records"][0]["cache_hits"].as_u64(), Some(9));
        assert_eq!(value["records"][0]["cache_misses"].as_u64(), Some(1));
    }

    #[test]
    fn budget_checks_flag_over_budget_frames_only() {
        let ok = PerfRecord::new(10.0, 8, 2).with_budget(16.67);
        assert_eq!(ok.budget_status(), BudgetStatus::Within);
        assert!(ok.within_budget());
        assert_eq!(ok.cache_requests(), 10);
        assert!((ok.cache_hit_rate() - 0.8).abs() < 1e-12);

        let slow = PerfRecord::new(20.0, 0, 0).with_budget(16.67);
        assert_eq!(slow.budget_status(), BudgetStatus::Exceeded);
        assert!(!slow.within_budget());

        // No budget is not a failure, but it is not reported as "Within".
        let unbounded = PerfRecord::new(20.0, 1, 0);
        assert_eq!(unbounded.budget_status(), BudgetStatus::NoBudget);
        assert!(unbounded.within_budget());
        assert_eq!(
            unbounded.with_budget(-1.0).budget_status(),
            BudgetStatus::NoBudget
        );

        let mut report = PerfReport::default();
        report.push(ok);
        report.push(slow);
        assert_eq!(report.exceeded_budgets(), 1);
        assert!(!report.all_within_budget());
        assert_eq!(report.cache_hit_rate(), 0.8);
    }

    #[test]
    fn pathological_inputs_are_sanitized() {
        // NaN payloads must not split an otherwise identical baseline.
        let a = SceneParams::new("light", 100, 100, f32::NAN);
        let b = SceneParams::new("light", 100, 100, f32::NAN);
        assert_eq!(capture_digest(&a), capture_digest(&b));

        let half = u64::MAX / 2;
        let record = PerfRecord::new(f64::NAN, half, half);
        assert_eq!(record.frame_ms, 0.0);
        assert_eq!(record.cache_requests(), u64::MAX - 1);
        assert!((record.cache_hit_rate() - 0.5).abs() < 1e-12);
        // Saturating totals never wrap a counter around to zero.
        assert_eq!(
            PerfRecord::new(0.0, u64::MAX, u64::MAX).cache_requests(),
            u64::MAX
        );
        assert!(record.with_budget(f64::NAN).frame_budget_ms.is_none());
        assert!(PerfReport::new("empty").frame_timings().is_empty());
        assert_eq!(PerfReport::new("empty").mean_frame_ms(), 0.0);
    }
}
