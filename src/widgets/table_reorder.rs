//! REQ-503: renderer-side row reorder drag state using painted row bounds.

use super::*;

/// Live state of a row-reorder drag gesture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowReorderDrag {
    pub from: usize,
    pub to: usize,
    group: Option<u64>,
    /// Paint transform of the row that started the drag. Pointer coordinates
    /// are window-space, while row bounds are recorded in local layout space;
    /// hit-testing and the painted indicator must map between them.
    transform: vello::kurbo::Affine,
}

fn group_hash(group: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    group.hash(&mut hasher);
    hasher.finish()
}

impl WidgetRenderer {
    fn painted_rows(&self, group: Option<u64>) -> Vec<(f32, f32)> {
        let mut rows: Vec<(f32, f32)> = self
            .selection_bounds
            .iter()
            .filter(|bounds| group.is_none_or(|group| group_hash(&bounds.group) == group))
            .map(|bounds| (bounds.y, bounds.height))
            .collect();
        rows.sort_by(|left, right| left.0.total_cmp(&right.0));
        rows
    }

    /// Begin a reorder drag from the row under `(x, y)`.
    pub fn begin_row_reorder(&mut self, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some((group, transform)) = self
            .selection_bounds
            .iter()
            .rev()
            .find_map(|bounds| {
                let (local_x, local_y) =
                    super::hit_test::paint_local_point(bounds.paint_transform, f64::from(x), f64::from(y));
                (local_x >= f64::from(bounds.x)
                    && local_x <= f64::from(bounds.x + bounds.width)
                    && crate::table_reorder::row_at(local_y as f32, &[(bounds.y, bounds.height)])
                        .is_some())
                    .then(|| (group_hash(&bounds.group), bounds.paint_transform))
            })
        else {
            return false;
        };
        let (_, local_y) = super::hit_test::paint_local_point(transform, f64::from(x), f64::from(y));
        let rows = self.painted_rows(Some(group));
        let Some(from) = crate::table_reorder::row_at(local_y as f32, &rows) else {
            return false;
        };
        self.row_reorder = Some(RowReorderDrag {
            from,
            to: from,
            group: Some(group),
            transform,
        });
        self.invalidate_paint_cache();
        true
    }

    /// Update the drop index while dragging; returns the current drop index.
    pub fn update_row_reorder(&mut self, x: f32, y: f32) -> Option<usize> {
        let drag = self.row_reorder?;
        if !y.is_finite() {
            return Some(drag.to);
        }
        let (_, local_y) =
            super::hit_test::paint_local_point(drag.transform, f64::from(x), f64::from(y));
        if !local_y.is_finite() {
            return Some(drag.to);
        }
        let rows = self.painted_rows(drag.group);
        let to = crate::table_reorder::drop_index(local_y as f32, &rows);
        let mut changed = false;
        if let Some(drag) = self.row_reorder.as_mut() {
            changed = drag.to != to;
            drag.to = to;
        }
        if changed {
            self.invalidate_paint_cache();
        }
        self.row_reorder.map(|drag| drag.to)
    }

    /// End the gesture, returning `(from, to)` for the host to notify.
    pub fn end_row_reorder(&mut self) -> Option<(usize, usize)> {
        let result = self.row_reorder.take().map(|drag| (drag.from, drag.to));
        if result.is_some() {
            self.invalidate_paint_cache();
        }
        result
    }

    /// Horizontal span and Y of the insertion indicator for the active drag,
    /// ready to be painted as a thin line.
    pub fn row_reorder_indicator(&self) -> Option<(f32, f32, f32)> {
        let drag = self.row_reorder?;
        let rows = self.painted_rows(drag.group);
        let y = crate::table_reorder::indicator_y(&rows, drag.to);
        if !y.is_finite() {
            return None;
        }
        let group = drag.group;
        let in_group = |bounds: &&SelectionBounds| {
            group.is_none_or(|group| group_hash(&bounds.group) == group)
        };
        let left = self
            .selection_bounds
            .iter()
            .filter(in_group)
            .map(|b| b.x)
            .fold(f32::MAX, f32::min);
        let right = self
            .selection_bounds
            .iter()
            .filter(|bounds| in_group(bounds))
            .map(|b| b.x + b.width)
            .fold(f32::MIN, f32::max);
        if left > right {
            return None;
        }
        // The line is painted in window space at the identity transform, so
        // map the local span through the drag's paint transform.
        let left_point = drag
            .transform
            * vello::kurbo::Point::new(f64::from(left), f64::from(y));
        let right_point = drag
            .transform
            * vello::kurbo::Point::new(f64::from(right), f64::from(y));
        Some((
            left_point.x as f32,
            left_point.y as f32,
            right_point.x as f32,
        ))
    }
}

impl WidgetRenderer {
    /// Paint the insertion line for the active row-reorder gesture, if any.
    pub(crate) fn draw_row_reorder_indicator(&self, scene: &mut vello::Scene) {
        let Some((left, y, right)) = self.row_reorder_indicator() else {
            return;
        };
        use vello::kurbo::{Affine, Rect};
        use vello::peniko::Fill;
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            self.theme.accent,
            None,
            &Rect::new(
                f64::from(left),
                f64::from(y) - 1.0,
                f64::from(right),
                f64::from(y) + 1.0,
            ),
        );
    }
}
