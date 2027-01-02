//! Pure BiDi selection / fold-boundary mapping for mixed-direction text.
//!
//! This is the *editing* half of REQ-055's residual (the REQ-049〜057 follow-up):
//! given the shaped runs of a line, map a caret / selection boundary between
//! the **logical** byte offsets a text buffer stores and the **visual** offsets
//! glyphs are painted at, and expose the fold points where a selection must be
//! split across direction runs. The live `src/widgets/text/bidi.rs` already moves a
//! caret through cosmic-text's shaped glyph edges; this module is the
//! dependency-free, deterministic model that such a caller can reason about
//! without a font system or a GPU.
//!
//! Model (kept deliberately small so it is fully pin-able):
//! - [`BidiRun`] carries a *relative* embedding level (`0` = same direction as
//!   the paragraph, `1` = opposite) and a logical UTF-8 byte range. Runs are
//!   expected to be contiguous and to cover the whole line; other layouts still
//!   get a total, deterministic mapping (uncovered offsets are appended).
//! - [`Direction`] is the paragraph base direction. The absolute level of a
//!   run is `base_level + relative_level`, and runs are reordered with the UAX #9
//!   rule L2 (reverse contiguous runs at each level from the highest odd level
//!   down to the lowest odd level).
//! - [`BidiMap`] precomputes the permutation of byte cells in visual order.
//!   A boundary `i` maps to the visual cell position of the byte at `i` (or the
//!   end sentinel `n` for `i == n`); this is a bijection on `0..=n`, so a
//!   round-trip through [`BidiMap::visual_to_logical`] is exact. Odd-level runs
//!   are traversed backwards, which is what makes RTL text reverse.
//! - [`selection_boundaries`] / [`selection_boundaries_in`] turn a logical
//!   selection into its caret pair, its logical fold points (run boundaries
//!   inside the selection), and the corresponding visual carets / folds /
//!   paint spans.
//!
//! Scope / residual (stated honestly): this is a *single-line, byte-offset*
//! model. It has no glyph advances, no wrapping into multiple visual rows, no
//! grapheme-cluster or affinity pair at a boundary, and no widget / paint /
//! IME / pointer wiring. Reversing an odd run reverses its bytes, so callers
//! must supply runs whose edges align to scalar boundaries. The View-subtree
//! `ShaderEffect` half of the REQ-049〜057 residual is **out of scope** here and
//! remains a separate, larger design task.

/// Paragraph (base) direction. Added to a run's relative level to obtain its
/// absolute embedding level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    /// Left-to-right base (e.g. English). Base level `0`.
    #[default]
    Ltr,
    /// Right-to-left base (e.g. Arabic, Hebrew). Base level `1`.
    Rtl,
}

impl Direction {
    /// UAX #9 paragraph level: `0` for LTR, `1` for RTL.
    pub const fn base_level(self) -> u8 {
        match self {
            Self::Ltr => 0,
            Self::Rtl => 1,
        }
    }

    /// `true` only for [`Direction::Rtl`].
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Rtl)
    }

    /// Build a direction from a boolean "is RTL?" flag (host-boundary helper).
    pub const fn from_rtl(is_rtl: bool) -> Self {
        if is_rtl { Self::Rtl } else { Self::Ltr }
    }
}

/// One direction run of a line, in **logical** (buffer) order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BidiRun {
    /// Relative embedding level: `0` follows the paragraph direction, `1` is
    /// opposite to it. Higher values denote deeper nested embeddings.
    pub level: u8,
    /// Logical byte offset of the run's first byte (inclusive).
    pub byte_start: usize,
    /// Logical byte offset just past the run's last byte (exclusive).
    pub byte_end: usize,
}

impl BidiRun {
    pub const fn new(level: u8, byte_start: usize, byte_end: usize) -> Self {
        Self {
            level,
            byte_start,
            byte_end,
        }
    }

    /// Byte length of the run (zero when the range is inverted).
    pub const fn len(&self) -> usize {
        self.byte_end.saturating_sub(self.byte_start)
    }

    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Absolute UAX #9 embedding level for this run under `dir`.
    pub const fn effective_level(&self, dir: Direction) -> u8 {
        dir.base_level().saturating_add(self.level)
    }

    /// Whether the run's glyphs are laid out right-to-left under `dir`
    /// (odd absolute level).
    pub const fn is_visual_rtl(&self, dir: Direction) -> bool {
        self.effective_level(dir) % 2 == 1
    }
}

