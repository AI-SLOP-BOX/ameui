//! REQ-573 — blinking carets and scroll anchoring across top insertions.
//!
//! Two small, pure helpers cover the "soft" text-view behaviours that are
//! usually smeared across the event loop and the paint pass:
//!
//! 1. [`CaretBlink`] is a *stateless* blinking profile. A host supplies the
//!    current millisecond clock and reads [`CaretBlink::visible_at`]; there is
//!    no timer, no toggle accumulator and no hidden state, so two calls at the
//!    same timestamp always agree and a missed frame cannot shift the phase.
//!    The phase is a fraction of a full on+off `period`, and `duty` is the
//!    fraction of that period during which the caret is painted.
//! 2. [`ScrollAnchor`] remembers *which row* sat under the viewport top and
//!    *where* inside that row, using a stable row key instead of a row index.
//!    [`ScrollAnchor::resolve`] re-finds that key in the (possibly changed) row
//!    list and returns the scroll offset that keeps the same content pinned to
//!    the top. Rows inserted **above** the anchor simply add their height to
//!    the summed prefix, so the visible content does not jump; rows inserted
//!    below the anchor leave the result untouched.
//!
//! Both APIs are deterministic and finite-safe. There is no `ViewTree`, no
//! winit `Instant`, no widget state and no paint wiring here — hosts feed in a
//! millisecond clock / row list and read back a boolean / pixel offset. The
//! pure APIs and their pins are consumed today; wiring the existing caret tick
//! and `ScrollView` offset plumbing to them remains pending (see Residual).
//!
//! Residual (intentional): this is the algorithm slice only. The window's
//! current 530 ms `caret_blink_due` toggle and its `ScrollView` offset updates
//! do not yet consult this module, and there is no `.ame` declaration for the
//! blink period/duty or the anchor policy. Real-device verification (blink
//! cadence readability, momentum-scroll interaction) is likewise out of scope.

/// Stateless blinking profile for a caret that is not currently being edited.
///
/// `period_ms` is the length of one full on+off cycle and `duty` is the
/// fraction of that cycle spent visible (`0.5` means on for the first half,
/// off for the second half). At construction a non-finite `duty` falls back to
/// [`CaretBlink::DEFAULT`]'s `0.5` and any other value is clamped to `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretBlink {
    period_ms: u64,
    duty: f32,
}

impl CaretBlink {
    /// A comfortable default: 1060 ms per cycle at 50% duty, i.e. on for 530 ms
    /// and off for 530 ms (the cadence the current window tick approximates).
    pub const DEFAULT: Self = Self {
        period_ms: 1060,
        duty: 0.5,
    };

    /// Build a blinking profile from a full-cycle period and a visible duty.
    pub fn new(period_ms: u64, duty: f32) -> Self {
        let duty = if duty.is_finite() {
            duty.clamp(0.0, 1.0)
        } else {
            Self::DEFAULT.duty
        };
        Self { period_ms, duty }
    }

    /// Full on+off cycle length in milliseconds (`0` means "solid", no cycle).
    pub const fn period_ms(&self) -> u64 {
        self.period_ms
    }

    /// Fraction of the cycle during which the caret is visible, in `0..=1`.
    pub const fn duty(&self) -> f32 {
        self.duty
    }

    /// Normalized phase in `[0, 1)` at `now_ms` — `0` at the start of each
    /// cycle. A zero period is degenerate and pins the phase at `0`.
    pub fn phase_at(&self, now_ms: u64) -> f32 {
        if self.period_ms == 0 {
            return 0.0;
        }
        let phase = (now_ms % self.period_ms) as f64 / self.period_ms as f64;
        (phase as f32).min(1.0 - f32::EPSILON * 0.5)
    }

    /// Whether the caret is painted at `now_ms`.
    ///
    /// The caret is visible while the cycle phase is strictly below `duty`.
    /// Degenerate configurations fail closed in the obvious way: `duty <= 0`
    /// is never visible, `duty >= 1` and a zero period are always visible (a
    /// solid caret, so a bad config cannot hide the insertion point).
    ///
    /// This is a pure function of `now_ms` — no call order or frame timing is
    /// involved — so toggling on/off is fully reproducible from the clock.
    pub fn visible_at(&self, now_ms: u64) -> bool {
        if self.duty <= 0.0 {
            return false;
        }
        if self.period_ms == 0 || self.duty >= 1.0 {
            return true;
        }
        (self.phase_at(now_ms) as f64) < self.duty as f64
    }

