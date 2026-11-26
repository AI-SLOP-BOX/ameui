//! REQ-563 — named Grid areas / placement that survives a resize.
//!
//! This is the pure, `std`-only core of named-grid placement. It deliberately
//! owns no `ViewTree`, touches no paint / renderer state, reads no clock and
//! parses no `.ame`: a host declares named row/column *tracks*, builds named
//! *areas* that may span several tracks ("multiple cells"), assigns widgets to
//! areas **by name**, and asks for pixel bounds in whatever viewport it has
//! this frame.
//!
//! Three independent pieces compose into the whole model:
//!
//! * [`Track`] is a named row or column with a relative (`fr`-like) weight.
//!   [`NamedGrid::row_index`] / [`NamedGrid::col_index`] turn a track *name*
//!   into an index, so areas are authored against names, not magic numbers.
//! * [`GridArea`] is a named rectangle: `name` plus a normalized `row_span`
//!   and `col_span` in `0.0..=1.0`. [`NamedGrid::define_area`] derives those
//!   spans from the weights of an inclusive range of named tracks, so a region
//!   covering e.g. three columns really gets three columns worth of space.
//! * [`Placement`] records `widget -> area name`. It is the *only* thing a
//!   resize must preserve: because the assignment is keyed by area name and
//!   the area geometry is normalized, [`resolve_bounds`] can recompute fresh
//!   pixel rectangles for a new viewport without ever changing who lives
//!   where. A host that stored absolute pixel rects at placement time fails
//!   the resize pin.
//!
//! [`resolve_bounds`] is a free function of `(viewport, areas)`; the
//! [`NamedGrid::resolve_bounds`] method is a thin alias over the grid's own
//! areas and [`NamedGrid::resolve_placed`] additionally pairs each widget with
//! its resolved rectangle. Every public entry point sanitizes non-finite input
//! so NaN / infinity can never leak into a rect or a span.
//!
//! Why the pins are discriminating:
//! * Named placement is checked by asserting exact rects derived from *named*
//!   tracks with unequal weights, so an index-only or equal-track grid fails.
//! * Multi-cell regions are checked by spanning three named columns / two
//!   named rows, so an area that always covers a single cell fails.
//! * Resize stability is checked by resolving the *same* placements at two
//!   viewports (uniform and non-uniform) and asserting the assignment and
//!   normalized spans are byte-for-byte unchanged while the rects scale with
//!   the viewport — an implementation that snapshots pixels fails.

use std::fmt;

/// Tolerance used only in tests and in degenerate weight bookkeeping.
const EPS: f64 = 1.0e-12;

/// Finite-safe passthrough for a scalar coordinate.
fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// Finite, non-negative passthrough for a size.
fn nonneg(v: f64) -> f64 {
    let v = finite(v);
    if v < 0.0 { 0.0 } else { v }
}

/// A minimal axis-aligned rectangle in viewport space (top-left origin).
///
/// Pure geometry only — kept local so this module stays self-contained and
/// independent of the Taffy-backed [`crate::layout`] tree and of the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn left(self) -> f64 {
        self.x
    }

    pub const fn top(self) -> f64 {
        self.y
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// True when `point` lies inside the rect, edges included.
    pub fn contains(self, point: Point) -> bool {
        point.x >= self.left()
            && point.x <= self.right()
            && point.y >= self.top()
            && point.y <= self.bottom()
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

/// A point in the same coordinate space as [`Rect`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// A named row or column track with a relative (`fr`-like) weight.
///
/// Weights must be finite and positive to contribute space; a non-finite or
/// non-positive weight is treated as zero. If every track in an axis has zero
/// weight the axis falls back to equal tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub name: String,
    pub weight: f64,
}

impl Track {
    pub fn new(name: impl Into<String>, weight: f64) -> Self {
        Self {
            name: name.into(),
            weight: if weight.is_finite() && weight > 0.0 {
                weight
            } else {
                0.0
            },
        }
    }

    /// True when this track can claim a positive share of the axis.
    pub fn has_weight(&self) -> bool {
        self.weight > 0.0
    }
}

/// A half-open span of normalized coordinates in `0.0..=1.0` along one axis.
///
/// `start` is inclusive and `end` exclusive; `end - start` is the fraction of
/// the viewport the span covers. Normalized (rather than pixel) spans are what
/// make the *same* area resolve to different rects after a resize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub const fn new(start: f64, end: f64) -> Self {
        Self { start, end }
    }

    /// A zero-width span, used as the fail-closed result for hostile input.
    pub const fn empty() -> Self {
        Self {
            start: 0.0,
            end: 0.0,
        }
    }

    /// Fractional size of the span (never negative).
    pub fn len(self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    pub fn is_empty(self) -> bool {
        self.len() <= EPS
    }

    /// Half-open containment.
    pub fn contains(self, t: f64) -> bool {
        t >= self.start && t < self.end
    }

    /// Clamp both endpoints into `0.0..=1.0`, repair reversed spans and map any
    /// non-finite component to `0.0` so the result is always finite and ordered.
    pub fn sanitized(self) -> Self {
        let start = finite(self.start).clamp(0.0, 1.0);
        let end = finite(self.end).clamp(0.0, 1.0);
        if end < start {
            Self::new(start, start)
        } else {
            Self::new(start, end)
        }
    }
}

