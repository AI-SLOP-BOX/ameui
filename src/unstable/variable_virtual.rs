//! REQ-564 — pure variable-height row virtualization with stable keys.
//!
//! This is the algorithm/policy slice only: a [`HeightCache`] of measured row
//! heights keyed by a caller-supplied *stable key*, a [`visible_rows`] function
//! that walks the rows in order (using a cached measurement where available,
//! an estimate otherwise) to find the rows intersecting the viewport, and an
//! [`anchor_preservation`] helper that keeps the scroll anchor fixed when rows
//! above it are removed.
//!
//! The cache is keyed by row identity, not by index, so a measurement follows
//! its row across insertions/removals that shift indices. [`visible_rows`]
//! returns only the rows that actually intersect `[scroll, scroll + viewport)`
//! and flags exactly those that still need measuring — that is the
//! "measure/paint only the visible range" contract the pins below guard. The
//! effective height of an already-measured row can change where later rows
//! land, so the visible set is recomputed from the top on every call rather
//! than tracked incrementally.
//!
//! Heights and offsets are `f64` logical pixels. Non-finite or non-positive
//! heights sanitize to zero so a single bad measurement cannot poison an
//! offset accumulated over 100k rows. No widget/layout, paint, GPU, scroll
//! view or `.ame` wiring lives here; hosts drive the pure API and feed
//! measurements back into the cache.

use std::collections::HashMap;
use std::hash::Hash;

/// Sanitize a logical-pixel height: finite and positive passes through,
/// anything else (NaN, infinities, negatives, zero) becomes zero.
fn sanitize_height(height: f64) -> f64 {
    if height.is_finite() && height > 0.0 {
        height
    } else {
        0.0
    }
}

/// Sanitize a scroll offset: finite values are clamped to be non-negative,
/// non-finite ones collapse to zero.
fn sanitize_scroll(scroll: f64) -> f64 {
    if scroll.is_finite() {
        scroll.max(0.0)
    } else {
        0.0
    }
}

/// One row descriptor supplied to [`visible_rows`] / [`content_height`]: a
/// stable key and the estimated height to use until a real measurement is
/// cached for that key.
#[derive(Debug, Clone, PartialEq)]
pub struct Row<K> {
    pub key: K,
    pub estimate: f64,
}

impl<K> Row<K> {
    pub fn new(key: K, estimate: f64) -> Self {
        Self { key, estimate }
    }
}

/// A row that intersects the viewport.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleRow<K> {
    /// Absolute index of the row in the ordered data source.
    pub index: usize,
    /// Stable key of the row (cloned from the supplied [`Row`]).
    pub key: K,
    /// Top edge of the row in content coordinates.
    pub offset: f64,
    /// Effective height: the cached measurement if one exists, else the
    /// (sanitized) estimate.
    pub height: f64,
    /// `true` iff no measurement is cached yet, i.e. the host must measure
    /// this row. Only rows returned here are ever measured or painted.
    pub needs_measure: bool,
}

/// Measured heights indexed by stable row key.
///
/// Inserting a measurement under a key means "this row's real height is now
/// known"; the cache never stores estimates, so [`visible_rows`] can use
/// membership as the `needs_measure` signal. Heights are sanitized on insert,
/// so every stored value is finite and non-negative.
#[derive(Debug, Clone)]
pub struct HeightCache<K: Eq + Hash> {
    heights: HashMap<K, f64>,
}

impl<K: Eq + Hash> Default for HeightCache<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash> HeightCache<K> {
    pub fn new() -> Self {
        Self {
            heights: HashMap::new(),
        }
    }

    /// Record a measured height for `key`. Non-finite or negative heights are
    /// stored as zero so a bad measurement cannot corrupt accumulated offsets.
    pub fn insert(&mut self, key: K, height: f64) {
        self.heights.insert(key, sanitize_height(height));
    }