    /// Milliseconds remaining from `now_ms` until the next discrete visibility
    /// flip, matching [`Self::visible_at`]. Returns `None` for profiles that
    /// never flip (`period_ms <= 1`, `duty <= 0`, `duty >= 1`, or duties whose
    /// threshold falls outside any discrete millisecond boundary).
    pub fn next_transition_ms(&self, now_ms: u64) -> Option<u64> {
        if self.period_ms <= 1 || self.duty <= 0.0 || self.duty >= 1.0 {
            return None;
        }
        // Find the smallest offset in 0..=period_ms where visible_at becomes false,
        // matching the exact f32/f64 comparison in phase_at/visible_at.
        let mut lo = 0u64;
        let mut hi = self.period_ms;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let phase = (mid as f32 / self.period_ms as f32) as f64;
            if phase < self.duty as f64 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let on_ms = lo;
        if on_ms == 0 || on_ms >= self.period_ms {
            return None;
        }
        let offset = now_ms % self.period_ms;
        if offset < on_ms {
            Some(on_ms - offset)
        } else {
            Some(self.period_ms - offset)
        }
    }
}

impl Default for CaretBlink {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One scrollable row: a stable identity plus its pixel height.
///
/// Heights are clamped to a finite, non-negative value at construction so a
/// malformed measurement cannot poison a summed prefix or produce a NaN scroll
/// offset.
#[derive(Debug, Clone, PartialEq)]
pub struct AnchorRow {
    key: String,
    height: f64,
}

impl AnchorRow {
    /// Build a row with a stable `key` and a pixel `height`.
    pub fn new(key: impl Into<String>, height: f64) -> Self {
        Self {
            key: key.into(),
            height: if height.is_finite() {
                height.max(0.0)
            } else {
                0.0
            },
        }
    }

    /// Stable row key used for anchoring.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Non-negative, finite row height in pixels.
    pub const fn height(&self) -> f64 {
        self.height
    }
}

/// The row sitting under the viewport top, addressed by stable key + the
/// intra-row pixel offset at which the viewport top falls.
///
/// A key (rather than an index) is essential: inserting or removing rows above
/// shifts indices, but the anchor must keep referring to the same content.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollAnchor {
    key: String,
    offset: f64,
}

impl ScrollAnchor {
    /// Build an anchor for row `key` at `offset` pixels from that row's top.
    /// Non-finite offsets fail closed to `0.0`.
    pub fn new(key: impl Into<String>, offset: f64) -> Self {
        Self {
            key: key.into(),
            offset: if offset.is_finite() { offset } else { 0.0 },
        }
    }

    /// Stable key of the anchored row.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Pixels from the anchored row's top to the viewport top.
    pub const fn offset(&self) -> f64 {
        self.offset
    }

    /// Capture the anchor for a viewport whose top sits at `scroll_offset` in
    /// the given row list. Returns `None` for an empty list or a non-finite
    /// offset.
    ///
    /// If the top falls inside a row, that row and the intra-row distance are
    /// used. Past the end of the content the last row is anchored at its far
    /// edge, so a list scrolled to the bottom stays at the bottom. A negative
    /// (overscrolled) offset anchors the first row with a negative intra-row
    /// offset, preserving the overscroll.
    pub fn capture(rows: &[AnchorRow], scroll_offset: f64) -> Option<Self> {
        if !scroll_offset.is_finite() {
            return None;
        }
        let mut start = 0.0_f64;
        let mut last: Option<(&AnchorRow, f64)> = None;
        for row in rows {
            if scroll_offset < start + row.height() {
                return Some(Self::new(row.key(), scroll_offset - start));
            }
            last = Some((row, start));
            start += row.height();
        }
        // Beyond the last row: keep the bottom row pinned at its far edge.
        last.map(|(row, _)| Self::new(row.key(), row.height()))
    }