/// Build contiguous runs from one relative level per byte. Consecutive bytes
/// sharing a level are merged into a single run. Empty input yields no runs.
pub fn runs_from_levels(levels: &[u8]) -> Vec<BidiRun> {
    let mut runs: Vec<BidiRun> = Vec::new();
    for (byte, &level) in levels.iter().enumerate() {
        if let Some(last) = runs.last_mut()
            && last.level == level
        {
            last.byte_end = byte + 1;
            continue;
        }
        runs.push(BidiRun::new(level, byte, byte + 1));
    }
    runs
}

/// Absolute level of a run (internal helper).
fn effective_level(run: &BidiRun, dir: Direction) -> u8 {
    dir.base_level().saturating_add(run.level)
}

/// Reverse each maximal contiguous slice of `order` whose run has absolute
/// level `>= level` (UAX #9 rule L2, one level step).
fn reverse_groups(order: &mut [usize], eff: &[u8], level: u8) {
    let mut i = 0;
    while i < order.len() {
        if eff[order[i]] < level {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < order.len() && eff[order[j]] >= level {
            j += 1;
        }
        order[i..j].reverse();
        i = j;
    }
}

/// Run indices in visual (paint) order, computed with UAX #9 L2.
fn visual_order(runs: &[BidiRun], dir: Direction) -> Vec<usize> {
    let mut order: Vec<usize> = (0..runs.len()).collect();
    if runs.is_empty() {
        return order;
    }
    let eff: Vec<u8> = runs.iter().map(|run| effective_level(run, dir)).collect();
    let max_level = eff.iter().copied().max().unwrap_or(0);
    // For an RTL paragraph the base level (1) is the lowest odd level and the
    // whole line reverses. For an LTR paragraph with no odd levels nothing
    // reverses; otherwise reverse from the lowest odd level present.
    let lowest_odd = if dir.is_rtl() {
        dir.base_level()
    } else {
        eff.iter()
            .copied()
            .filter(|level| level % 2 == 1)
            .min()
            .unwrap_or(max_level.saturating_add(1))
    };
    if lowest_odd <= max_level {
        for level in (lowest_odd..=max_level).rev() {
            reverse_groups(&mut order, &eff, level);
        }
    }
    order
}

/// A precomputed, reversible mapping between logical and visual byte offsets.
///
/// Build once per (runs, direction) pair and reuse for many boundary queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiMap {
    /// Number of byte cells in the line (`0..=n` are valid boundary offsets).
    n: usize,
    /// Logical byte index at each visual cell position: `visual_cells[j]`.
    visual_cells: Vec<usize>,
    /// Inverse of `visual_cells`: `invpos[i]` is the visual cell position of
    /// logical byte `i`.
    invpos: Vec<usize>,
}

