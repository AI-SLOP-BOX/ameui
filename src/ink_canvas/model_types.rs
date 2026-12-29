/// Stable identity of a notebook page. Assigned at construction, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageId(pub(super) u64);

impl PageId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Stable identity of a stroke. Assigned when input begins, never reused —
/// undoing a stroke does not free its id for a later stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrokeId(pub(super) u64);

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

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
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

    /// Converts this world-space point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(self.x, self.y)
    }

    /// Creates a [`Point`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x, point.y)
    }
}

/// One committed handwritten stroke: an ordered polyline in world coordinates
/// plus its brush. Points are never transformed in place.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub(super) id: StrokeId,
    pub(super) page: PageId,
    pub(super) points: Vec<Point>,
    pub(super) color: u32,
    pub(super) width: f64,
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
        Point::new(
            point.x * self.scale + self.tx,
            point.y * self.scale + self.ty,
        )
    }

    pub fn screen_to_world(self, point: Point) -> Point {
        Point::new(
            (point.x - self.tx) / self.scale,
            (point.y - self.ty) / self.scale,
        )
    }

    /// Zoom so `anchor` (a screen point, e.g. the cursor or pinch centre) keeps
    /// the world point currently under it pinned in place. Invalid input or a
    /// scale outside `[min, max]` leaves the transform untouched and returns
    /// `false`; an out-of-range finite target is clamped and returns `true`.
    pub fn zoom_at(&mut self, anchor: Point, target_scale: f64, min: f64, max: f64) -> bool {
        if !anchor.is_finite()
            || !target_scale.is_finite()
            || min.is_nan()
            || min <= 0.0
            || max.is_nan()
            || max < min
        {
            return false;
        }
        let clamped = target_scale.clamp(min, max);
        if clamped == self.scale {
            return false;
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
