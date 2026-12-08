use super::super::*;

impl View {
    /// Sets scrollbar visibility on a `ScrollView` or `HorizontalScrollView` (#113).
    pub fn scrollbar(self, visibility: ScrollbarVisibility) -> Self {
        Self::ScrollbarPolicy {
            visibility,
            child: Box::new(self),
        }
    }

    /// Sets a one-shot horizontal scroll offset command on a
    /// `HorizontalScrollView` (clamped to `[0, max_offset]`, or `-1` for the
    /// right edge).
    pub fn scroll_to_x(self, offset: i64) -> Self {
        match self {
            Self::HorizontalScrollView {
                width, children, ..
            } => Self::HorizontalScrollView {
                width,
                scroll_to: Some(offset),
                children,
            },
            Self::HorizontalScrollViewSynced {
                width,
                id,
                children,
                ..
            } => Self::HorizontalScrollViewSynced {
                width,
                id,
                scroll_to: Some(offset),
                children,
            },
            other => other,
        }
    }
    /// Lowers a *named* grid into the regular `Grid` / `GridSpan` kinds used by
    /// the renderer, so named areas participate in the same real layout path as
    /// an ordinary `.ame` grid.
    ///
    /// `rows` / `columns` are `(track name, fr weight)` pairs; `areas` are
    /// `(name, first row, last row, first column, last column)` using the track
    /// names; `children` are `(area name, view)` pairs. The names, weights and
    /// spans are resolved by [`crate::grid_named`] (via
    /// [`crate::layout::named_grid`]); only the final integer cell placement is
    /// handed to Taffy. The resulting grid keeps the default `Grid` semantics.
    pub fn named_grid(
        rows: &[(&str, f64)],
        columns: &[(&str, f64)],
        areas: &[(&str, &str, &str, &str, &str)],
        children: Vec<(&str, View)>,
    ) -> Result<Self, String> {
        use crate::layout::named_grid::NamedGridLayout;

        let mut grid = NamedGridLayout::new(rows, columns)?;
        for (name, row_first, row_last, col_first, col_last) in areas {
            grid.define_area(name, row_first, row_last, col_first, col_last)
                .map_err(|error| error.to_string())?;
        }
        let widgets: Vec<String> = (0..children.len()).map(|index| format!("cell{index}")).collect();
        for (widget, (area, _)) in widgets.iter().zip(&children) {
            grid.place(widget.clone(), area)
                .map_err(|error| error.to_string())?;
        }
        let cells = grid.cell_placements();
        if grid.columns() > 16 || grid.rows() > 256 {
            return Err("named grid exceeds the supported grid dimensions".to_owned());
        }
        let lowered = children
            .into_iter()
            .zip(widgets)
            .map(|((_, view), widget)| {
                let cell = cells
                    .iter()
                    .find(|(name, _)| *name == widget)
                    .map(|(_, cell)| *cell)
                    .ok_or_else(|| "named area placement went missing".to_owned())?;
                if cell.column_start.saturating_add(cell.columns) > 17
                    || cell.row_start.saturating_add(cell.rows) > 257
                {
                    return Err("named area is outside the grid".to_owned());
                }
                Ok(View::GridSpan {
                    column: Some(cell.column_start),
                    row: Some(cell.row_start),
                    columns: cell.columns,
                    rows: cell.rows,
                    child: Box::new(view),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(View::Grid {
            columns: grid.columns(),
            spacing: 0,
            children: lowered,
        })
    }
}