/// A named rectangular grid area: a name plus its row and column spans.
#[derive(Debug, Clone, PartialEq)]
pub struct GridArea {
    pub name: String,
    pub row_span: Span,
    pub col_span: Span,
}

impl GridArea {
    pub fn new(name: impl Into<String>, row_span: Span, col_span: Span) -> Self {
        Self {
            name: name.into(),
            row_span,
            col_span,
        }
    }

    /// Sanitized copy of this area (both spans clamped and ordered).
    pub fn sanitized(&self) -> Self {
        Self::new(
            self.name.clone(),
            self.row_span.sanitized(),
            self.col_span.sanitized(),
        )
    }
}

/// A widget's assignment to a named area. Keyed by *name*, never by pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub widget: String,
    pub area: String,
}

/// Pixel bounds of one resolved area, with the concrete spans that produced it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaBounds {
    pub name: String,
    pub rect: Rect,
    pub row_span: Span,
    pub col_span: Span,
}

/// [`AreaBounds`] paired with the widget assigned to that area.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedBounds {
    pub widget: String,
    pub area: String,
    pub rect: Rect,
    pub row_span: Span,
    pub col_span: Span,
}

/// Errors from declaring or placing into a named grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridError {
    EmptyName,
    DuplicateArea(String),
    UnknownTrack(String),
    UnknownArea(String),
    ReversedRange {
        axis: &'static str,
        first: String,
        last: String,
    },
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("name must not be empty"),
            Self::DuplicateArea(name) => write!(f, "area already defined: {name}"),
            Self::UnknownTrack(name) => write!(f, "unknown track: {name}"),
            Self::UnknownArea(name) => write!(f, "unknown area: {name}"),
            Self::ReversedRange { axis, first, last } => {
                write!(f, "reversed {axis} range: {first}..{last}")
            }
        }
    }
}

impl std::error::Error for GridError {}

/// Resolve a slice of named areas into pixel rectangles inside `viewport`.
///
/// Each area's normalized spans are mapped linearly onto the viewport's width
/// and height: `x = viewport.x + col.start * width`, and so on. Non-finite
/// viewport components fail closed to `0`; negative sizes become `0`. The
/// returned vector preserves input order and never borrows from `areas`.
pub fn resolve_bounds(viewport: Rect, areas: &[GridArea]) -> Vec<AreaBounds> {
    let vx = finite(viewport.x);
    let vy = finite(viewport.y);
    let vw = nonneg(viewport.width);
    let vh = nonneg(viewport.height);

    areas
        .iter()
        .map(|area| {
            let raw = area.sanitized();
            let rect = Rect::new(
                vx + raw.col_span.start * vw,
                vy + raw.row_span.start * vh,
                raw.col_span.len() * vw,
                raw.row_span.len() * vh,
            );
            AreaBounds {
                name: raw.name,
                rect,
                row_span: raw.row_span,
                col_span: raw.col_span,
            }
        })
        .collect()
}

/// The placement resolver: named tracks, named areas and widget assignments.
#[derive(Debug, Clone, Default)]
pub struct NamedGrid {
    rows: Vec<Track>,
    cols: Vec<Track>,
    areas: Vec<GridArea>,
    placements: Vec<Placement>,
}