    /// Return the cached measurement for `key`, if any.
    pub fn get(&self, key: &K) -> Option<f64> {
        self.heights.get(key).copied()
    }

    /// Whether `key` has a measurement (i.e. no longer needs measuring).
    pub fn contains_key(&self, key: &K) -> bool {
        self.heights.contains_key(key)
    }

    /// Forget the measurement for `key`, if present.
    pub fn remove(&mut self, key: &K) -> Option<f64> {
        self.heights.remove(key)
    }

    pub fn len(&self) -> usize {
        self.heights.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }

    pub fn clear(&mut self) {
        self.heights.clear();
    }

    /// Effective height plus the `needs_measure` flag for a row. Private so
    /// callers get both values only through [`visible_rows`] /
    /// [`content_height`].
    fn effective(&self, key: &K, estimate: f64) -> (f64, bool) {
        match self.heights.get(key) {
            Some(&height) => (height, false),
            None => (sanitize_height(estimate), true),
        }
    }
}

/// Rows intersecting the viewport `[scroll, scroll + viewport)`.
///
/// Rows are walked in order, accumulating offsets from the effective height of
/// each row (cached measurement or estimate). Only rows whose half-open span
/// overlaps the viewport are returned; each returned row reports its absolute
/// index, stable key, top offset, effective height and whether it still needs
/// measuring. A non-positive/non-finite viewport yields no rows (there is
/// nothing to paint), and scroll offsets are clamped to be non-negative.
pub fn visible_rows<K: Eq + Hash + Clone>(
    scroll: f64,
    viewport: f64,
    estimates: &[Row<K>],
    measured: &HeightCache<K>,
) -> Vec<VisibleRow<K>> {
    let scroll = sanitize_scroll(scroll);
    let viewport = if viewport.is_finite() {
        viewport.max(0.0)
    } else {
        0.0
    };
    if viewport == 0.0 || estimates.is_empty() {
        return Vec::new();
    }
    let viewport_end = scroll + viewport;

    let mut result = Vec::new();
    let mut offset = 0.0_f64;
    for (index, row) in estimates.iter().enumerate() {
        let (height, needs_measure) = measured.effective(&row.key, row.estimate);
        let row_top = offset;
        let row_bottom = offset + height;
        if height > 0.0 && row_bottom > scroll && row_top < viewport_end {
            result.push(VisibleRow {
                index,
                key: row.key.clone(),
                offset: row_top,
                height,
                needs_measure,
            });
        }
        offset = row_bottom;
    }
    result
}

/// Prefix-sum index over row tops. Build once for a list, then update only the
/// tail when a measurement changes. `visible_rows_with_index` starts at a
/// binary search instead of summing all `N` heights every frame, which is what
/// makes 100k-row lists scrollable at 60–120 Hz.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeightIndex {
    /// `tops[i]` is the top edge of row `i`; `tops[n]` is the total height.
    tops: Vec<f64>,
}

impl HeightIndex {
    pub fn build<K: Eq + Hash>(rows: &[Row<K>], measured: &HeightCache<K>) -> Self {
        let mut tops = Vec::with_capacity(rows.len() + 1);
        tops.push(0.0);
        for row in rows {
            tops.push(
                tops.last().copied().unwrap_or(0.0) + measured.effective(&row.key, row.estimate).0,
            );
        }
        Self { tops }
    }

    /// Recompute from `index` onward after a row's height changed.
    pub fn update<K: Eq + Hash>(
        &mut self,
        index: usize,
        rows: &[Row<K>],
        measured: &HeightCache<K>,
    ) -> bool {
        if index >= rows.len() || self.tops.len() != rows.len() + 1 {
            return false;
        }
        for (row_index, row) in rows.iter().enumerate().skip(index) {
            let top = self.tops[row_index];
            self.tops[row_index + 1] = top + measured.effective(&row.key, row.estimate).0;
        }
        true
    }

    pub fn total(&self) -> f64 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    pub fn top_of(&self, index: usize) -> Option<f64> {
        self.tops.get(index).copied()
    }

