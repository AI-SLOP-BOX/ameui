//! REQ-565 — dirty-region partial GPU presentation (pure algorithm slice).
//!
//! The renderer's "present only what changed" problem is really a set problem:
//! for every element whose bounds moved since the previous frame, the pixels it
//! *left* (old bounds) and the pixels it *now occupies* (new bounds) must be
//! resubmitted, while every other pixel must be left untouched. This module
//! models exactly that, and nothing more:
//!
//! * [`DirtyRect`] is one axis-aligned rectangle in logical pixels, using the
//!   same `x/y/width/height` convention the layout code already produces.
//! * [`track_dirty`] turns one element's `(old_bounds, new_bounds)` pair into its
//!   dirty contributions. An unchanged element contributes **nothing**, which
//!   is what lets a completely unchanged frame become a GPU no-op.
//! * [`union_dirty`] folds the per-element contributions of a frame into one
//!   **coalesced** set: overlapping or edge-touching rectangles are merged into
//!   their bounding box, so the set stays minimal instead of growing with the
//!   number of moved elements.
//! * [`should_repaint`] is the frame-level gate — false means the frame needs no
//!   presentation at all. [`DirtyRegion::affects`] is the tile-level gate —
//!   false means that particular rectangle was not touched and must not be
//!   repainted.
//!
//! Everything is pure and `std`-only: no wgpu surface, no texture, no timer and
//! no view-tree access. Inputs are sanitized (non-finite coordinates become
//! zero, negative extents become an empty rectangle), so hostile geometry can
//! never produce a `NaN` region or a panic.
//!
//! Residual (intentional): this is the policy/geometry slice, not a paint pass.
//! Mapping the coalesced rectangles onto scissor rects / partial texture
//! updates, retaining the previous frame for the "old bounds" clearing and the
//! actual GPU capture are the renderer host's job and remain out of scope here.

#![forbid(unsafe_code)]

/// One axis-aligned dirty rectangle in logical pixels.
///
/// The covered area is the half-open span `[x, x + width) × [y, y + height)`.
/// A rectangle with a non-positive `width` or `height` is empty. The fields are
/// public to match the other layout rectangles in this crate; every function in
/// this module sanitizes its inputs, so direct construction is safe too.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DirtyRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl DirtyRect {
    /// Build a rectangle from a top-left corner and positive extents.
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
        .sanitized()
    }

    /// Canonical, finite-safe form: non-finite coordinates collapse to zero,
    /// negative extents are clamped to zero, and every empty rectangle becomes
    /// the single shared [`Default`] value so equality works for no-ops.
    fn sanitized(self) -> Self {
        let x = finite_or(self.x, 0.0);
        let y = finite_or(self.y, 0.0);
        let width = finite_or(self.width, 0.0).max(0.0);
        let height = finite_or(self.height, 0.0).max(0.0);
        if width <= 0.0 || height <= 0.0 {
            Self::default()
        } else {
            Self {
                x,
                y,
                width,
                height,
            }
        }
    }

    /// True when the rectangle covers no pixels.
    pub fn is_empty(self) -> bool {
        let s = self.sanitized();
        s.width <= 0.0 || s.height <= 0.0
    }

    /// Exclusive right edge.
    pub fn right(self) -> f64 {
        self.x + self.width
    }

    /// Exclusive bottom edge.
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// Converts this rectangle to [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        let clean = self.sanitized();
        vello::kurbo::Rect::from_origin_size((clean.x, clean.y), (clean.width, clean.height))
    }

    /// Clamps and rounds this rectangle to integer GPU scissor coordinates
    /// `(x, y, width, height)` within a `(viewport_width, viewport_height)`
    /// surface. Returns `None` when empty or completely outside the viewport.
    pub fn to_scissor_u32(
        self,
        viewport_width: u32,
        viewport_height: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        let clean = self.sanitized();
        if clean.is_empty() || viewport_width == 0 || viewport_height == 0 {
            return None;
        }
        let max_w = f64::from(viewport_width);
        let max_h = f64::from(viewport_height);
        let left = clean.x.floor().clamp(0.0, max_w) as u32;
        let top = clean.y.floor().clamp(0.0, max_h) as u32;
        let right = clean.right().ceil().clamp(0.0, max_w) as u32;
        let bottom = clean.bottom().ceil().clamp(0.0, max_h) as u32;
        let width = right.saturating_sub(left);
        let height = bottom.saturating_sub(top);
        (width > 0 && height > 0).then_some((left, top, width, height))
    }

    /// Builds a sanitized [`DirtyRect`] from a [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(rect.x0, rect.y0, rect.width(), rect.height())
    }

    /// Covered area (zero for an empty rectangle).
    pub fn area(self) -> f64 {
        if self.is_empty() {
            0.0
        } else {
            self.width * self.height
        }
    }

    /// Strict overlap: the two rectangles share at least one pixel.
    ///
    /// Edge-touching rectangles do not intersect; use [`Self::can_merge`] when
    /// adjacency should also count (it does during dirty-set coalescing).
    pub fn intersects(self, other: Self) -> bool {
        let a = self.sanitized();
        let b = other.sanitized();
        if a.is_empty() || b.is_empty() {
            return false;
        }
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    /// True when two rectangles can be replaced by one bounding box without
    /// losing any covered pixels: they overlap or at least share an edge.
    fn can_merge(self, other: Self) -> bool {
        let a = self.sanitized();
        let b = other.sanitized();
        if a.is_empty() || b.is_empty() {
            return false;
        }
        // `<=` on the edge comparisons makes touching rectangles mergeable.
        a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
    }

    /// Smallest axis-aligned rectangle covering both inputs.
    ///
    /// Even disjoint inputs produce a valid (conservative) bounding rectangle;
    /// callers decide whether that merge is warranted (see [`Self::can_merge`]).
    pub fn union(self, other: Self) -> Self {
        let a = self.sanitized();
        let b = other.sanitized();
        if a.is_empty() {
            return b;
        }
        if b.is_empty() {
            return a;
        }
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        let right = a.right().max(b.right());
        let bottom = a.bottom().max(b.bottom());
        let width = (right - x).max(0.0);
        let height = (bottom - y).max(0.0);
        Self {
            x,
            y,
            width: if width.is_finite() { width } else { f64::MAX },
            height: if height.is_finite() { height } else { f64::MAX },
        }
    }
}