/// Convert an inclusive range of track indices into a normalized span using the
/// tracks' relative weights. Zero-weight tracks contribute no space; an axis
/// whose weights are all zero falls back to equal tracks.
fn normalized_span(tracks: &[Track], first: usize, last: usize) -> Span {
    let n = tracks.len();
    if n == 0 || first >= n || last < first {
        return Span::empty();
    }
    let last = last.min(n - 1);

    let weights: Vec<f64> = tracks
        .iter()
        .map(|t| {
            if t.weight.is_finite() && t.weight > 0.0 {
                t.weight
            } else {
                0.0
            }
        })
        .collect();
    let total: f64 = weights.iter().sum();

    if total <= EPS {
        let start = first as f64 / n as f64;
        let end = (last + 1) as f64 / n as f64;
        return Span::new(start, end);
    }

    let before: f64 = weights[..first].iter().sum();
    let through: f64 = weights[..=last].iter().sum();
    Span::new(before / total, through / total)
}

impl NamedGrid {
    /// Build a grid from named row/column tracks (areas and placements start empty).
    pub fn new(rows: Vec<Track>, cols: Vec<Track>) -> Self {
        Self {
            rows,
            cols,
            ..Self::default()
        }
    }

    pub fn rows(&self) -> &[Track] {
        &self.rows
    }

    pub fn cols(&self) -> &[Track] {
        &self.cols
    }

    pub fn areas(&self) -> &[GridArea] {
        &self.areas
    }

    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// Index of a named row track.
    pub fn row_index(&self, name: &str) -> Option<usize> {
        self.rows.iter().position(|t| t.name == name)
    }

    /// Index of a named column track.
    pub fn col_index(&self, name: &str) -> Option<usize> {
        self.cols.iter().position(|t| t.name == name)
    }

    pub fn area(&self, name: &str) -> Option<&GridArea> {
        self.areas.iter().find(|a| a.name == name)
    }

    /// Define a named area spanning the inclusive named row range
    /// `row_first..=row_last` and column range `col_first..=col_last`.
    /// The normalized spans are derived from track weights, so a range of
    /// several tracks covers several cells.
    pub fn define_area(
        &mut self,
        name: impl Into<String>,
        row_first: &str,
        row_last: &str,
        col_first: &str,
        col_last: &str,
    ) -> Result<GridArea, GridError> {
        let name = name.into();
        if name.is_empty() {
            return Err(GridError::EmptyName);
        }
        if self.area(&name).is_some() {
            return Err(GridError::DuplicateArea(name));
        }

        let rf = self
            .row_index(row_first)
            .ok_or_else(|| GridError::UnknownTrack(row_first.to_string()))?;
        let rl = self
            .row_index(row_last)
            .ok_or_else(|| GridError::UnknownTrack(row_last.to_string()))?;
        let cf = self
            .col_index(col_first)
            .ok_or_else(|| GridError::UnknownTrack(col_first.to_string()))?;
        let cl = self
            .col_index(col_last)
            .ok_or_else(|| GridError::UnknownTrack(col_last.to_string()))?;
        if rf > rl {
            return Err(GridError::ReversedRange {
                axis: "row",
                first: row_first.to_string(),
                last: row_last.to_string(),
            });
        }
        if cf > cl {
            return Err(GridError::ReversedRange {
                axis: "column",
                first: col_first.to_string(),
                last: col_last.to_string(),
            });
        }

        let area = GridArea::new(
            name,
            normalized_span(&self.rows, rf, rl),
            normalized_span(&self.cols, cf, cl),
        );
        self.areas.push(area.clone());
        Ok(area)
    }

    /// Assign `widget` to an existing named area. Re-assigning a widget updates
    /// its area in place; an unknown area is rejected. Nothing here depends on
    /// a viewport, which is exactly why the assignment survives a resize.
    pub fn place(
        &mut self,
        widget: impl Into<String>,
        area: impl Into<String>,
    ) -> Result<(), GridError> {
        let widget = widget.into();
        let area = area.into();
        if widget.is_empty() {
            return Err(GridError::EmptyName);
        }
        if self.area(&area).is_none() {
            return Err(GridError::UnknownArea(area));
        }
        if let Some(existing) = self.placements.iter_mut().find(|p| p.widget == widget) {
            existing.area = area;
        } else {
            self.placements.push(Placement { widget, area });
        }
        Ok(())
    }