    /// Rows intersecting `[scroll, scroll + viewport)` in O(log N + visible).
    pub fn visible<K: Eq + Hash + Clone>(
        &self,
        scroll: f64,
        viewport: f64,
        rows: &[Row<K>],
        measured: &HeightCache<K>,
    ) -> Vec<VisibleRow<K>> {
        let scroll = sanitize_scroll(scroll);
        let viewport = if viewport.is_finite() {
            viewport.max(0.0)
        } else {
            0.0
        };
        if viewport == 0.0 || rows.is_empty() || self.tops.len() != rows.len() + 1 {
            return Vec::new();
        }
        let end = scroll + viewport;
        // First row whose bottom is past `scroll`.
        let mut start = self
            .tops
            .partition_point(|top| *top <= scroll)
            .saturating_sub(1);
        let mut result = Vec::new();
        while start < rows.len() {
            let row = &rows[start];
            let top = self.tops[start];
            if top >= end {
                break;
            }
            let (height, needs_measure) = measured.effective(&row.key, row.estimate);
            if height > 0.0 && top + height > scroll {
                result.push(VisibleRow {
                    index: start,
                    key: row.key.clone(),
                    offset: top,
                    height,
                    needs_measure,
                });
            }
            start += 1;
        }
        result
    }
}

/// Total content height using cached measurements where available and
/// estimates otherwise. Useful for the scrollbar extent and as the basis for
/// scroll anchoring decisions made by the host.
pub fn content_height<K: Eq + Hash>(estimates: &[Row<K>], measured: &HeightCache<K>) -> f64 {
    estimates.iter().fold(0.0, |total, row| {
        total + measured.effective(&row.key, row.estimate).0
    })
}

