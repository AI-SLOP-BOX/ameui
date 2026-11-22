//! REQ-519: GoodNotes-style handwritten vector + infinite zoom canvas.
//!
//! This is the pure, headless model behind continuous pen/stroke input, an
//! infinite zoom/pan transform, multi-page virtualization and cross-page
//! undo/redo. It is deliberately free of winit / Vello / `View` / `.ame` wiring:
//! a host feeds pointer samples and zoom gestures into the APIs here and uses
//! the observable [`CanvasFingerprint`] to prove that no stroke was lost,
//! duplicated or moved by a UI operation.
//!
//! Design invariants (all pinned by `tests/measurement/req519_ink_e2e.rs`):
//!
//! * A [`StrokeId`] is assigned once, at `begin_stroke`, is never reused (not
//!   even after undo/redo), and a committed stroke stays on the page it was
//!   started on.
//! * Stroke world coordinates are immutable after input. Zoom/pan/page switch
//!   only change *views* of the document, so the fingerprint is invariant
//!   across them — that is the formal "no layout breakage" guarantee.
//! * Page virtualization is a resident *window* around the current page;
//!   pages outside it stay persisted with all their strokes intact.
//! * Undo/redo move whole strokes between the live document and the history
//!   stacks in exact reverse commit order, restoring the original id, index,
//!   geometry and brush on redo.
//!
//! HONEST SCOPE / RESIDUAL: there is no real pointer-event plumbing, no vector
//! rasterizer, no `ZoomLOD` paint integration and no GPU/VRAM accounting here.
//! `ZoomLOD` itself already exists (`widgets::zoom_lod`); this module supplies
//! the document model a host would drive it from. Coalescing is limited to
//! dropping samples identical to the previous one (OS coalesced-input APIs are
//! a host concern). The module performs no I/O, spawns no threads and reads no
//! clock.

use std::ops::Range;

/// Default lower zoom bound (host-supplied bounds are clamped into this range
/// via the constructor's validation, not silently ignored).
pub const DEFAULT_MIN_SCALE: f64 = 0.05;
/// Default upper zoom bound.
pub const DEFAULT_MAX_SCALE: f64 = 64.0;
/// Default number of neighbouring pages kept resident on each side.
pub const DEFAULT_RESIDENT_RADIUS: usize = 1;

/// Stable identity of a notebook page. Assigned at construction, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageId(u64);

impl PageId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Stable identity of a stroke. Assigned when input begins, never reused —
/// undoing a stroke does not free its id for a later stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrokeId(u64);

impl StrokeId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A finite 2-D point in *world* (document) coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Origin of the document's world space.
    pub fn origin() -> Self {
        Self::new(0.0, 0.0)
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Raw bits, used by fingerprints so any numeric mutation is detectable.
    fn bits(self) -> (u64, u64) {
        (self.x.to_bits(), self.y.to_bits())
    }
}

/// One committed handwritten stroke: an ordered polyline in world coordinates
/// plus its brush. Points are never transformed in place.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    id: StrokeId,
    page: PageId,
    points: Vec<Point>,
    color: u32,
    width: f64,
}

impl Stroke {
    pub fn id(&self) -> StrokeId {
        self.id
    }

    pub fn page(&self) -> PageId {
        self.page
    }

    /// World-space samples in input order (at least one).
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    pub fn color(&self) -> u32 {
        self.color
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    /// Exact, comparable view of the stroke's immutable data.
    pub fn fingerprint(&self) -> StrokeFingerprint {
        StrokeFingerprint {
            id: self.id.get(),
            page: self.page.get(),
            points: self.points.iter().map(|point| point.bits()).collect(),
            color: self.color,
            width_bits: self.width.to_bits(),
        }
    }
}

/// Exact identity + geometry of one stroke. Raw bits make equality strict:
/// a duplicated, missing or numerically altered sample fails a pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrokeFingerprint {
    pub id: u64,
    pub page: u64,
    pub points: Vec<(u64, u64)>,
    pub color: u32,
    pub width_bits: u64,
}