impl From<DirtyRect> for vello::kurbo::Rect {
    fn from(rect: DirtyRect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for DirtyRect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// Replace a NaN with `fallback`, leaving every other value untouched.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// A frame's dirty set: a **coalesced** list of disjoint, non-touching
/// [`DirtyRect`]s. Build one with [`track_dirty`], [`Self::from_rects`] or
/// [`union_dirty`]; those entry points guarantee the normalization invariant.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DirtyRegion {
    rects: Vec<DirtyRect>,
}

impl DirtyRegion {
    /// The empty region — the representation of an unchanged frame.
    pub fn empty() -> Self {
        Self { rects: Vec::new() }
    }

    /// Build a normalized region from an arbitrary list of rectangles.
    ///
    /// Empty rectangles are dropped and every mergeable pair is coalesced until
    /// a fixpoint is reached, so no two returned rectangles overlap or touch.
    pub fn from_rects(rects: impl IntoIterator<Item = DirtyRect>) -> Self {
        Self {
            rects: coalesce(rects.into_iter().collect()),
        }
    }

    /// The coalesced rectangles, in no particular order.
    pub fn rects(&self) -> &[DirtyRect] {
        &self.rects
    }

    /// Number of coalesced rectangles.
    pub fn len(&self) -> usize {
        self.rects.len()
    }

    /// True for a region that requires no repaint at all.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Bounding box of the whole region, or `None` when it is empty.
    pub fn bounds(&self) -> Option<DirtyRect> {
        let mut iter = self.rects.iter().copied();
        let first = iter.next()?;
        Some(iter.fold(first, |acc, r| acc.union(r)))
    }

    /// Whether a specific rectangle was touched by this dirty set.
    ///
    /// This is the tile-level gate for partial presentation: a tile for which
    /// this returns `false` contains no dirty pixels and must not be resubmitted.
    pub fn affects(&self, query: DirtyRect) -> bool {
        let query = query.sanitized();
        self.rects.iter().any(|r| r.intersects(query))
    }
}

/// Repeatedly merge the first overlapping/edge-touching pair until no pair can
/// be merged. The fixpoint is what makes the result a *minimal* dirty set in the
/// sense that no two remaining rectangles could be presented as one.
fn coalesce(rects: Vec<DirtyRect>) -> Vec<DirtyRect> {
    let mut out: Vec<DirtyRect> = Vec::with_capacity(rects.len());
    for r in rects {
        let r = r.sanitized();
        if !r.is_empty() {
            out.push(r);
        }
    }
    loop {
        let mut merged = false;
        'pairs: for i in 0..out.len() {
            for j in (i + 1)..out.len() {
                if out[i].can_merge(out[j]) {
                    let combined = out[i].union(out[j]);
                    out.remove(j);
                    out[i] = combined;
                    merged = true;
                    break 'pairs;
                }
            }
        }
        if !merged {
            break;
        }
    }
    out
}