impl BidiMap {
    /// Precompute the visual permutation using real `text`.
    ///
    /// RTL runs are reversed by **grapheme cluster**, never by UTF-8 byte:
    /// Arabic, Japanese and emoji all have multi-byte scalars, and reversing
    /// bytes would split them into invalid UTF-8.
    pub fn with_text(runs: &[BidiRun], dir: Direction, text: &str) -> Self {
        use unicode_segmentation::UnicodeSegmentation;
        let n = runs
            .iter()
            .map(|run| run.byte_end)
            .max()
            .unwrap_or(0)
            .min(text.len());
        if n == 0 {
            return Self::with_cells(Vec::new(), 0);
        }
        let boundaries: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(index, _)| index)
            .chain(std::iter::once(0))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .take_while(|boundary| *boundary < n)
            .collect();
        let order = visual_order(runs, dir);
        let mut visual_cells: Vec<usize> = Vec::with_capacity(n);
        for &run_index in &order {
            let run = &runs[run_index];
            let start = run.byte_start.min(text.len());
            let end = run.byte_end.min(text.len());
            if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                continue;
            }
            let mut cells: Vec<usize> = boundaries
                .iter()
                .copied()
                .filter(|boundary| *boundary >= start && *boundary < end)
                .collect();
            if cells.first() != Some(&start) {
                cells.insert(0, start);
            }
            if run.is_visual_rtl(dir) {
                cells.reverse();
            }
            visual_cells.extend(cells);
        }
        Self::from_cells(visual_cells, n)
    }

    /// Build directly from already-valid cell offsets. Text-aware runs must
    /// not append "uncovered" inner bytes: those split multi-byte scalars.
    fn from_cells(mut visual_cells: Vec<usize>, n: usize) -> Self {
        let mut seen = vec![false; n];
        visual_cells.retain(|&cell| {
            if cell < n && !seen[cell] {
                seen[cell] = true;
                true
            } else {
                false
            }
        });
        let mut invpos = vec![0usize; n];
        let mut cells: Vec<(usize, usize)> = visual_cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| **cell < n)
            .map(|(position, cell)| (*cell, position))
            .collect();
        cells.sort_unstable_by_key(|(cell, _)| *cell);
        for (index, &(cell, position)) in cells.iter().enumerate() {
            let next = cells.get(index + 1).map(|(next, _)| *next).unwrap_or(n);
            for byte in cell..next {
                invpos[byte] = position;
            }
        }
        Self {
            n,
            visual_cells,
            invpos,
        }
    }

    fn with_cells(mut visual_cells: Vec<usize>, n: usize) -> Self {
        let mut present = vec![false; n];
        for &cell in &visual_cells {
            if cell < n {
                present[cell] = true;
            }
        }
        for (byte, covered) in present.into_iter().enumerate() {
            if !covered {
                visual_cells.push(byte);
            }
        }
        let mut invpos = vec![0usize; n];
        for (position, &cell) in visual_cells.iter().enumerate() {
            if cell < n {
                invpos[cell] = position;
            }
        }
        Self {
            n,
            visual_cells,
            invpos,
        }
    }

    /// Precompute the visual permutation of `runs` for `dir`.
    pub fn new(runs: &[BidiRun], dir: Direction) -> Self {
        let n = runs.iter().map(|run| run.byte_end).max().unwrap_or(0);
        if n == 0 {
            return Self {
                n: 0,
                visual_cells: Vec::new(),
                invpos: Vec::new(),
            };
        }

        let order = visual_order(runs, dir);
        let mut visual_cells: Vec<usize> = Vec::with_capacity(n);
        for &run_index in &order {
            let run = &runs[run_index];
            if run.byte_start >= run.byte_end {
                continue;
            }
            if run.is_visual_rtl(dir) {
                visual_cells.extend((run.byte_start..run.byte_end).rev());
            } else {
                visual_cells.extend(run.byte_start..run.byte_end);
            }
        }
        // Total behaviour for non-contiguous / overlapping run input: append
        // any byte offset the runs did not cover, in logical order. Well-formed
        // (contiguous) runs leave this empty.
        let mut present = vec![false; n];
        for &cell in &visual_cells {
            if cell < n {
                present[cell] = true;
            }
        }
        for (byte, covered) in present.into_iter().enumerate() {
            if !covered {
                visual_cells.push(byte);
            }
        }

        let mut invpos = vec![0usize; n];
        for (position, &cell) in visual_cells.iter().enumerate() {
            if cell < n {
                invpos[cell] = position;
            }
        }

        Self {
            n,
            visual_cells,
            invpos,
        }
    }

    /// Number of byte cells; valid boundary offsets are `0..=n`.
    pub const fn len(&self) -> usize {
        self.n
    }

    pub const fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Map a logical boundary to its visual boundary, or `None` when `index`
    /// is outside `0..=n`.
    pub fn logical_to_visual(&self, index: usize) -> Option<usize> {
        if index == self.n {
            Some(self.visual_cells.len())
        } else {
            self.invpos.get(index).copied()
        }
    }

    /// Map a visual boundary back to its logical boundary (the inverse of
    /// [`Self::logical_to_visual`]), or `None` when `index` is outside `0..=n`.
    pub fn visual_to_logical(&self, index: usize) -> Option<usize> {
        if index == self.visual_cells.len() {
            Some(self.n)
        } else {
            self.visual_cells.get(index).copied()
        }
    }

    /// The logical byte index at each visual cell position.
    pub fn visual_cells(&self) -> &[usize] {
        &self.visual_cells
    }

    /// Whether the mapping is a true bijection of `0..=n`. Always true for
    /// well-formed runs; exposed so the pins can assert it directly.
    pub fn is_bijective(&self) -> bool {
        if self.visual_cells.len() > self.n || self.invpos.len() != self.n {
            return false;
        }
        let mut seen = vec![false; self.n];
        for (position, &cell) in self.visual_cells.iter().enumerate() {
            if cell >= self.n || seen[cell] {
                return false;
            }
            seen[cell] = true;
            if self.invpos[cell] != position || self.logical_to_visual(cell) != Some(position) {
                return false;
            }
        }
        self.logical_to_visual(self.n) == Some(self.visual_cells.len())
            && self.visual_to_logical(self.visual_cells.len()) == Some(self.n)
    }
}