/// Whole-document fingerprint: pages in index order, strokes in commit order.
/// Two canvases with equal fingerprints have identical stroke sets, ids,
/// ordering, geometry and brushes — the "no duplicated/missing stroke and no
/// layout breakage" contract in one comparable value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CanvasFingerprint {
    pub strokes: Vec<StrokeFingerprint>,
}

impl CanvasFingerprint {
    pub fn len(&self) -> usize {
        self.strokes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    /// Count of fingerprints belonging to `page`.
    pub fn count_on(&self, page: PageId) -> usize {
        self.strokes.iter().filter(|s| s.page == page.get()).count()
    }

    /// Sorted id list — handy for pinning "no id reused / no duplicate id".
    pub fn ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.strokes.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids
    }
}

#[derive(Debug, Clone)]
struct Page {
    id: PageId,
    strokes: Vec<Stroke>,
}

/// Infinite-canvas 2-D transform: `screen = world * scale + translation`.
/// Both directions stay finite-safe and are exact inverses up to float rounding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomTransform {
    scale: f64,
    tx: f64,
    ty: f64,
}

impl ZoomTransform {
    /// Identity transform: world and screen coordinates coincide.
    pub fn identity() -> Self {
        Self {
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Validated construction. Returns `None` for a non-finite or non-positive
    /// scale or a non-finite translation.
    pub fn new(scale: f64, tx: f64, ty: f64) -> Option<Self> {
        if !scale.is_finite() || scale <= 0.0 || !tx.is_finite() || !ty.is_finite() {
            return None;
        }
        Some(Self { scale, tx, ty })
    }

    pub fn scale(self) -> f64 {
        self.scale
    }

    pub fn translation(self) -> (f64, f64) {
        (self.tx, self.ty)
    }

    pub fn is_finite(self) -> bool {
        self.scale.is_finite() && self.tx.is_finite() && self.ty.is_finite()
    }

    pub fn world_to_screen(self, point: Point) -> Point {
        Point::new(point.x * self.scale + self.tx, point.y * self.scale + self.ty)
    }

    pub fn screen_to_world(self, point: Point) -> Point {
        Point::new((point.x - self.tx) / self.scale, (point.y - self.ty) / self.scale)
    }

    /// Zoom so `anchor` (a screen point, e.g. the cursor or pinch centre) keeps
    /// the world point currently under it pinned in place. Invalid input or a
    /// scale outside `[min, max]` leaves the transform untouched and returns
    /// `false`; an out-of-range finite target is clamped and returns `true`.
    pub fn zoom_at(&mut self, anchor: Point, target_scale: f64, min: f64, max: f64) -> bool {
        if !anchor.is_finite() || !target_scale.is_finite() || !(min > 0.0) || !(max >= min) {
            return false;
        }
        let clamped = target_scale.clamp(min, max);
        if clamped == self.scale {
            return true;
        }
        let world = self.screen_to_world(anchor);
        let candidate = Self {
            scale: clamped,
            tx: anchor.x - world.x * clamped,
            ty: anchor.y - world.y * clamped,
        };
        if !candidate.is_finite() {
            return false;
        }
        *self = candidate;
        true
    }

    /// Translate the view by `(dx, dy)` screen pixels; rejects non-finite input
    /// or a result that overflows, leaving the transform untouched.
    pub fn pan(&mut self, dx: f64, dy: f64) -> bool {
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        let candidate = Self {
            scale: self.scale,
            tx: self.tx + dx,
            ty: self.ty + dy,
        };
        if !candidate.is_finite() {
            return false;
        }
        *self = candidate;
        true
    }
}

/// Cumulative counters exposed so a pin can prove that high-frequency input
/// really happened (and that duplicate/invalid samples were rejected rather
/// than silently corrupting a stroke).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InkStats {
    pub strokes_committed: u64,
    pub strokes_undone: u64,
    pub strokes_redone: u64,
    pub samples_appended: u64,
    pub duplicate_samples_skipped: u64,
    pub invalid_samples_skipped: u64,
    pub strokes_cancelled: u64,
    pub zoom_changes: u64,
    pub pan_changes: u64,
    pub page_switches: u64,
}

/// One reversible commit. Stores the original page, insertion index and the
/// whole stroke so redo restores ordering and identity exactly.
#[derive(Debug, Clone)]
struct InkOp {
    page: PageId,
    index: usize,
    stroke: Stroke,
}

#[derive(Debug, Clone)]
struct ActiveStroke {
    id: StrokeId,
    page: PageId,
    points: Vec<Point>,
    color: u32,
    width: f64,
}

/// The headless ink document. See the module docs for its invariants.
#[derive(Debug)]
pub struct InkCanvas {
    pages: Vec<Page>,
    current: usize,
    transform: ZoomTransform,
    min_scale: f64,
    max_scale: f64,
    resident_radius: usize,
    next_stroke_id: u64,
    active: Option<ActiveStroke>,
    undo_stack: Vec<InkOp>,
    redo_stack: Vec<InkOp>,
    stats: InkStats,
    brush_color: u32,
    brush_width: f64,
}

impl InkCanvas {
    /// Create `page_count` pages (at least one) with the default zoom bounds,
    /// resident radius and brush.
    pub fn new(page_count: usize) -> Self {
        Self::with_bounds(page_count, DEFAULT_MIN_SCALE, DEFAULT_MAX_SCALE)
    }

