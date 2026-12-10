//! Named grid areas resolved into real pixel rectangles.
//!
//! This is the layout-side bridge to [`crate::grid_named`]. A host declares
//! named row/column tracks and named areas (which may span several tracks),
//! assigns widgets to areas by name, and then asks for bounds in the *current*
//! viewport. The pure resolver in `grid_named` owns the geometry; this module
//! applies the resolved rectangles to a real [`LayoutTree`] so Taffy reports
//! them as ordinary layout boxes, and derives the integer cell placements used
//! when lowering a named grid into the framework's regular `Grid`/`GridSpan`
//! view kinds.
//!
//! Nothing here caches pixels: assignments are keyed by area name, so the same
//! grid re-resolves exactly after a resize.

use crate::grid_named::{GridArea, GridError, NamedGrid, PlacedBounds, Rect};
use crate::layout::{LayoutError, LayoutTree};

use taffy::NodeId;

/// A grid item placement in 1-based grid lines, ready for `View::GridSpan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPlacement {
    pub column_start: u32,
    pub row_start: u32,
    pub columns: u32,
    pub rows: u32,
}

/// A named grid whose areas can be resolved to pixels or lowered to cells.
#[derive(Debug, Clone)]
pub struct NamedGridLayout {
    grid: NamedGrid,
    columns: u32,
    rows: u32,
}

fn close_to_integer(value: f64) -> bool {
    (value - value.round()).abs() <= 1.0e-9
}

impl NamedGridLayout {
    /// Builds a grid from named tracks.
    ///
    /// Weights are `fr`-like. Fractional weights are scaled to whole unit cells
    /// (the smallest power-of-two factor that makes every weight integral, up
    /// to 16) so every track becomes an integer number of equal Taffy columns;
    /// the normalized spans computed by `grid_named` stay identical under that
    /// uniform scaling. The total must stay within the framework's 1..=16
    /// grid-column limit so a lowered grid remains valid.
    pub fn new(rows: &[(&str, f64)], columns: &[(&str, f64)]) -> Result<Self, String> {
        fn units(
            tracks: &[(&str, f64)],
            axis: &str,
        ) -> Result<(Vec<crate::grid_named::Track>, u32), String> {
            if tracks.is_empty() {
                return Err(format!("{axis} named grid needs at least one track"));
            }
            let mut scale = 1u32;
            while scale < 16
                && tracks
                    .iter()
                    .any(|(_, weight)| !close_to_integer(weight * f64::from(scale)))
            {
                scale *= 2;
            }
            let mut total = 0u32;
            let mut named = Vec::with_capacity(tracks.len());
            for (name, weight) in tracks {
                let count = (weight * f64::from(scale)).round();
                if name.is_empty() || !count.is_finite() || count < 1.0 || count > 4096.0 {
                    return Err(format!("invalid {axis} track `{name}` weight {weight}"));
                }
                let count = count as u32;
                total = total
                    .checked_add(count)
                    .filter(|sum| *sum <= 16.max(if axis == "row" { 256 } else { 16 }))
                    .ok_or_else(|| format!("{axis} named grid exceeds the track limit"))?;
                named.push(crate::grid_named::Track::new(*name, count as f64));
            }
            Ok((named, total))
        }
        let (row_tracks, row_count) = units(rows, "row")?;
        let (col_tracks, col_count) = units(columns, "column")?;
        Ok(Self {
            grid: NamedGrid::new(row_tracks, col_tracks),
            columns: col_count,
            rows: row_count,
        })
    }

    /// Declares a named area spanning the inclusive named track range.
    pub fn define_area(
        &mut self,
        name: &str,
        row_first: &str,
        row_last: &str,
        col_first: &str,
        col_last: &str,
    ) -> Result<GridArea, GridError> {
        self.grid
            .define_area(name, row_first, row_last, col_first, col_last)
    }

    /// Assigns a widget to a named area. The assignment is viewport-independent.
    pub fn place(&mut self, widget: impl Into<String>, area: &str) -> Result<(), GridError> {
        self.grid.place(widget, area)
    }