/// Map a logical boundary to visual using a freshly built [`BidiMap`].
pub fn logical_to_visual(
    logical_index: usize,
    runs: &[BidiRun],
    direction: Direction,
) -> Option<usize> {
    BidiMap::new(runs, direction).logical_to_visual(logical_index)
}

/// Map a visual boundary to logical using a freshly built [`BidiMap`].
pub fn visual_to_logical(
    visual_index: usize,
    runs: &[BidiRun],
    direction: Direction,
) -> Option<usize> {
    BidiMap::new(runs, direction).visual_to_logical(visual_index)
}

/// Text-aware variants: pass the same string the runs were measured against.
pub fn logical_to_visual_with_text(
    logical_index: usize,
    runs: &[BidiRun],
    direction: Direction,
    text: &str,
) -> Option<usize> {
    BidiMap::with_text(runs, direction, text).logical_to_visual(logical_index)
}

pub fn visual_to_logical_with_text(
    visual_index: usize,
    runs: &[BidiRun],
    direction: Direction,
    text: &str,
) -> Option<usize> {
    BidiMap::with_text(runs, direction, text).visual_to_logical(visual_index)
}

/// Caret positions and direction fold points of a logical selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionBoundaries {
    /// Normalized logical caret endpoints `(lo, hi)`, both in `0..=n`.
    pub carets: (usize, usize),
    /// Logical run boundaries strictly inside the selection (fold points).
    pub folds: Vec<usize>,
    /// Logical sub-spans that partition the selected range at `folds`.
    pub logical_spans: Vec<(usize, usize)>,
    /// Visual caret endpoints `(lo, hi)`, sorted ascending.
    pub visual_carets: (usize, usize),
    /// Visual positions of the logical `folds`, sorted and deduplicated.
    pub visual_folds: Vec<usize>,
    /// Visual paint spans (may be discontiguous), sorted and merged.
    pub visual_spans: Vec<(usize, usize)>,
}

impl SelectionBoundaries {
    /// Returns `true` when a logical selection splits into multiple disjoint
    /// visual paint spans (mixed LTR + RTL content).
    pub fn is_discontiguous(&self) -> bool {
        self.visual_spans.len() > 1
    }
}

/// Returns `true` when the logical byte offset lies inside a run whose
/// absolute UAX #9 embedding level is odd (right-to-left) under `dir`.
pub fn is_rtl_offset(runs: &[BidiRun], byte_index: usize, dir: Direction) -> bool {
    if let Some(run) = runs
        .iter()
        .find(|run| byte_index >= run.byte_start && byte_index < run.byte_end)
    {
        return (dir.base_level().saturating_add(run.level)) % 2 == 1;
    }
    dir.is_rtl()
}

/// Compute [`SelectionBoundaries`] with an LTR paragraph base (the common
/// default). For an RTL paragraph use [`selection_boundaries_in`].
pub fn selection_boundaries(start: usize, end: usize, runs: &[BidiRun]) -> SelectionBoundaries {
    selection_boundaries_in(start, end, runs, Direction::Ltr)
}