/// Dirty contributions of one element whose bounds changed from `old_bounds`
/// to `new_bounds`: the area it left plus the area it now covers.
///
/// Both areas must be repainted — the old one to clear stale pixels, the new one
/// to draw the element. When the bounds are equal (including the case where
/// both are empty) the result is the empty region: an unchanged element never
/// schedules work. If old and new overlap or touch, coalescing folds them into a
/// single bounding rectangle.
pub fn track_dirty(old_bounds: DirtyRect, new_bounds: DirtyRect) -> DirtyRegion {
    let old = old_bounds.sanitized();
    let new = new_bounds.sanitized();
    if old == new {
        return DirtyRegion::empty();
    }
    DirtyRegion::from_rects([old, new])
}

/// Combine two dirty sets into one coalesced set.
///
/// Folding every element's [`track_dirty`] result through this function yields
/// the frame's minimal dirty set: overlapping contributions collapse instead of
/// being resubmitted twice. Union with the empty region is an identity, and the
/// operation is idempotent because the result is already normalized.
pub fn union_dirty(a: DirtyRegion, b: DirtyRegion) -> DirtyRegion {
    let mut rects = Vec::with_capacity(a.rects.len() + b.rects.len());
    rects.extend_from_slice(&a.rects);
    rects.extend_from_slice(&b.rects);
    DirtyRegion {
        rects: coalesce(rects),
    }
}