    /// Remove a widget's assignment, returning the area name it had.
    pub fn unplace(&mut self, widget: &str) -> Option<String> {
        let pos = self.placements.iter().position(|p| p.widget == widget)?;
        Some(self.placements.remove(pos).area)
    }

    /// The named area a widget is assigned to (independent of any viewport).
    pub fn area_of(&self, widget: &str) -> Option<&str> {
        self.placements
            .iter()
            .find(|p| p.widget == widget)
            .map(|p| p.area.as_str())
    }

    pub fn placement(&self, widget: &str) -> Option<&Placement> {
        self.placements.iter().find(|p| p.widget == widget)
    }

    /// Alias of the free [`resolve_bounds`] over this grid's own areas.
    pub fn resolve_bounds(&self, viewport: Rect, areas: &[GridArea]) -> Vec<AreaBounds> {
        resolve_bounds(viewport, areas)
    }

    /// Resolve all of this grid's areas against `viewport`.
    pub fn resolve_all(&self, viewport: Rect) -> Vec<AreaBounds> {
        resolve_bounds(viewport, &self.areas)
    }

    /// Resolve each widget's placed area into pixel bounds for `viewport`.
    /// Placements are validated on insert, so every entry normally resolves;
    /// a defensive `filter_map` keeps a hand-mutated grid from panicking.
    pub fn resolve_placed(&self, viewport: Rect) -> Vec<PlacedBounds> {
        let bounds = self.resolve_all(viewport);
        self.placements
            .iter()
            .filter_map(|p| {
                let b = bounds.iter().find(|b| b.name == p.area)?;
                Some(PlacedBounds {
                    widget: p.widget.clone(),
                    area: p.area.clone(),
                    rect: b.rect,
                    row_span: b.row_span,
                    col_span: b.col_span,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build the reference grid used by the placement + resize pins:
    /// rows gutter(1) / content(4) / footer(1) = 6 fr,
    /// cols nav(1) / main(3) / aside(1) = 5 fr.
    fn reference_grid() -> NamedGrid {
        NamedGrid::new(
            vec![
                Track::new("gutter", 1.0),
                Track::new("content", 4.0),
                Track::new("footer", 1.0),
            ],
            vec![
                Track::new("nav", 1.0),
                Track::new("main", 3.0),
                Track::new("aside", 1.0),
            ],
        )
    }

    fn close(got: f64, want: f64, label: &str) {
        assert!(
            (got - want).abs() <= 1.0e-9 * want.abs().max(1.0),
            "{label}: got {got}, want {want}"
        );
    }

    /// PIN (REQ-563 completion condition — named placement): areas are declared
    /// by *named* rows/cols with unequal weights, may span several cells, and a
    /// widget assigned to a named area resolves to the exact expected rect.
    /// An index-only grid, an equal-track grid, or an area that always covers a
    /// single cell all fail these exact numbers.
    #[test]
    fn named_placement_resolves_exact_weighted_rects() {
        let mut grid = reference_grid();
        assert_eq!(grid.row_index("content"), Some(1));
        assert_eq!(grid.col_index("aside"), Some(2));
        assert_eq!(grid.row_index("missing"), None);

        // content: row "content" alone (1/6..5/6), col "main" alone (1/5..4/5).
        let content = grid
            .define_area("content", "content", "content", "main", "main")
            .unwrap();
        close(content.row_span.start, 1.0 / 6.0, "content row start");
        close(content.row_span.end, 5.0 / 6.0, "content row end");
        close(content.col_span.start, 1.0 / 5.0, "content col start");
        close(content.col_span.end, 4.0 / 5.0, "content col end");

        // header: 1 row but ALL three columns — a genuine multi-cell region.
        let header = grid
            .define_area("header", "gutter", "gutter", "nav", "aside")
            .unwrap();
        close(header.col_span.len(), 1.0, "header spans three columns");
        close(header.row_span.len(), 1.0 / 6.0, "header is one row");

        // sidebar: two rows ("content" + "footer") and the single "nav" column.
        let sidebar = grid
            .define_area("sidebar", "content", "footer", "nav", "nav")
            .unwrap();
        close(sidebar.row_span.len(), 5.0 / 6.0, "two rows (4fr + 1fr)");
        close(sidebar.col_span.len(), 1.0 / 5.0, "one column");

        grid.place("chart", "content").unwrap();
        grid.place("toolbar", "header").unwrap();
        assert_eq!(grid.area_of("chart"), Some("content"));
        assert_eq!(grid.area_of("toolbar"), Some("header"));

        let bounds = grid.resolve_bounds(Rect::new(0.0, 0.0, 1000.0, 600.0), grid.areas());
        assert_eq!(bounds.len(), 3);
        assert_eq!(bounds[0].name, "content");
        close(bounds[0].rect.x, 200.0, "content x");
        close(bounds[0].rect.y, 100.0, "content y");
        close(bounds[0].rect.width, 600.0, "content width");
        close(bounds[0].rect.height, 400.0, "content height");
        assert_eq!(bounds[1].name, "header");
        close(bounds[1].rect.width, 1000.0, "header width (3 cells)");
        close(bounds[1].rect.height, 100.0, "header height");
        assert_eq!(bounds[2].name, "sidebar");
        close(bounds[2].rect.x, 0.0, "sidebar x");
        close(bounds[2].rect.width, 200.0, "sidebar width");
        close(bounds[2].rect.height, 500.0, "sidebar height (2 cells)");

        // The free function and the method agree.
        assert_eq!(
            bounds,
            resolve_bounds(Rect::new(0.0, 0.0, 1000.0, 600.0), grid.areas())
        );
    }

    /// PIN (REQ-563 completion condition — resize stability): the widget->area
    /// assignment and the normalized spans are unchanged across a resize, while
    /// the resolved rects scale with the viewport (uniform AND non-uniform).
    /// An implementation that snapshots pixel rects at placement time, or keys
    /// the assignment by rect, fails here.
    #[test]
    fn assignment_survives_uniform_and_nonuniform_resize() {
        let mut grid = reference_grid();
        grid.define_area("content", "content", "content", "main", "main")
            .unwrap();
        grid.define_area("header", "gutter", "gutter", "nav", "aside")
            .unwrap();
        grid.place("chart", "content").unwrap();
        grid.place("toolbar", "header").unwrap();

        let placements_before = grid.placements().to_vec();
        let areas_before = grid.areas().to_vec();

        let at_1000 = grid.resolve_placed(Rect::new(0.0, 0.0, 1000.0, 600.0));
        let at_half = grid.resolve_placed(Rect::new(0.0, 0.0, 500.0, 300.0));
        let at_wide = grid.resolve_placed(Rect::new(0.0, 0.0, 800.0, 900.0));

        // Assignment is keyed by name and untouched by any resolution.
        assert_eq!(grid.placements(), placements_before.as_slice());
        assert_eq!(grid.areas(), areas_before.as_slice());
        assert_eq!(grid.area_of("chart"), Some("content"));
        assert_eq!(grid.area_of("toolbar"), Some("header"));

        // Uniform halving: every rect component halves, spans identical.
        assert_eq!(at_half.len(), 2);
        for (big, small) in at_1000.iter().zip(&at_half) {
            assert_eq!(big.widget, small.widget);
            assert_eq!(big.area, small.area);
            assert_eq!(big.row_span, small.row_span);
            assert_eq!(big.col_span, small.col_span);
            close(small.rect.x, big.rect.x * 0.5, "half x");
            close(small.rect.y, big.rect.y * 0.5, "half y");
            close(small.rect.width, big.rect.width * 0.5, "half width");
            close(small.rect.height, big.rect.height * 0.5, "half height");
        }
        close(at_half[0].rect.x, 100.0, "half content x");
        close(at_half[0].rect.width, 300.0, "half content width");

        // Non-uniform resize: x/width track the new width, y/height the height.
        close(at_wide[0].rect.x, 160.0, "wide content x");
        close(at_wide[0].rect.width, 480.0, "wide content width");
        close(at_wide[0].rect.y, 150.0, "wide content y");
        close(at_wide[0].rect.height, 600.0, "wide content height");
        close(
            at_wide[1].rect.width,
            800.0,
            "wide header still spans all cols",
        );
        close(at_wide[1].rect.height, 150.0, "wide header height");

        // Re-assignment is by name; it also survives a later resize.
        grid.place("chart", "header").unwrap();
        assert_eq!(grid.area_of("chart"), Some("header"));
        let after = grid.resolve_placed(Rect::new(0.0, 0.0, 500.0, 300.0));
        let chart = after.iter().find(|p| p.widget == "chart").unwrap();
        close(chart.rect.width, 500.0, "chart moved to multi-cell header");
        assert_eq!(grid.unplace("chart"), Some("header".to_string()));
        assert_eq!(grid.area_of("chart"), None);
        assert!(grid.unplace("chart").is_none());
    }

    /// PIN: hostile declarations and non-finite viewports never produce a
    /// NaN/infinite rect, a reversed span, or a placement into a phantom area.
    #[test]
    fn hostile_input_fails_closed() {
        let mut grid = reference_grid();
        assert_eq!(
            grid.define_area("bad", "nav", "content", "main", "main"),
            Err(GridError::UnknownTrack("nav".to_string()))
        );
        assert_eq!(
            grid.define_area("bad", "footer", "gutter", "main", "main"),
            Err(GridError::ReversedRange {
                axis: "row",
                first: "footer".to_string(),
                last: "gutter".to_string(),
            })
        );
        assert_eq!(
            grid.define_area("dup", "gutter", "gutter", "nav", "nav"),
            Ok(GridArea::new(
                "dup",
                Span::new(0.0, 1.0 / 6.0),
                Span::new(0.0, 1.0 / 5.0)
            ))
        );
        assert_eq!(
            grid.define_area("dup", "gutter", "gutter", "nav", "nav"),
            Err(GridError::DuplicateArea("dup".to_string()))
        );
        assert_eq!(
            grid.place("ghost", "nowhere"),
            Err(GridError::UnknownArea("nowhere".to_string()))
        );
        assert_eq!(grid.place("", "dup"), Err(GridError::EmptyName));

        // Non-finite viewport and hostile spans yield finite, contained rects.
        let hostile = [
            GridArea::new(
                "nan",
                Span::new(f64::NAN, 0.5),
                Span::new(0.0, f64::INFINITY),
            ),
            GridArea::new("reversed", Span::new(0.8, 0.2), Span::new(-1.0, 2.0)),
        ];
        let rects = resolve_bounds(Rect::new(f64::NAN, 1.0, -50.0, f64::INFINITY), &hostile);
        assert_eq!(rects.len(), 2);
        for b in &rects {
            assert!(b.rect.is_finite(), "finite rect: {:?}", b.rect);
            assert!(b.row_span.sanitized().start <= b.row_span.sanitized().end);
            assert!(b.col_span.sanitized().start <= b.col_span.sanitized().end);
            assert!(b.rect.width >= 0.0 && b.rect.height >= 0.0);
        }
        assert!(resolve_bounds(Rect::new(0.0, 0.0, 10.0, 10.0), &[]).is_empty());

        // All-zero weights fall back to equal tracks rather than dividing by 0.
        let mut flat = NamedGrid::new(
            vec![Track::new("a", 0.0), Track::new("b", f64::NAN)],
            vec![Track::new("x", -1.0), Track::new("y", 0.0)],
        );
        let area = flat.define_area("half", "b", "b", "x", "y").unwrap();
        close(area.row_span.start, 0.5, "fallback row start");
        close(area.row_span.end, 1.0, "fallback row end");
        close(area.col_span.len(), 1.0, "fallback covers both cols");
    }

    /// PIN: a point placed at an area's center remains inside that same area's
    /// rect at any viewport size — a lightweight hit-test consistency check on
    /// the normalized geometry.
    #[test]
    fn area_center_hit_stays_inside_across_resize() {
        let mut grid = reference_grid();
        let area = grid
            .define_area("content", "content", "content", "main", "main")
            .unwrap();
        grid.place("chart", "content").unwrap();

        for viewport in [
            Rect::new(0.0, 0.0, 1000.0, 600.0),
            Rect::new(100.0, 50.0, 320.0, 240.0),
            Rect::new(-40.0, 10.0, 1.0, 1.0),
        ] {
            let bounds = grid.resolve_bounds(viewport, &[area.clone()]);
            let rect = bounds[0].rect;
            let center = Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
            assert!(rect.contains(center), "center of {area:?} inside {rect:?}");
        }
    }
}