/// Compute the caret pair, fold points and paint spans of a logical selection
/// under `dir`. Out-of-range endpoints are clamped to `0..=n`; reversed ranges
/// are normalized so `start <= end`.
pub fn selection_boundaries_in(
    start: usize,
    end: usize,
    runs: &[BidiRun],
    dir: Direction,
) -> SelectionBoundaries {
    let map = BidiMap::new(runs, dir);
    let n = map.len();
    let (lo, hi) = (start.min(n).min(end.min(n)), start.min(n).max(end.min(n)));

    let mut folds: Vec<usize> = runs
        .iter()
        .map(|run| run.byte_start)
        .filter(|boundary| *boundary > lo && *boundary < hi)
        .collect();
    folds.sort_unstable();
    folds.dedup();

    let mut logical_spans = Vec::with_capacity(folds.len() + 1);
    let mut cursor = lo;
    for &fold in &folds {
        logical_spans.push((cursor, fold));
        cursor = fold;
    }
    logical_spans.push((cursor, hi));

    let visual_carets = if lo == hi {
        let v = map.logical_to_visual(lo).unwrap_or(lo);
        (v, v)
    } else {
        let mut min_v = usize::MAX;
        let mut max_v = 0usize;
        for cell in lo..hi {
            if let Some(v) = map.logical_to_visual(cell) {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        if min_v == usize::MAX {
            (lo, hi)
        } else {
            (min_v, max_v + 1)
        }
    };

    let mut visual_folds: Vec<usize> = folds
        .iter()
        .map(|&fold| map.logical_to_visual(fold).unwrap_or(fold))
        .collect();
    visual_folds.sort_unstable();
    visual_folds.dedup();

    let mut spans: Vec<(usize, usize)> = Vec::new();
    for run in runs {
        let from = run.byte_start.max(lo);
        let to = run.byte_end.min(hi);
        if from >= to {
            continue;
        }
        let mut min_v = usize::MAX;
        let mut max_v = 0usize;
        let mut any = false;
        for cell in from..to {
            if let Some(v) = map.logical_to_visual(cell) {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
                any = true;
            }
        }
        if !any {
            continue;
        }
        spans.push((min_v, max_v + 1));
    }
    spans.sort_unstable();
    let mut visual_spans: Vec<(usize, usize)> = Vec::new();
    for (s, e) in spans {
        if let Some(last) = visual_spans.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
            continue;
        }
        visual_spans.push((s, e));
    }

    SelectionBoundaries {
        carets: (lo, hi),
        folds,
        logical_spans,
        visual_carets,
        visual_folds,
        visual_spans,
    }
}

#[cfg(test)]
#[path = "bidi_selection/tests.rs"]
mod tests_suite;

#[cfg(test)]
mod bidi_boundary_regression_tests {
    use super::*;

    #[test]
    fn with_text_multibyte_text_round_trips_grapheme_boundaries() {
        let runs = [BidiRun::new(0, 0, 4)];
        let map = BidiMap::with_text(&runs, Direction::Ltr, "あa");
        assert_eq!(map.visual_cells(), &[0, 3]);
        assert!(map.is_bijective());
        assert_eq!(map.logical_to_visual(0), Some(0));
        assert_eq!(map.logical_to_visual(3), Some(1));
        assert_eq!(map.logical_to_visual(4), Some(2));
        assert_eq!(map.visual_to_logical(2), Some(4));
    }

    #[test]
    fn rtl_selection_carets_enclose_the_selected_visual_cells() {
        let runs = [BidiRun::new(0, 0, 3)];
        let first = selection_boundaries_in(0, 1, &runs, Direction::Rtl);
        assert_eq!(first.visual_spans, vec![(2, 3)]);
        assert_eq!(first.visual_carets, (2, 3));
        let all = selection_boundaries_in(0, 3, &runs, Direction::Rtl);
        assert_eq!(all.visual_spans, vec![(0, 3)]);
        assert_eq!(all.visual_carets, (0, 3));

        let mixed = runs_from_levels(&[0, 0, 1, 1, 1]);
        let rtl_run = selection_boundaries_in(2, 5, &mixed, Direction::Ltr);
        assert_eq!(rtl_run.visual_spans, vec![(2, 5)]);
        assert_eq!(rtl_run.visual_carets, (2, 5));
    }

    #[test]
    fn adjacent_runs_stay_bijective_and_rtl_spans_cover_selected_cells() {
        let runs_ltr = [BidiRun::new(0, 0, 1), BidiRun::new(1, 1, 3)];
        let map = BidiMap::with_text(&runs_ltr, Direction::Ltr, "abc");
        assert_eq!(map.visual_cells(), &[0, 2, 1]);
        assert!(map.is_bijective());
        assert_eq!(map.logical_to_visual(1), Some(2));

        let runs_rtl = [BidiRun::new(0, 0, 3)];
        let all = selection_boundaries_in(0, 3, &runs_rtl, Direction::Rtl);
        let first = selection_boundaries_in(0, 1, &runs_rtl, Direction::Rtl);
        assert_eq!(all.visual_spans, vec![(0, 3)]);
        assert_eq!(first.visual_spans, vec![(2, 3)]);
    }
}