    /// Like [`Self::new`] with explicit finite zoom bounds `min <= max`.
    /// Invalid bounds fall back to the defaults rather than producing an
    /// unusable canvas.
    pub fn with_bounds(page_count: usize, min: f64, max: f64) -> Self {
        let (min_scale, max_scale) = if min.is_finite()
            && max.is_finite()
            && min > 0.0
            && max >= min
        {
            (min, max)
        } else {
            (DEFAULT_MIN_SCALE, DEFAULT_MAX_SCALE)
        };
        let count = page_count.max(1);
        Self {
            pages: (0..count)
                .map(|index| Page {
                    id: PageId(index as u64),
                    strokes: Vec::new(),
                })
                .collect(),
            current: 0,
            transform: ZoomTransform::identity(),
            min_scale,
            max_scale,
            resident_radius: DEFAULT_RESIDENT_RADIUS,
            next_stroke_id: 1,
            active: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            stats: InkStats::default(),
            brush_color: 0xFF00_0000,
            brush_width: 2.0,
        }
    }

    /// Number of pages in the notebook (never changes).
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Page at `index`, or `None` when out of range.
    pub fn page_at(&self, index: usize) -> Option<PageId> {
        self.pages.get(index).map(|page| page.id)
    }

    pub fn page_index(&self, page: PageId) -> Option<usize> {
        self.pages.iter().position(|candidate| candidate.id == page)
    }

    /// Currently active page.
    pub fn current_page(&self) -> PageId {
        self.pages[self.current].id
    }

    /// Switch the active page. Returns `false` for an unknown page; switching
    /// to the already-active page is a successful no-op.
    pub fn set_current_page(&mut self, page: PageId) -> bool {
        let Some(index) = self.page_index(page) else {
            return false;
        };
        if index == self.current {
            return true;
        }
        self.current = index;
        self.stats.page_switches = self.stats.page_switches.saturating_add(1);
        true
    }

    /// Set the brush used by subsequent strokes. Non-finite or non-positive
    /// widths are rejected (brush stays unchanged).
    pub fn set_brush(&mut self, color: u32, width: f64) -> bool {
        if !width.is_finite() || width <= 0.0 {
            return false;
        }
        self.brush_color = color;
        self.brush_width = width;
        true
    }

    pub fn brush(&self) -> (u32, f64) {
        (self.brush_color, self.brush_width)
    }

    /// Begin a continuous stroke on the current page at `point`, assigning its
    /// stable id. Returns `None` if a stroke is already in progress or the
    /// point is non-finite (no id is consumed in either case).
    pub fn begin_stroke(&mut self, point: Point) -> Option<StrokeId> {
        if self.active.is_some() || !point.is_finite() {
            return None;
        }
        let id = StrokeId(self.next_stroke_id);
        self.next_stroke_id = self.next_stroke_id.saturating_add(1);
        self.active = Some(ActiveStroke {
            id,
            page: self.current_page(),
            points: vec![point],
            color: self.brush_color,
            width: self.brush_width,
        });
        Some(id)
    }