/// Adjust a scroll offset after rows *above the anchor* are removed.
///
/// `old_scroll` is the current offset in content coordinates and
/// `removed_heights` are the (effective) heights of the removed rows. The new
/// offset is reduced by their sum so the content under the top of the viewport
/// stays fixed. The result is clamped at zero: once enough content above the
/// anchor is gone, the list is simply at its top. The caller is responsible for
/// passing only rows that were above the anchor; rows below it must not be
/// included or the anchor would move.
pub fn anchor_preservation(old_scroll: f64, removed_heights: &[f64]) -> f64 {
    let old_scroll = sanitize_scroll(old_scroll);
    let removed: f64 = removed_heights
        .iter()
        .map(|&height| sanitize_height(height))
        .sum();
    (old_scroll - removed).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten uniform 10px rows, keys 0..10.
    fn uniform_rows() -> Vec<Row<u64>> {
        (0..10).map(|key| Row::new(key, 10.0)).collect()
    }

    #[test]
    fn height_cache_sanitizes_and_tracks_stable_keys() {
        let mut cache = HeightCache::new();
        assert!(cache.is_empty());
        cache.insert(7, 42.0);
        cache.insert(8, f64::NAN);
        cache.insert(9, -5.0);
        assert_eq!(cache.get(&7), Some(42.0));
        assert_eq!(cache.get(&8), Some(0.0), "NaN must become zero");
        assert_eq!(cache.get(&9), Some(0.0), "negative must become zero");
        assert_eq!(cache.get(&100), None);
        assert_eq!(cache.len(), 3);
        assert!(cache.contains_key(&7));
        assert_eq!(cache.remove(&7), Some(42.0));
        assert!(!cache.contains_key(&7));
    }

    /// PIN (REQ-564): only rows whose span intersects the viewport are
    /// returned, with correct indices, offsets and a `needs_measure` flag.
    /// A naive "return every row" or "index = row / fixed height" implementation
    /// fails this pin.
    #[test]
    fn visible_rows_returns_only_viewport_intersecting_rows() {
        let rows = uniform_rows();
        let cache = HeightCache::new();
        let visible = visible_rows(25.0, 20.0, &rows, &cache);
        // Viewport [25, 45): rows 2 [20,30), 3 [30,40), 4 [40,50) intersect.
        let indices: Vec<usize> = visible.iter().map(|row| row.index).collect();
        assert_eq!(indices, vec![2, 3, 4]);
        let offsets: Vec<f64> = visible.iter().map(|row| row.offset).collect();
        assert_eq!(offsets, vec![20.0, 30.0, 40.0]);
        assert!(visible.iter().all(|row| row.height == 10.0));
        assert!(visible.iter().all(|row| row.needs_measure));
        // Intersecting rows are neither above nor below the viewport.
        for row in &visible {
            assert!(row.offset + row.height > 25.0, "row above viewport");
            assert!(row.offset < 45.0, "row below viewport");
        }
    }

    /// PIN (REQ-564): measurement is gated by visibility and by the cache.
    /// Recording a measurement for a visible row makes it stop needing
    /// measurement *and* changes the offsets of later rows (pushing them out of
    /// the viewport), so the visible set shrinks. Ignoring cached heights, or
    /// flagging off-screen rows for measurement, fails this pin.
    #[test]
    fn only_visible_rows_are_flagged_for_measurement() {
        let rows = uniform_rows();
        let mut cache = HeightCache::new();

        // Baseline: rows 2,3,4 visible and all need measuring.
        let baseline = visible_rows(25.0, 20.0, &rows, &cache);
        assert_eq!(baseline.len(), 3);
        assert!(baseline.iter().all(|row| row.needs_measure));

        // A measurement for an off-screen row is kept by key but never yields a
        // visible row to measure/paint.
        cache.insert(8, 100.0);
        let with_offscreen = visible_rows(25.0, 20.0, &rows, &cache);
        assert_eq!(with_offscreen.len(), 3);
        assert!(with_offscreen.iter().all(|row| row.needs_measure));
        assert!(with_offscreen.iter().all(|row| row.key != 8));

        // Now measure a *visible* row (key 2) at a taller height. It no longer
        // needs measuring, and row 3 is pushed past the viewport end (45).
        cache.insert(2, 25.0);
        let measured = visible_rows(25.0, 20.0, &rows, &cache);
        assert_eq!(
            measured.len(),
            1,
            "taller row 2 must push row 3 out of view"
        );
        assert_eq!(measured[0].index, 2);
        assert_eq!(measured[0].key, 2);
        assert_eq!(measured[0].offset, 20.0);
        assert_eq!(measured[0].height, 25.0);
        assert!(!measured[0].needs_measure);

        // Forgetting the measurement restores the estimate-driven behaviour.
        cache.remove(&2);
        let restored = visible_rows(25.0, 20.0, &rows, &cache);
        assert_eq!(restored.len(), 3);
        assert!(restored.iter().all(|row| row.needs_measure));
    }

    /// PIN (REQ-564): a cached measurement follows its stable key across index
    /// shifts (rows removed/inserted above it). `content_height` and
    /// `visible_rows` must both key off identity, never position.
    #[test]
    fn measurements_follow_stable_keys_across_index_shifts() {
        let mut cache = HeightCache::new();
        cache.insert(20, 35.0);

        let rows_before = vec![Row::new(10, 10.0), Row::new(20, 10.0), Row::new(30, 10.0)];
        assert_eq!(content_height(&rows_before, &cache), 55.0);

        // Row with key 10 is removed; key 20 shifts from index 1 to index 0 but
        // keeps its measured height of 35.
        let rows_after = vec![Row::new(20, 10.0), Row::new(30, 10.0)];
        assert_eq!(content_height(&rows_after, &cache), 45.0);

        let visible = visible_rows(0.0, 100.0, &rows_after, &cache);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].key, 20);
        assert_eq!(visible[0].height, 35.0);
        assert!(!visible[0].needs_measure);
        assert_eq!(visible[1].key, 30);
        assert_eq!(visible[1].offset, 35.0, "offsets must use cached heights");
        assert!(visible[1].needs_measure);
    }

    /// PIN (REQ-564): scroll anchoring subtracts the total height of rows
    /// removed above the anchor, clamps at zero and ignores invalid heights.
    /// Returning the old scroll unchanged, or adding instead of subtracting,
    /// fails this pin.
    #[test]
    fn anchor_preservation_keeps_content_under_anchor_fixed() {
        assert_eq!(anchor_preservation(200.0, &[30.0, 20.0]), 150.0);
        assert_eq!(anchor_preservation(100.0, &[25.0]), 75.0);
        assert_eq!(
            anchor_preservation(100.0, &[]),
            100.0,
            "no removal is a no-op"
        );
        assert_eq!(
            anchor_preservation(40.0, &[100.0, 50.0]),
            0.0,
            "clamp at top"
        );
        assert_eq!(
            anchor_preservation(100.0, &[f64::NAN, -10.0, f64::INFINITY, 40.0]),
            60.0,
            "invalid heights must be ignored"
        );
        assert_eq!(anchor_preservation(f64::NAN, &[10.0]), 0.0);
    }

    #[test]
    fn degenerate_inputs_yield_empty_or_zero_results() {
        let rows = uniform_rows();
        let cache = HeightCache::new();
        assert!(visible_rows(0.0, 0.0, &rows, &cache).is_empty());
        assert!(visible_rows(0.0, f64::NAN, &rows, &cache).is_empty());
        assert!(visible_rows(0.0, 20.0, &[], &cache).is_empty());
        // A negative scroll is clamped to the top of the content.
        assert_eq!(visible_rows(-50.0, 10.0, &rows, &cache)[0].index, 0);
        assert_eq!(content_height(&[], &cache), 0.0);
    }
}