    pub fn grid(&self) -> &NamedGrid {
        &self.grid
    }

    /// Number of equal columns in the lowered grid.
    pub fn columns(&self) -> u32 {
        self.columns
    }

    /// Number of rows spanned by the named row tracks.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Resolves every placed widget to real pixel bounds in a viewport.
    ///
    /// The free `grid_named::resolve_bounds` function does the geometry; this
    /// method pairs its output back with each widget's name-keyed placement.
    pub fn resolve(&self, width: f32, height: f32) -> Vec<PlacedBounds> {
        let viewport = Rect::new(
            0.0,
            0.0,
            f64::from(width.max(0.0)),
            f64::from(height.max(0.0)),
        );
        let bounds = crate::grid_named::resolve_bounds(viewport, self.grid.areas());
        self.grid
            .placements()
            .iter()
            .filter_map(|placement| {
                let area = bounds.iter().find(|bounds| bounds.name == placement.area)?;
                Some(PlacedBounds {
                    widget: placement.widget.clone(),
                    area: placement.area.clone(),
                    rect: area.rect,
                    row_span: area.row_span,
                    col_span: area.col_span,
                })
            })
            .collect()
    }

    /// Maps each placed widget to the integer grid lines of its named area.
    ///
    /// This is what lets a `View::named_grid` lowering use the framework's
    /// existing Taffy `Grid` + `GridSpan` path while the names, weights and
    /// spans still come from `grid_named`.
    pub fn cell_placements(&self) -> Vec<(String, CellPlacement)> {
        self.grid
            .placements()
            .iter()
            .filter_map(|placement| {
                let area = self.grid.area(&placement.area)?;
                let column_start = (area.col_span.start * f64::from(self.columns)).round() as u32;
                let column_end = (area.col_span.end * f64::from(self.columns)).round() as u32;
                let row_start = (area.row_span.start * f64::from(self.rows)).round() as u32;
                let row_end = (area.row_span.end * f64::from(self.rows)).round() as u32;
                Some((
                    placement.widget.clone(),
                    CellPlacement {
                        column_start: column_start.saturating_add(1),
                        row_start: row_start.saturating_add(1),
                        columns: column_end.saturating_sub(column_start).max(1),
                        rows: row_end.saturating_sub(row_start).max(1),
                    },
                ))
            })
            .collect()
    }

