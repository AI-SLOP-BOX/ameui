//! REQ-701: 2D virtualized grid viewport windowing for spreadsheets, DB viewers, and log tables.

use std::ops::Range;

/// Uniform-cell 2D virtual grid specification with optional pinned headers/columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualGridSpec {
    pub row_count: usize,
    pub col_count: usize,
    pub row_height: f32,
    pub col_width: f32,
    pub header_rows: usize,
    pub pinned_left_cols: usize,
}

/// Visible row/column ranges and total scrollable extent for a 2D virtual grid.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualGridWindow {
    pub pinned_rows: Range<usize>,
    pub pinned_cols: Range<usize>,
    pub visible_rows: Range<usize>,
    pub visible_cols: Range<usize>,
    pub total_width: f32,
    pub total_height: f32,
}

fn sanitize_extent(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}

fn sanitize_scroll(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

impl VirtualGridSpec {
    pub fn total_size(&self) -> (f32, f32) {
        let row_h = sanitize_extent(self.row_height);
        let col_w = sanitize_extent(self.col_width);
        let w = self.col_count as f32 * col_w;
        let h = self.row_count as f32 * row_h;
        (
            if w.is_finite() { w } else { f32::MAX },
            if h.is_finite() { h } else { f32::MAX },
        )
    }

    pub fn window(
        &self,
        scroll_x: f32,
        scroll_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        overscan_rows: usize,
        overscan_cols: usize,
    ) -> VirtualGridWindow {
        let row_h = sanitize_extent(self.row_height);
        let col_w = sanitize_extent(self.col_width);
        let sx = sanitize_scroll(scroll_x);
        let sy = sanitize_scroll(scroll_y);
        let vw = sanitize_scroll(viewport_width);
        let vh = sanitize_scroll(viewport_height);

        let pinned_rows_end = self.header_rows.min(self.row_count);
        let pinned_cols_end = self.pinned_left_cols.min(self.col_count);

        let (first_row, last_row) = if vh == 0.0 && overscan_rows == 0 {
            (0, 0)
        } else {
            let first = ((sy / row_h).floor() as usize)
                .max(pinned_rows_end)
                .saturating_sub(overscan_rows)
                .max(pinned_rows_end)
                .min(self.row_count);
            let last = (((sy + vh) / row_h).ceil() as usize)
                .saturating_add(overscan_rows)
                .max(first)
                .min(self.row_count);
            (first, last)
        };

        let (first_col, last_col) = if vw == 0.0 && overscan_cols == 0 {
            (0, 0)
        } else {
            let first = ((sx / col_w).floor() as usize)
                .max(pinned_cols_end)
                .saturating_sub(overscan_cols)
                .max(pinned_cols_end)
                .min(self.col_count);
            let last = (((sx + vw) / col_w).ceil() as usize)
                .saturating_add(overscan_cols)
                .max(first)
                .min(self.col_count);
            (first, last)
        };

        let (total_width, total_height) = self.total_size();
        VirtualGridWindow {
            pinned_rows: 0..pinned_rows_end,
            pinned_cols: 0..pinned_cols_end,
            visible_rows: first_row..last_row,
            visible_cols: first_col..last_col,
            total_width,
            total_height,
        }
    }

    pub fn cell_rect(&self, row: usize, col: usize) -> Option<[f32; 4]> {
        if row >= self.row_count || col >= self.col_count {
            return None;
        }
        let row_h = sanitize_extent(self.row_height);
        let col_w = sanitize_extent(self.col_width);
        let x = (col as f64 * f64::from(col_w))
            .min(f64::from(f32::MAX)) as f32;
        let y = (row as f64 * f64::from(row_h))
            .min(f64::from(f32::MAX)) as f32;
        Some([x, y, col_w, row_h])
    }

    pub fn hit_test_cell(&self, content_x: f32, content_y: f32) -> Option<(usize, usize)> {
        if !content_x.is_finite() || !content_y.is_finite() || content_x < 0.0 || content_y < 0.0 {
            return None;
        }
        let row_h = sanitize_extent(self.row_height);
        let col_w = sanitize_extent(self.col_width);
        let row = (content_y / row_h).floor() as usize;
        let col = (content_x / col_w).floor() as usize;
        (row < self.row_count && col < self.col_count).then_some((row, col))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_grid_computes_2d_window_pinned_slices_and_hit_testing() {
        let spec = VirtualGridSpec {
            row_count: 10_000,
            col_count: 500,
            row_height: 24.0,
            col_width: 100.0,
            header_rows: 1,
            pinned_left_cols: 2,
        };
        let win = spec.window(550.0, 240.0, 400.0, 120.0, 1, 1);
        assert_eq!(win.pinned_rows, 0..1);
        assert_eq!(win.pinned_cols, 0..2);
        assert_eq!(win.visible_rows, 9..16);
        assert_eq!(win.visible_cols, 4..11);
        assert_eq!(win.total_width, 50_000.0);
        assert_eq!(win.total_height, 240_000.0);

        assert_eq!(spec.cell_rect(2, 3), Some([300.0, 48.0, 100.0, 24.0]));
        assert_eq!(spec.cell_rect(10_000, 0), None);
        assert_eq!(spec.hit_test_cell(350.0, 50.0), Some((2, 3)));
        assert_eq!(spec.hit_test_cell(-1.0, 10.0), None);
    }

    #[test]
    fn zero_or_non_finite_viewport_returns_empty_ranges_without_overscan() {
        let g = VirtualGridSpec {
            row_count: 100,
            col_count: 100,
            row_height: 20.0,
            col_width: 20.0,
            header_rows: 0,
            pinned_left_cols: 0,
        };
        let w = g.window(5.0, 5.0, 0.0, 0.0, 0, 0);
        assert!(w.visible_rows.is_empty() && w.visible_cols.is_empty());
        let w_nan = g.window(5.0, 5.0, f32::NAN, f32::INFINITY, 0, 0);
        assert!(w_nan.visible_rows.is_empty() && w_nan.visible_cols.is_empty());
    }
}