#[cfg(test)]
mod height_index_tests {
    use super::*;

    #[test]
    fn index_matches_linear_scan_and_updates_only_the_tail() {
        let rows: Vec<Row<String>> = (0..10_000)
            .map(|i| Row::new(format!("row{i}"), 24.0 + (i % 3) as f64))
            .collect();
        let measured = HeightCache::new();
        let index = HeightIndex::build(&rows, &measured);
        let linear = visible_rows(5_000.0, 600.0, &rows, &measured);
        let indexed = index.visible(5_000.0, 600.0, &rows, &measured);
        assert_eq!(indexed.len(), linear.len());
        for (a, b) in indexed.iter().zip(linear.iter()) {
            assert_eq!(a.index, b.index);
            assert!((a.offset - b.offset).abs() < 1e-6);
        }

        let mut measured = measured;
        measured.insert("row2".to_owned(), 60.0);
        let mut index = index;
        assert!(index.update(2, &rows, &measured));
        assert!(index.total() > 10_000.0 * 24.0);
        assert!(!index.visible(5_000.0, 600.0, &rows, &measured).is_empty());
    }

    #[test]
    fn zero_height_rows_are_omitted_from_visible_ranges() {
        let rows = vec![
            Row::new("a", 10.0),
            Row::new("zero_est", 0.0),
            Row::new("nan_est", f64::NAN),
            Row::new("neg_est", -5.0),
            Row::new("zero_cached", 12.0),
            Row::new("b", 10.0),
        ];
        let mut cache = HeightCache::default();
        cache.insert("zero_cached", 0.0);

        let linear = visible_rows(0.0, 20.0, &rows, &cache);
        let index = HeightIndex::build(&rows, &cache);
        let indexed = index.visible(0.0, 20.0, &rows, &cache);

        let linear_keys: Vec<_> = linear.iter().map(|r| r.key).collect();
        let indexed_keys: Vec<_> = indexed.iter().map(|r| r.key).collect();
        assert_eq!(linear_keys, vec!["a", "b"]);
        assert_eq!(indexed_keys, vec!["a", "b"]);
    }
}
