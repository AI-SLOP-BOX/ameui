//! Pure BiDi selection / fold-boundary mapping for mixed-direction text.
//!
//! This is the *editing* half of REQ-055's residual (the REQ-049〜057 follow-up):
//! given the shaped runs of a line, map a caret / selection boundary between
//! the **logical** byte offsets a text buffer stores and the **visual** offsets
//! glyphs are painted at, and expose the fold points where a selection must be
//! split across direction runs. The live `src/widgets/bidi.rs` already moves a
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
        if let Some(last) = runs.last_mut() {
            if last.level == level {
                last.byte_end = byte + 1;
                continue;
            }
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
        let n = runs.iter().map(|run| run.byte_end).max().unwrap_or(0);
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
            if run.byte_start >= run.byte_end {
                continue;
            }
            let mut cells: Vec<usize> = boundaries
                .iter()
                .copied()
                .filter(|boundary| {
                    *boundary >= run.byte_start && *boundary <= run.byte_end.min(text.len())
                })
                .collect();
            if cells.first() != Some(&run.byte_start) {
                cells.insert(0, run.byte_start);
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
    fn from_cells(visual_cells: Vec<usize>, n: usize) -> Self {
        let mut invpos = vec![0usize; n];
        for (position, &cell) in visual_cells.iter().enumerate() {
            if cell < n {
                invpos[cell] = position;
            }
        }
        Self { n, visual_cells, invpos }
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
            Some(self.n)
        } else {
            self.invpos.get(index).copied()
        }
    }

    /// Map a visual boundary back to its logical boundary (the inverse of
    /// [`Self::logical_to_visual`]), or `None` when `index` is outside `0..=n`.
    pub fn visual_to_logical(&self, index: usize) -> Option<usize> {
        if index == self.n {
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
        if self.visual_cells.len() != self.n || self.invpos.len() != self.n {
            return false;
        }
        let mut seen = vec![false; self.n];
        for &cell in &self.visual_cells {
            if cell >= self.n || seen[cell] {
                return false;
            }
            seen[cell] = true;
        }
        seen.iter().all(|covered| *covered)
            && self
                .visual_cells
                .iter()
                .enumerate()
                .all(|(pos, &cell)| self.invpos[cell] == pos)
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

    let vlo = map.logical_to_visual(lo).unwrap_or(lo);
    let vhi = map.logical_to_visual(hi).unwrap_or(hi);
    let visual_carets = (vlo.min(vhi), vlo.max(vhi));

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
        let a = map.logical_to_visual(from).unwrap_or(from);
        let b = map.logical_to_visual(to).unwrap_or(to);
        spans.push((a.min(b), a.max(b)));
    }
    spans.sort_unstable();
    let mut visual_spans: Vec<(usize, usize)> = Vec::new();
    for (s, e) in spans {
        if let Some(last) = visual_spans.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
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
mod tests {
    use super::*;

    /// Reverse a byte range for an odd-level run: build the expected visual
    /// cell order from explicit per-byte levels without using `BidiMap`.
    fn reference_visual_cells(levels: &[u8], dir: Direction) -> Vec<usize> {
        let runs = runs_from_levels(levels);
        let order = visual_order(&runs, dir);
        let mut cells = Vec::new();
        for index in order {
            let run = runs[index];
            let range = run.byte_start..run.byte_end;
            if run.is_visual_rtl(dir) {
                cells.extend(range.rev());
            } else {
                cells.extend(range);
            }
        }
        cells
    }

    #[test]
    fn ltr_only_runs_map_identically_in_both_directions() {
        // Pure LTR relative level 0 under an LTR base is the identity.
        let runs = runs_from_levels(&[0, 0, 0, 0]);
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.visual_cells(), &[0, 1, 2, 3]);
        assert!(map.is_bijective());
        for i in 0..=4 {
            assert_eq!(map.logical_to_visual(i), Some(i));
            assert_eq!(map.visual_to_logical(i), Some(i));
        }

        // A pure-RTL paragraph base treats relative level 0 as RTL (level 1):
        // the whole line reverses, and still round-trips.
        let rtl_base = BidiMap::new(&runs, Direction::Rtl);
        assert_eq!(rtl_base.visual_cells(), &[3, 2, 1, 0]);
        assert!(rtl_base.is_bijective());
    }

    #[test]
    fn rtl_run_is_reversed_in_visual_order_ltr_base() {
        // "abc" + an RTL run "אבג" (levels [0,0,0,1,1,1]).
        let runs = runs_from_levels(&[0, 0, 0, 1, 1, 1]);
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.visual_cells(), &[0, 1, 2, 5, 4, 3]);
        assert!(map.is_bijective());

        // Logical boundary -> visual boundary.
        let expected = [0, 1, 2, 5, 4, 3, 6];
        for (logical, visual) in expected.into_iter().enumerate() {
            assert_eq!(
                logical_to_visual(logical, &runs, Direction::Ltr),
                Some(visual),
                "logical {logical}"
            );
        }
    }

    #[test]
    fn rtl_base_flips_the_whole_line_and_embeds_ltr_forward() {
        // RTL paragraph: a relative-0 run is RTL (level 1), a relative-1 run
        // is an LTR embedding (level 2). L2 reverses at level 2 then at 1.
        let runs = runs_from_levels(&[0, 0, 1, 1, 1]);
        let map = BidiMap::new(&runs, Direction::Rtl);
        assert_eq!(map.visual_cells(), &[2, 3, 4, 1, 0]);
        assert!(map.is_bijective());

        // LTR base on the same relative levels only reverses the RTL run.
        let ltr = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(ltr.visual_cells(), &[0, 1, 4, 3, 2]);
        assert_ne!(ltr, map);
    }

    #[test]
    fn round_trip_holds_for_every_boundary_of_mixed_runs() {
        let level_patterns: [&[u8]; 5] = [
            &[0, 0, 1, 1, 0, 1],
            &[0, 1, 0, 1, 0, 1, 0],
            &[0, 0, 0, 0, 1, 1],
            &[1, 1, 1, 1],
            &[0, 1, 2, 1, 0],
        ];
        for levels in level_patterns {
            for dir in [Direction::Ltr, Direction::Rtl] {
                let runs = runs_from_levels(levels);
                let map = BidiMap::new(&runs, dir);
                assert!(map.is_bijective(), "levels {levels:?} dir {dir:?}");
                assert_eq!(map.visual_cells(), reference_visual_cells(levels, dir));
                let n = map.len();
                for i in 0..=n {
                    let visual = map.logical_to_visual(i).unwrap();
                    assert_eq!(map.visual_to_logical(visual), Some(i), "at {i}");
                    let logical = map.visual_to_logical(i).unwrap();
                    assert_eq!(map.logical_to_visual(logical), Some(i), "at {i}");
                }
            }
        }
    }

    #[test]
    fn empty_out_of_range_and_gapped_runs_are_total() {
        let empty = BidiMap::new(&[], Direction::Ltr);
        assert!(empty.is_empty());
        assert_eq!(empty.logical_to_visual(0), Some(0));
        assert_eq!(empty.visual_to_logical(1), None);
        assert!(empty.is_bijective());

        let runs = [BidiRun::new(0, 0, 2), BidiRun::new(1, 2, 4)];
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.logical_to_visual(5), None);
        assert_eq!(map.visual_to_logical(usize::MAX), None);

        // A gap in the input is appended and the map stays a bijection.
        let gapped = [BidiRun::new(0, 0, 2), BidiRun::new(1, 4, 6)];
        let gapped_map = BidiMap::new(&gapped, Direction::Ltr);
        assert_eq!(gapped_map.len(), 6);
        assert!(gapped_map.is_bijective());
        for i in 0..=6 {
            let v = gapped_map.logical_to_visual(i).unwrap();
            assert_eq!(gapped_map.visual_to_logical(v), Some(i));
        }
    }

    #[test]
    fn selection_boundaries_splits_at_direction_folds() {
        // LTR "abc" | RTL "def" | LTR "ghi", all contiguous.
        let runs = runs_from_levels(&[0, 0, 0, 1, 1, 1, 0, 0, 0]);
        // Select logical [2, 7): crosses both run boundaries at 3 and 6.
        let bounds = selection_boundaries(2, 7, &runs);
        assert_eq!(bounds.carets, (2, 7));
        assert_eq!(bounds.folds, vec![3, 6]);
        assert_eq!(bounds.logical_spans, vec![(2, 3), (3, 6), (6, 7)]);

        // Visual cell order: [0,1,2 | 5,4,3 | 6,7,8].
        // Carets 2 -> 2 and 7 -> 7 (LTR base, identity on the trailing run).
        assert_eq!(bounds.visual_carets, (2, 7));
        assert_eq!(bounds.visual_folds, vec![5, 6]);
        assert!(!bounds.visual_spans.is_empty());
        // Every visual span lies inside the visual caret envelope.
        for &(s, e) in &bounds.visual_spans {
            assert!(s >= bounds.visual_carets.0 && e <= bounds.visual_carets.1);
        }
    }

    #[test]
    fn selection_boundaries_clamps_normalizes_and_handles_empty() {
        let runs = runs_from_levels(&[0, 1, 1, 0]);
        // Reversed and out-of-range endpoints normalize to (0, 4).
        let bounds = selection_boundaries(99, 0, &runs);
        assert_eq!(bounds.carets, (0, 4));
        assert_eq!(bounds.folds, vec![1, 3]);
        assert_eq!(bounds.logical_spans, vec![(0, 1), (1, 3), (3, 4)]);

        // Empty selection: no folds, no spans, carets coincide.
        let empty = selection_boundaries(2, 2, &runs);
        assert_eq!(empty.carets, (2, 2));
        assert!(empty.folds.is_empty());
        assert_eq!(empty.visual_carets.0, empty.visual_carets.1);
        assert!(empty.visual_spans.is_empty());
    }

    #[test]
    fn selection_visual_spans_match_the_underlying_map() {
        let levels = [0, 0, 1, 1, 0, 1, 1];
        let runs = runs_from_levels(&levels);
        for dir in [Direction::Ltr, Direction::Rtl] {
            let map = BidiMap::new(&runs, dir);
            for start in 0..=map.len() {
                for end in start..=map.len() {
                    let bounds = selection_boundaries_in(start, end, &runs, dir);
                    let carets = (
                        map.logical_to_visual(start).unwrap(),
                        map.logical_to_visual(end).unwrap(),
                    );
                    assert_eq!(
                        bounds.visual_carets,
                        (carets.0.min(carets.1), carets.0.max(carets.1)),
                        "start {start} end {end} dir {dir:?}"
                    );
                    // Visual spans are sorted, non-overlapping and in range.
                    let mut previous_end = 0;
                    for &(s, e) in &bounds.visual_spans {
                        assert!(s <= e);
                        assert!(s >= previous_end);
                        assert!(e <= map.len());
                        previous_end = e;
                    }
                }
            }
        }
    }

    #[test]
    fn direction_flag_helpers_round_trip() {
        assert_eq!(Direction::from_rtl(false), Direction::Ltr);
        assert_eq!(Direction::from_rtl(true), Direction::Rtl);
        assert_eq!(Direction::default(), Direction::Ltr);
        assert_eq!(Direction::Ltr.base_level(), 0);
        assert_eq!(Direction::Rtl.base_level(), 1);
        assert!(!Direction::Ltr.is_rtl());
        assert!(Direction::Rtl.is_rtl());

        let run = BidiRun::new(0, 1, 3);
        assert_eq!(run.len(), 2);
        assert!(!run.is_empty());
        assert_eq!(run.effective_level(Direction::Ltr), 0);
        assert_eq!(run.effective_level(Direction::Rtl), 1);
        assert!(!run.is_visual_rtl(Direction::Ltr));
        assert!(run.is_visual_rtl(Direction::Rtl));
        assert!(BidiRun::new(0, 2, 2).is_empty());
    }
}