    /// Append one sample to the in-progress stroke. Samples identical to the
    /// previous one are coalesced (not appended); non-finite samples are
    /// rejected. Returns `true` only when a new sample was stored.
    pub fn extend_stroke(&mut self, point: Point) -> bool {
        if !point.is_finite() {
            self.stats.invalid_samples_skipped = self.stats.invalid_samples_skipped.saturating_add(1);
            return false;
        }
        let Some(active) = self.active.as_mut() else {
            return false;
        };
        if active.points.last() == Some(&point) {
            self.stats.duplicate_samples_skipped =
                self.stats.duplicate_samples_skipped.saturating_add(1);
            return false;
        }
        active.points.push(point);
        self.stats.samples_appended = self.stats.samples_appended.saturating_add(1);
        true
    }

    /// Commit the in-progress stroke to its page (which may no longer be the
    /// current page) and make it undoable. Returns its id, or `None` if no
    /// stroke is in progress. Committing clears the redo stack.
    pub fn commit_stroke(&mut self) -> Option<StrokeId> {
        let active = self.active.take()?;
        let index = self.stroke_count(active.page);
        let stroke = Stroke {
            id: active.id,
            page: active.page,
            points: active.points,
            color: active.color,
            width: active.width,
        };
        let id = stroke.id();
        let Some(page_index) = self.page_index(stroke.page()) else {
            return None;
        };
        self.pages[page_index].strokes.push(stroke.clone());
        self.undo_stack.push(InkOp {
            page: stroke.page(),
            index,
            stroke,
        });
        self.redo_stack.clear();
        self.stats.strokes_committed = self.stats.strokes_committed.saturating_add(1);
        Some(id)
    }

    /// Discard the in-progress stroke. Its id is still consumed and never
    /// reused; returns `true` when a stroke was actually cancelled.
    pub fn cancel_stroke(&mut self) -> bool {
        if self.active.take().is_none() {
            return false;
        }
        self.stats.strokes_cancelled = self.stats.strokes_cancelled.saturating_add(1);
        true
    }

    /// Id of the in-progress stroke, if any.
    pub fn active_stroke_id(&self) -> Option<StrokeId> {
        self.active.as_ref().map(|active| active.id)
    }

    pub fn has_active_stroke(&self) -> bool {
        self.active.is_some()
    }

    /// Undo the last committed stroke, wherever it lives. Returns `false` when
    /// there is nothing to undo or a stroke is in progress (callers should
    /// commit or cancel first).
    pub fn undo(&mut self) -> bool {
        if self.active.is_some() {
            return false;
        }
        let Some(op) = self.undo_stack.last().cloned() else {
            return false;
        };
        let Some(index) = self.page_index(op.page) else {
            return false;
        };
        let Some(position) = self.pages[index]
            .strokes
            .iter()
            .position(|stroke| stroke.id() == op.stroke.id())
        else {
            return false;
        };
        let removed = self.pages[index].strokes.remove(position);
        self.undo_stack.pop();
        self.redo_stack.push(InkOp {
            page: op.page,
            index: op.index,
            stroke: removed,
        });
        self.stats.strokes_undone = self.stats.strokes_undone.saturating_add(1);
        true
    }

    /// Redo the most recently undone stroke, restoring its original page,
    /// insertion index, id and geometry.
    pub fn redo(&mut self) -> bool {
        if self.active.is_some() {
            return false;
        }
        let Some(op) = self.redo_stack.last().cloned() else {
            return false;
        };
        let Some(page_index) = self.page_index(op.page) else {
            return false;
        };
        if self.pages[page_index]
            .strokes
            .iter()
            .any(|stroke| stroke.id() == op.stroke.id())
        {
            return false;
        }
        let insert_at = op.index.min(self.pages[page_index].strokes.len());
        self.pages[page_index]
            .strokes
            .insert(insert_at, op.stroke.clone());
        self.redo_stack.pop();
        self.undo_stack.push(op);
        self.stats.strokes_redone = self.stats.strokes_redone.saturating_add(1);
        true
    }

