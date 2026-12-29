//! REQ-519: GoodNotes-style handwritten vector + infinite zoom canvas.
//!
//! This is the pure, headless model behind continuous pen/stroke input, an
//! infinite zoom/pan transform, multi-page virtualization and cross-page
//! undo/redo. It is deliberately free of winit / Vello / `View` / `.ame` wiring:
//! a host feeds pointer samples and zoom gestures into the APIs here and uses
//! the observable [`CanvasFingerprint`] to prove that no stroke was lost,
//! duplicated or moved by a UI operation.
//!
//! Design invariants (all pinned by `tests/measurement/ink_e2e.rs`):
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

mod types;
pub use types::*;
mod model_types;
pub use model_types::*;

#[derive(Debug, Clone)]
struct Page {
    id: PageId,
    strokes: Vec<Stroke>,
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
        let (min_scale, max_scale) =
            if min.is_finite() && max.is_finite() && min > 0.0 && max >= min {
                (min, max)
            } else {
                (DEFAULT_MIN_SCALE, DEFAULT_MAX_SCALE)
            };
        let count = page_count.clamp(1, 10_000);
        Self {
            pages: (0..count)
                .map(|index| Page {
                    id: PageId(index as u64),
                    strokes: Vec::new(),
                })
                .collect(),
            current: 0,
            transform: {
                let min_scale = if min_scale.is_finite() && min_scale > 0.0 {
                    min_scale
                } else {
                    0.1
                };
                let max_scale = if max_scale.is_finite() && max_scale >= min_scale {
                    max_scale
                } else {
                    min_scale.max(16.0)
                };
                ZoomTransform::new(1.0_f64.clamp(min_scale, max_scale), 0.0, 0.0)
                    .unwrap_or_else(ZoomTransform::identity)
            },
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
            self.stats.invalid_samples_skipped =
                self.stats.invalid_samples_skipped.saturating_add(1);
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
        let page_index = self.page_index(stroke.page())?;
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
        self.page_index(page)
            .map(|index| self.pages[index].strokes.as_slice())
            .unwrap_or(&[])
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
        if self
            .transform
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
#[path = "ink_canvas_tests.rs"]
mod ink_canvas_tests;

#[cfg(test)]
mod initial_bounds_tests {
    use super::*;

    #[test]
    fn initial_scale_clamps_to_configured_bounds() {
        let hi = InkCanvas::with_bounds(1, 2.0, 4.0);
        assert!((2.0..=4.0).contains(&hi.scale()));
        assert_eq!(hi.scale(), 2.0);
        let lo = InkCanvas::with_bounds(1, 0.25, 0.5);
        assert!((0.25..=0.5).contains(&lo.scale()));
        assert_eq!(lo.scale(), 0.5);
        let mid = InkCanvas::with_bounds(1, 0.5, 4.0);
        assert_eq!(mid.scale(), 1.0);
    }
}