#[cfg(test)]
mod utf8_bidi_tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn rtl_run_reverses_graphemes_not_bytes() {
        let text = "مرحبا"; // 5 Arabic letters, 10 UTF-8 bytes
        assert_eq!(text.len(), 10);
        let runs = [BidiRun::new(0, 0, text.len())];
        let map = BidiMap::with_text(&runs, Direction::Rtl, text);
        // Every visual cell must be a UTF-8 char boundary, never an inner byte.
        for cell in 0..text.len() {
            if map.visual_cells.contains(&cell) {
                assert!(
                    text.is_char_boundary(cell),
                    "byte {cell} is not a char boundary"
                );
            }
        }
        let first = map.visual_cells.first().copied().expect("non-empty");
        let last = map.visual_cells.last().copied().expect("non-empty");
        assert!(first > 0, "first visual cell must be a later grapheme");
        assert!(
            last < text.len(),
            "last visual cell must be an earlier grapheme"
        );
        assert_eq!(map.visual_cells.len(), text.graphemes(true).count());
    }

    #[test]
    fn mixed_japanese_emoji_and_arabic_stay_valid_utf8() {
        let text = "日本🙂مرحبا";
        let runs = [BidiRun::new(0, 0, text.len())];
        let map = BidiMap::with_text(&runs, Direction::Rtl, text);
        assert_eq!(map.visual_cells.len(), text.graphemes(true).count());
        for &cell in &map.visual_cells {
            assert!(
                text.is_char_boundary(cell),
                "multi-byte scalar split at {cell}"
            );
        }
    }
}