    pub fn can_undo(&self) -> bool {
        self.active.is_none() && !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.active.is_none() && !self.redo_stack.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Committed strokes on `page`, or `0` for an unknown page.
    pub fn stroke_count(&self, page: PageId) -> usize {
        self.page_index(page)
            .map(|index| self.pages[index].strokes.len())
            .unwrap_or(0)
    }

    pub fn total_stroke_count(&self) -> usize {
        self.pages.iter().map(|page| page.strokes.len()).sum()
    }

    /// Committed strokes on `page` in draw order.
    pub fn strokes(&self, page: PageId) -> &[Stroke] {
        let index = self
            .page_index(page)
            .expect("known page requested from strokes()");
        &self.pages[index].strokes
    }

    pub fn stroke_ids(&self, page: PageId) -> Vec<StrokeId> {
        self.strokes(page).iter().map(Stroke::id).collect()
    }

    /// Current zoom transform.
    pub fn transform(&self) -> ZoomTransform {
        self.transform
    }

    pub fn scale(&self) -> f64 {
        self.transform.scale()
    }

    pub fn translation(&self) -> (f64, f64) {
        self.transform.translation()
    }

    pub fn scale_bounds(&self) -> (f64, f64) {
        (self.min_scale, self.max_scale)
    }

    /// Anchor-preserving zoom. Updates the transform and the zoom counter only
    /// on a real change; never touches stroke geometry.
    pub fn zoom_at(&mut self, anchor: Point, target_scale: f64) -> bool {
        if self.transform
            .zoom_at(anchor, target_scale, self.min_scale, self.max_scale)
        {
            self.stats.zoom_changes = self.stats.zoom_changes.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Screen-space pan. Updates the transform and the pan counter only when a
    /// real translation happened.
    pub fn pan(&mut self, dx: f64, dy: f64) -> bool {
        if (dx == 0.0 && dy == 0.0) || !self.transform.pan(dx, dy) {
            return false;
        }
        self.stats.pan_changes = self.stats.pan_changes.saturating_add(1);
        true
    }

    pub fn world_to_screen(&self, point: Point) -> Point {
        self.transform.world_to_screen(point)
    }

    pub fn screen_to_world(&self, point: Point) -> Point {
        self.transform.screen_to_world(point)
    }

    /// Half-width of the resident page window.
    pub fn resident_radius(&self) -> usize {
        self.resident_radius
    }

    /// Set the virtualization window radius (clamped to the page count).
    pub fn set_resident_radius(&mut self, radius: usize) {
        self.resident_radius = radius.min(self.page_count().saturating_sub(1));
    }

    /// Index range of resident pages around the current one. Pages outside it
    /// are still persisted in full — virtualization hides views, not data.
    pub fn resident_range(&self) -> Range<usize> {
        let start = self.current.saturating_sub(self.resident_radius);
        let end = (self.current + self.resident_radius + 1).min(self.pages.len());
        start..end
    }

    pub fn resident_pages(&self) -> Vec<PageId> {
        self.resident_range()
            .map(|index| self.pages[index].id)
            .collect()
    }

    pub fn is_resident(&self, page: PageId) -> bool {
        self.page_index(page)
            .is_some_and(|index| self.resident_range().contains(&index))
    }

    /// Committed strokes on resident pages only — a host's "what could be
    /// painted right now" estimate.
    pub fn resident_stroke_count(&self) -> usize {
        self.resident_range()
            .map(|index| self.pages[index].strokes.len())
            .sum()
    }

    /// Exact whole-document snapshot for E2E pins.
    pub fn fingerprint(&self) -> CanvasFingerprint {
        CanvasFingerprint {
            strokes: self
                .pages
                .iter()
                .flat_map(|page| page.strokes.iter().map(Stroke::fingerprint))
                .collect(),
        }
    }

    pub fn stats(&self) -> InkStats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stroke committed on a non-current page is still undoable there.
    #[test]
    fn undo_targets_the_committed_page_not_the_current_page() {
        let mut canvas = InkCanvas::new(2);
        let second = canvas.page_at(1).unwrap();
        canvas.set_current_page(second);
        canvas.begin_stroke(Point::new(5.0, 6.0));
        canvas.extend_stroke(Point::new(7.0, 8.0));
        canvas.commit_stroke();
        let first = canvas.page_at(0).unwrap();
        canvas.set_current_page(first);

        assert_eq!(canvas.stroke_count(second), 1);
        assert!(canvas.undo());
        assert_eq!(canvas.stroke_count(second), 0);
        assert!(canvas.redo());
        assert_eq!(canvas.stroke_count(second), 1);
        assert_eq!(canvas.current_page(), first, "undo/redo do not switch pages");
    }

    /// Duplicate and non-finite samples are rejected without corrupting the
    /// stroke, and ids are never reused after a cancel.
    #[test]
    fn input_rejects_bad_samples_and_never_reuses_ids() {
        let mut canvas = InkCanvas::new(1);
        let first = canvas.begin_stroke(Point::origin()).unwrap();
        assert!(canvas.extend_stroke(Point::new(1.0, 0.0)));
        assert!(!canvas.extend_stroke(Point::new(1.0, 0.0)), "duplicate coalesced");
        assert!(!canvas.extend_stroke(Point::new(f64::NAN, 0.0)));
        canvas.commit_stroke();
        let cancelled = canvas.begin_stroke(Point::new(1.0, 1.0)).unwrap();
        assert!(canvas.cancel_stroke());
        let next = canvas.begin_stroke(Point::new(2.0, 2.0)).unwrap();
        canvas.commit_stroke();

        assert!(first < cancelled && cancelled < next);
        assert_eq!(canvas.strokes(canvas.current_page())[0].point_count(), 2);
        let stats = canvas.stats();
        assert_eq!(stats.duplicate_samples_skipped, 1);
        assert_eq!(stats.invalid_samples_skipped, 1);
        assert_eq!(stats.strokes_cancelled, 1);
    }

    /// Zoom is anchored and bounded; screen<->world round-trips to float
    /// precision without ever mutating the document.
    #[test]
    fn zoom_is_anchored_bounded_and_finite_safe() {
        let mut canvas = InkCanvas::new(1);
        let anchor = Point::new(320.0, 180.0);
        let world = canvas.screen_to_world(anchor);
        assert!(canvas.zoom_at(anchor, 4.0));
        let pinned = canvas.screen_to_world(anchor);
        assert!((pinned.x - world.x).abs() < 1e-9);
        assert!((pinned.y - world.y).abs() < 1e-9);
        assert_eq!(canvas.scale(), 4.0);
        assert!(canvas.zoom_at(anchor, 1e12));
        assert_eq!(canvas.scale(), canvas.scale_bounds().1, "clamped to max");
        assert!(!canvas.zoom_at(Point::new(f64::NAN, 0.0), 2.0));
        assert_eq!(canvas.scale(), canvas.scale_bounds().1, "invalid is a no-op");

        let point = Point::new(12.5, -7.25);
        let round = canvas.screen_to_world(canvas.world_to_screen(point));
        assert!((round.x - point.x).abs() < 1e-9);
        assert!((round.y - point.y).abs() < 1e-9);
    }

    /// The resident window follows the page but every page keeps its strokes.
    #[test]
    fn virtualization_moves_the_window_but_keeps_all_strokes() {
        let mut canvas = InkCanvas::new(5);
        let pages: Vec<_> = (0..5).map(|i| canvas.page_at(i).unwrap()).collect();
        for page in &pages {
            canvas.set_current_page(*page);
            canvas.begin_stroke(Point::new(1.0, 1.0));
            canvas.commit_stroke();
        }
        let baseline = canvas.fingerprint();
        canvas.set_current_page(pages[4]);
        assert_eq!(canvas.resident_pages(), vec![pages[3], pages[4]]);
        assert_eq!(canvas.resident_stroke_count(), 2);
        assert_eq!(canvas.total_stroke_count(), 5);
        assert_eq!(canvas.fingerprint(), baseline);
    }
}