    /// Recompute the scroll offset that keeps this anchor at the viewport top
    /// in `rows`. Returns `None` if the anchored key is no longer present.
    ///
    /// The result is the summed height of every row before the anchored key
    /// plus the captured intra-row `offset`. Rows inserted above the anchor
    /// therefore add their height automatically; rows inserted below it do
    /// not affect the result. This is the preservation guarantee: content
    /// visible before an insertion at the top stays visually stationary.
    pub fn resolve(&self, rows: &[AnchorRow]) -> Option<f64> {
        let mut start = 0.0_f64;
        for row in rows {
            if row.key() == self.key {
                let target = start + self.offset();
                return target.is_finite().then_some(target);
            }
            start += row.height();
            if !start.is_finite() {
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(spec: &[(&str, f64)]) -> Vec<AnchorRow> {
        spec.iter()
            .map(|(key, height)| AnchorRow::new(*key, *height))
            .collect()
    }

    /// PIN (REQ-573): the blink is a periodic, duty-bounded *phase* of an
    /// absolute clock. At 50% duty the first half of every 1060 ms cycle is
    /// visible and the second half hidden, and the pattern repeats exactly at
    /// each period boundary.
    #[test]
    fn pin_blink_phase_is_periodic_and_duty_bounded() {
        let blink = CaretBlink::new(1000, 0.5);
        for cycle in 0..3 {
            let base = cycle * 1000;
            assert!(blink.visible_at(base), "cycle start must be visible");
            assert!(blink.visible_at(base + 1));
            assert!(blink.visible_at(base + 499));
            assert!(!blink.visible_at(base + 500), "half-period boundary hides");
            assert!(!blink.visible_at(base + 999));
        }
        assert_eq!(blink.phase_at(0), 0.0);
        assert_eq!(blink.phase_at(250), 0.25);
        assert_eq!(blink.phase_at(1000), 0.0, "phase wraps each period");
        assert!(blink.phase_at(999) < 1.0);

        // A different duty moves the phase boundary; a stub with a hard-coded
        // 50% duty cannot satisfy both profiles.
        let quarter = CaretBlink::new(1000, 0.25);
        assert!(quarter.visible_at(249));
        assert!(!quarter.visible_at(250));
        assert_eq!(quarter.duty(), 0.25);
    }

    /// PIN (REQ-573, discriminating): `visible_at` is a pure function of the
    /// timestamp. Repeating a query, or interleaving other queries, never
    /// toggles the answer — a stateful "flip on every call" stub fails this.
    #[test]
    fn pin_blink_is_stateless_at_a_given_timestamp() {
        let blink = CaretBlink::default();
        let at_200 = blink.visible_at(200);
        assert_eq!(blink.visible_at(200), at_200);
        assert_eq!(blink.visible_at(700), blink.visible_at(700));
        // 0 and one full period are the same phase, hence the same visibility.
        assert_eq!(blink.visible_at(0), blink.visible_at(1060));
        assert_ne!(blink.visible_at(0), blink.visible_at(530));
    }

    /// PIN (REQ-573): degenerate blink configs fail closed — duty 0 hides,
    /// duty 1 and a zero period keep a solid caret, non-finite duty falls back
    /// to the default, and clamping rejects out-of-range duties.
    #[test]
    fn pin_blink_degenerate_configs_are_total() {
        assert!(!CaretBlink::new(1000, 0.0).visible_at(10));
        assert!(CaretBlink::new(1000, 1.0).visible_at(10));
        assert!(CaretBlink::new(0, 0.5).visible_at(10)); // solid: no cycle
        assert_eq!(CaretBlink::new(0, 0.5).phase_at(10), 0.0);
        assert_eq!(CaretBlink::new(1000, f32::NAN).duty(), 0.5);
        assert_eq!(CaretBlink::new(1000, 4.0).duty(), 1.0);
        assert_eq!(CaretBlink::new(1000, -2.0).duty(), 0.0);
        assert_eq!(CaretBlink::DEFAULT, CaretBlink::default());
        assert_eq!(CaretBlink::DEFAULT.period_ms(), 1060);
    }

    /// PIN (REQ-573): capture identifies the row under the viewport top by
    /// key and records the intra-row offset; past the end it anchors the last
    /// row at its far edge; a negative offset keeps the overscroll.
    #[test]
    fn pin_capture_finds_anchor_row_and_offset() {
        let list = rows(&[("a", 20.0), ("b", 30.0), ("c", 40.0), ("d", 50.0)]);
        let anchor = ScrollAnchor::capture(&list, 55.0).expect("non-empty list");
        assert_eq!(anchor.key(), "c"); // a+b = 50, c spans 50..90
        assert_eq!(anchor.offset(), 5.0);

        let first = ScrollAnchor::capture(&list, 0.0).unwrap();
        assert_eq!((first.key(), first.offset()), ("a", 0.0));
        let overscroll = ScrollAnchor::capture(&list, -7.0).unwrap();
        assert_eq!((overscroll.key(), overscroll.offset()), ("a", -7.0));
        let bottom = ScrollAnchor::capture(&list, 10_000.0).unwrap();
        assert_eq!((bottom.key(), bottom.offset()), ("d", 50.0));

        assert!(ScrollAnchor::capture(&[], 0.0).is_none());
        assert!(ScrollAnchor::capture(&list, f64::NAN).is_none());
    }

    /// PIN (REQ-573, discriminating): inserting rows ABOVE the anchor adds
    /// exactly their height to the resolved scroll offset, so the anchored
    /// content stays under the viewport top. An unadjusted offset (the old
    /// value) is provably wrong here — that is the bug this pin guards.
    #[test]
    fn pin_scroll_offset_preserved_across_insertions_above() {
        let before = rows(&[("a", 20.0), ("b", 30.0), ("c", 40.0), ("d", 50.0)]);
        let anchor = ScrollAnchor::capture(&before, 55.0).unwrap(); // row c +5

        // Insert 10 + 15 = 25 px of content above the anchor.
        let after = rows(&[
            ("a", 20.0),
            ("new-x", 10.0),
            ("b", 30.0),
            ("new-y", 15.0),
            ("c", 40.0),
            ("d", 50.0),
        ]);
        let preserved = anchor.resolve(&after).unwrap();
        assert_eq!(preserved, 80.0, "55 + 25 inserted pixels above");
        assert_ne!(
            preserved, 55.0,
            "leaving the offset unadjusted jumps content"
        );
        // The anchor still points at row c, now starting at 75.
        assert_eq!(ScrollAnchor::capture(&after, preserved).unwrap().key(), "c");

        // Inserting below the anchor changes nothing above it.
        let with_below = rows(&[
            ("a", 20.0),
            ("new-x", 10.0),
            ("b", 30.0),
            ("new-y", 15.0),
            ("c", 40.0),
            ("tail", 99.0),
            ("d", 50.0),
        ]);
        assert_eq!(anchor.resolve(&with_below), Some(80.0));
    }

    /// PIN (REQ-573, discriminating): anchoring is by stable key, not index.
    /// An index-based anchor would silently follow the inserted row; the
    /// key-based anchor keeps referring to the original content.
    #[test]
    fn pin_anchor_is_keyed_not_indexed() {
        let before = rows(&[("a", 20.0), ("b", 30.0), ("c", 40.0)]);
        let anchor = ScrollAnchor::capture(&before, 25.0).unwrap(); // row b +5
        assert_eq!(anchor.key(), "b");

        let after = rows(&[("inserted", 12.0), ("a", 20.0), ("b", 30.0), ("c", 40.0)]);
        // Index 1 is now "a" (starts at 12, +5 = 17), but the keyed anchor
        // resolves to "b" (starts at 32, +5 = 37).
        assert_eq!(ScrollAnchor::new("a", 5.0).resolve(&after), Some(17.0));
        assert_eq!(anchor.resolve(&after), Some(37.0));
        // "b" starts after the 12 px insertion plus row "a"'s 20 px.
        assert_eq!(
            anchor.resolve(&after),
            Some(12.0 + before[0].height() + 5.0)
        );
    }

    /// PIN (REQ-573): a missing anchor key fails closed with `None` rather
    /// than a plausible-looking but wrong offset; offsets stay finite and
    /// malformed rows/heights are sanitized.
    #[test]
    fn pin_anchor_resolve_fails_closed_and_is_finite_safe() {
        let after = rows(&[("a", 20.0), ("b", 30.0)]);
        assert_eq!(ScrollAnchor::new("gone", 5.0).resolve(&after), None);
        assert_eq!(ScrollAnchor::new("b", 5.0).resolve(&[]), None);

        // Malformed heights cannot poison the summed prefix.
        let malformed = vec![
            AnchorRow::new("a", f64::NAN),
            AnchorRow::new("b", -10.0),
            AnchorRow::new("c", 15.0),
            AnchorRow::new("d", 7.0),
        ];
        assert_eq!(malformed[0].height(), 0.0);
        assert_eq!(malformed[1].height(), 0.0);
        // Prefix before "d" is 0 + 0 + 15; the row's own height is excluded.
        assert_eq!(ScrollAnchor::new("d", 3.0).resolve(&malformed), Some(18.0));
        assert_eq!(ScrollAnchor::new("c", 3.0).resolve(&malformed), Some(3.0));

        // Non-finite captured offsets normalize to 0.
        assert_eq!(ScrollAnchor::new("a", f64::INFINITY).offset(), 0.0);

        let blink = CaretBlink::DEFAULT;
        assert_eq!(blink.next_transition_ms(0), Some(530));
        assert_eq!(blink.next_transition_ms(100), Some(430));
        assert_eq!(blink.next_transition_ms(530), Some(530));
        assert_eq!(blink.next_transition_ms(700), Some(360));
        assert_eq!(CaretBlink::new(0, 0.5).next_transition_ms(100), None);
        assert_eq!(CaretBlink::new(1, 0.5).next_transition_ms(0), None);
        assert_eq!(CaretBlink::new(100, 1e-6).next_transition_ms(0), Some(1));
        assert_eq!(CaretBlink::new(100, 1.0 - 1e-6).next_transition_ms(0), None);
        let frac = CaretBlink::new(1001, 0.25);
        assert!(frac.visible_at(250));
        assert!(!frac.visible_at(251));
        assert_eq!(frac.next_transition_ms(0), Some(251));
        assert_eq!(frac.next_transition_ms(250), Some(1));
        assert_eq!(frac.next_transition_ms(251), Some(750));
        assert_eq!(CaretBlink::new(1000, 1.0).next_transition_ms(100), None);
        assert_eq!(CaretBlink::new(1000, 0.0).next_transition_ms(100), None);
    }
}