/// Frame-level presentation gate.
///
/// `false` means the dirty set is empty — no pixel changed — so the host can
/// skip the GPU submission entirely (the "unchanged frame is a no-op" contract).
pub fn should_repaint(region: &DirtyRegion) -> bool {
    !region.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-565, no-op unchanged frame): identical old/new bounds yield an
    /// empty set, no repaint, and no affected tile — for both live and empty
    /// elements. An unchanged frame must be a complete GPU no-op.
    #[test]
    fn unchanged_bounds_produce_no_dirty_work() {
        let live = DirtyRect::new(10.0, 20.0, 30.0, 40.0);
        let same = track_dirty(live, live);
        assert!(same.is_empty(), "unchanged element must contribute nothing");
        assert!(!should_repaint(&same), "unchanged frame must not repaint");
        assert!(!same.affects(live));
        assert!(!same.affects(DirtyRect::new(0.0, 0.0, 100.0, 100.0)));

        let empty = DirtyRect::new(5.0, 5.0, 0.0, 12.0);
        let nothing = track_dirty(empty, empty);
        assert!(nothing.is_empty());
        assert!(!should_repaint(&nothing));
    }

    /// PIN (REQ-565): a moved element marks both the rectangle it left and the
    /// rectangle it now covers; unrelated space is not dirty.
    #[test]
    fn moved_element_marks_old_and_new_bounds() {
        let old = DirtyRect::new(0.0, 0.0, 10.0, 10.0);
        let new = DirtyRect::new(40.0, 0.0, 10.0, 10.0);
        let region = track_dirty(old, new);

        assert_eq!(region.len(), 2, "a disjoint move dirties exactly two areas");
        assert!(should_repaint(&region));
        assert!(region.affects(old), "old pixels must be cleared");
        assert!(region.affects(new), "new pixels must be drawn");
        assert!(
            !region.affects(DirtyRect::new(20.0, 0.0, 15.0, 10.0)),
            "the gap between old and new is untouched"
        );
        assert_eq!(region.bounds(), Some(DirtyRect::new(0.0, 0.0, 50.0, 10.0)));
    }

    /// PIN (REQ-565): overlapping and edge-touching contributions coalesce into
    /// one rectangle, while genuinely disjoint ones stay separate. This is the
    /// "minimal dirty set" completion condition.
    #[test]
    fn coalescing_yields_minimal_dirty_set() {
        // Two overlapping moved elements whose dirty areas overlap.
        let a = track_dirty(
            DirtyRect::new(0.0, 0.0, 10.0, 10.0),
            DirtyRect::new(20.0, 10.0, 10.0, 10.0),
        );
        let b = track_dirty(
            DirtyRect::new(8.0, 8.0, 10.0, 10.0),
            DirtyRect::new(25.0, 12.0, 10.0, 10.0),
        );
        let merged = union_dirty(a.clone(), b.clone());
        assert!(
            merged.len() < a.len() + b.len(),
            "overlapping contributions must collapse: {} < {}",
            merged.len(),
            a.len() + b.len()
        );
        // Nothing in the merged set overlaps or touches anything else in it.
        for (i, r) in merged.rects().iter().enumerate() {
            for other in merged.rects().iter().skip(i + 1) {
                assert!(
                    !r.can_merge(*other),
                    "set is not minimal: {r:?} / {other:?}"
                );
            }
        }

        // Edge-touching rectangles merge into their bounding box.
        let touching = union_dirty(
            DirtyRegion::from_rects([DirtyRect::new(0.0, 0.0, 10.0, 10.0)]),
            DirtyRegion::from_rects([DirtyRect::new(10.0, 0.0, 10.0, 10.0)]),
        );
        assert_eq!(touching.len(), 1);
        assert_eq!(touching.rects()[0], DirtyRect::new(0.0, 0.0, 20.0, 10.0));

        // Truly disjoint rectangles remain two entries.
        let disjoint = union_dirty(
            DirtyRegion::from_rects([DirtyRect::new(0.0, 0.0, 5.0, 5.0)]),
            DirtyRegion::from_rects([DirtyRect::new(100.0, 100.0, 5.0, 5.0)]),
        );
        assert_eq!(disjoint.len(), 2);
    }

    /// PIN (REQ-565): `union_dirty` is an identity with the empty region and
    /// idempotent on an already-normalized region.
    #[test]
    fn union_is_identity_and_idempotent() {
        let region = track_dirty(
            DirtyRect::new(1.0, 2.0, 3.0, 4.0),
            DirtyRect::new(50.0, 60.0, 3.0, 4.0),
        );
        assert_eq!(union_dirty(region.clone(), DirtyRegion::empty()), region);
        assert_eq!(union_dirty(DirtyRegion::empty(), region.clone()), region);
        assert_eq!(union_dirty(region.clone(), region.clone()), region);
    }

    /// PIN (REQ-565, untouched regions not repainted): on a tiled surface only
    /// tiles intersecting the coalesced dirty set are resubmitted; all others
    /// are skipped, and an unchanged frame resubmits none.
    #[test]
    fn only_tiles_touching_dirty_rects_are_repainted() {
        let tiles: Vec<DirtyRect> = (0..4)
            .flat_map(|row| {
                (0..4).map(move |col| {
                    DirtyRect::new(col as f64 * 25.0, row as f64 * 25.0, 25.0, 25.0)
                })
            })
            .collect();

        let mut frame = DirtyRegion::empty();
        // One element moves inside tile (row 1, col 1) -> (row 2, col 2).
        frame = union_dirty(
            frame,
            track_dirty(
                DirtyRect::new(30.0, 30.0, 10.0, 10.0),
                DirtyRect::new(55.0, 55.0, 10.0, 10.0),
            ),
        );
        let repainted: Vec<_> = tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| frame.affects(**tile))
            .map(|(idx, _)| idx)
            .collect();
        assert_eq!(repainted, vec![5, 10], "only the old and new tiles repaint");

        // A frame with no changes resubmits nothing at all.
        let unchanged = DirtyRegion::empty();
        assert!(!should_repaint(&unchanged));
        assert_eq!(
            tiles
                .iter()
                .filter(|tile| unchanged.affects(**tile))
                .count(),
            0
        );
    }

    /// PIN (REQ-565): hostile geometry never produces a non-finite region or a
    /// panic, and empty rectangles are discarded rather than tracked.
    #[test]
    fn sanitizes_non_finite_and_empty_inputs() {
        let bad = DirtyRect::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::NAN);
        assert!(bad.is_empty());
        assert_eq!(
            area_is_finite(&track_dirty(bad, DirtyRect::new(0.0, 0.0, 1.0, 1.0))),
            1.0
        );

        // Negative extents are canonically empty, so old == new is a no-op even
        // when the (meaningless) origins differ.
        let neg = DirtyRect::new(3.0, 4.0, -5.0, -6.0);
        assert!(track_dirty(neg, DirtyRect::new(9.0, 9.0, 0.0, 7.0)).is_empty());

        let mixed = union_dirty(
            DirtyRegion::from_rects([bad, DirtyRect::new(0.0, 0.0, 4.0, 4.0)]),
            DirtyRegion::from_rects([DirtyRect::new(f64::NAN, 0.0, 2.0, 2.0)]),
        );
        assert_eq!(mixed.len(), 1);
        for r in mixed.rects() {
            assert!(r.area().is_finite());
            assert!(r.right().is_finite() && r.bottom().is_finite());
        }
        assert_eq!(
            DirtyRect::new(1.2, 2.3, 10.4, 20.5).to_scissor_u32(100, 100),
            Some((1, 2, 11, 21))
        );
        assert_eq!(
            DirtyRect::new(120.0, 0.0, 10.0, 10.0).to_scissor_u32(100, 100),
            None
        );
        assert_eq!(bad.to_scissor_u32(100, 100), None);
    }

    fn area_is_finite(region: &DirtyRegion) -> f64 {
        region.rects().iter().map(|r| r.area()).sum()
    }
}

#[cfg(test)]
mod empty_union_tests {
    use super::*;

    #[test]
    fn union_with_empty_rect_is_identity() {
        let r = DirtyRect::new(100.0, 100.0, 10.0, 10.0);
        assert_eq!(r.union(DirtyRect::default()), r);
        assert_eq!(DirtyRect::default().union(r), r);
    }
}