    /// Applies resolved rectangles to real Taffy nodes.
    ///
    /// `nodes` pairs the widget names used with [`Self::place`] with retained
    /// layout node IDs. After `layout.compute(root, width, height)` each node's
    /// [`crate::layout::LayoutBox`] is the pixel rectangle produced by
    /// `grid_named`, not a cached snapshot.
    pub fn apply(
        &self,
        layout: &mut LayoutTree,
        nodes: &[(String, NodeId)],
        width: f32,
        height: f32,
    ) -> Result<(), LayoutError> {
        for placed in self.resolve(width, height) {
            if let Some((_, node)) = nodes.iter().find(|(widget, _)| *widget == placed.widget) {
                layout.set_absolute_rect(
                    *node,
                    placed.rect.x as f32,
                    placed.rect.y as f32,
                    placed.rect.width as f32,
                    placed.rect.height as f32,
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{FlexStyle, LayoutSize, length};

    fn reference() -> NamedGridLayout {
        let mut grid = NamedGridLayout::new(
            &[("gutter", 1.0), ("content", 4.0), ("footer", 1.0)],
            &[("nav", 1.0), ("main", 3.0), ("aside", 1.0)],
        )
        .expect("reference tracks");
        grid.define_area("content", "content", "content", "main", "main")
            .unwrap();
        grid.define_area("header", "gutter", "gutter", "nav", "aside")
            .unwrap();
        grid.place("chart", "content").unwrap();
        grid.place("toolbar", "header").unwrap();
        grid
    }

    fn close(got: f64, want: f64, label: &str) {
        assert!(
            (got - want).abs() <= 1.0e-9,
            "{label}: got {got}, want {want}"
        );
    }

    #[test]
    fn named_areas_resolve_to_exact_pixel_rects() {
        let grid = reference();
        assert_eq!((grid.columns(), grid.rows()), (5, 6));
        let resolved = grid.resolve(1000.0, 600.0);
        assert_eq!(resolved.len(), 2);

        let chart = resolved.iter().find(|p| p.widget == "chart").unwrap();
        close(chart.rect.x, 200.0, "chart x");
        close(chart.rect.y, 100.0, "chart y");
        close(chart.rect.width, 600.0, "chart width (3 weighted columns)");
        close(chart.rect.height, 400.0, "chart height (4 weighted rows)");

        let toolbar = resolved.iter().find(|p| p.widget == "toolbar").unwrap();
        close(toolbar.rect.x, 0.0, "toolbar x");
        close(
            toolbar.rect.width,
            1000.0,
            "toolbar spans all three columns",
        );
        close(toolbar.rect.height, 100.0, "toolbar is one gutter row");
    }

    #[test]
    fn resolved_bounds_become_real_taffy_layout_boxes() {
        let mut layout = LayoutTree::new();
        let root = layout
            .new_leaf(FlexStyle {
                size: LayoutSize {
                    width: length(1000.0),
                    height: length(600.0),
                },
                ..FlexStyle::default()
            })
            .unwrap();
        let chart = layout.new_leaf(FlexStyle::default()).unwrap();
        let toolbar = layout.new_leaf(FlexStyle::default()).unwrap();
        layout
            .tree
            .set_children(root, &[chart, toolbar])
            .map_err(LayoutError::from)
            .unwrap();

        let grid = reference();
        grid.apply(
            &mut layout,
            &[("chart".to_owned(), chart), ("toolbar".to_owned(), toolbar)],
            1000.0,
            600.0,
        )
        .unwrap();
        layout.compute(root, 1000.0, 600.0).unwrap();

        let chart_box = layout.layout(chart).unwrap();
        assert_eq!(chart_box.location.x, 200.0);
        assert_eq!(chart_box.location.y, 100.0);
        assert_eq!(chart_box.size.width, 600.0);
        assert_eq!(chart_box.size.height, 400.0);
        let toolbar_box = layout.layout(toolbar).unwrap();
        assert_eq!(toolbar_box.location.x, 0.0);
        assert_eq!(toolbar_box.size.width, 1000.0);
        assert_eq!(toolbar_box.size.height, 100.0);
    }

    #[test]
    fn resize_re_resolves_without_changing_assignments() {
        let grid = reference();
        let before = grid.cell_placements();
        let big = grid.resolve(1000.0, 600.0);
        let small = grid.resolve(500.0, 300.0);
        let wide = grid.resolve(800.0, 900.0);
        assert_eq!(
            grid.cell_placements(),
            before,
            "placements are viewport-free"
        );

        for (a, b) in big.iter().zip(&small) {
            assert_eq!(a.widget, b.widget);
            assert_eq!(a.area, b.area);
            close(b.rect.x, a.rect.x * 0.5, "half x");
            close(b.rect.width, a.rect.width * 0.5, "half width");
        }
        let chart = wide.iter().find(|p| p.widget == "chart").unwrap();
        close(chart.rect.width, 480.0, "wide chart width");
        close(chart.rect.height, 600.0, "wide chart height");
    }

    #[test]
    fn cell_placements_match_the_named_spans() {
        let grid = reference();
        let cells = grid.cell_placements();
        let chart = cells
            .iter()
            .find(|(widget, _)| widget == "chart")
            .unwrap()
            .1;
        assert_eq!(
            chart,
            CellPlacement {
                column_start: 2,
                row_start: 2,
                columns: 3,
                rows: 4,
            }
        );
        let toolbar = cells
            .iter()
            .find(|(widget, _)| widget == "toolbar")
            .unwrap()
            .1;
        assert_eq!(
            toolbar,
            CellPlacement {
                column_start: 1,
                row_start: 1,
                columns: 5,
                rows: 1,
            }
        );
    }
}
