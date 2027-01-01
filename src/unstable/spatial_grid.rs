//! Uniform spatial hash grid & minimap projection for infinite canvases (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpatialRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl SpatialRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width: width.max(0.0),
            height: height.max(0.0),
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        if self.width <= 0.0 || self.height <= 0.0 || other.width <= 0.0 || other.height <= 0.0 {
            return false;
        }
        self.x < other.x + other.width
            && self.x + self.width > other.x
            && self.y < other.y + other.height
            && self.y + self.height > other.y
    }

    /// Converts this rectangle into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        vello::kurbo::Rect::new(
            x0,
            y0,
            x0 + f64::from(self.width),
            y0 + f64::from(self.height),
        )
    }

    /// Creates a [`SpatialRect`] from [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(
            rect.x0 as f32,
            rect.y0 as f32,
            rect.width() as f32,
            rect.height() as f32,
        )
    }
}

impl From<SpatialRect> for vello::kurbo::Rect {
    fn from(rect: SpatialRect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for SpatialRect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// 2D uniform-cell spatial hash index for fast viewport culling and marquee selection.
#[derive(Debug, Clone)]
pub struct SpatialHashGrid<T: Copy + Eq + std::hash::Hash> {
    cell_size: f32,
    cells: HashMap<(i32, i32), Vec<T>>,
    oversized: Vec<T>,
    items: HashMap<T, SpatialRect>,
}

const MAX_CELLS_PER_ITEM: i64 = 4096;

impl<T: Copy + Eq + std::hash::Hash> SpatialHashGrid<T> {
    pub fn new(cell_size: f32) -> Self {
        let cell_size = if cell_size.is_finite() {
            cell_size.max(16.0)
        } else {
            16.0
        };
        Self {
            cell_size,
            cells: HashMap::new(),
            oversized: Vec::new(),
            items: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.cells.clear();
        self.oversized.clear();
        self.items.clear();
    }

    pub fn insert(&mut self, id: T, rect: SpatialRect) {
        self.remove(id);
        if !rect_has_finite_bounds(rect) {
            return;
        }
        self.items.insert(id, rect);
        let (x0, y0, x1, y1) = self.cell_span(rect);
        if Self::cell_count(x0, y0, x1, y1) > MAX_CELLS_PER_ITEM {
            self.oversized.push(id);
            return;
        }
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                self.cells.entry((cx, cy)).or_default().push(id);
            }
        }
    }

    pub fn remove(&mut self, id: T) -> bool {
        let Some(rect) = self.items.remove(&id) else {
            return false;
        };
        let (x0, y0, x1, y1) = self.cell_span(rect);
        if Self::cell_count(x0, y0, x1, y1) > MAX_CELLS_PER_ITEM {
            self.oversized.retain(|&entry| entry != id);
            return true;
        }
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                if let Some(bucket) = self.cells.get_mut(&(cx, cy)) {
                    bucket.retain(|&entry| entry != id);
                    if bucket.is_empty() {
                        self.cells.remove(&(cx, cy));
                    }
                }
            }
        }
        true
    }

    pub fn query_rect(&self, region: SpatialRect) -> Vec<T> {
        if !rect_has_finite_bounds(region) {
            return Vec::new();
        }
        let (x0, y0, x1, y1) = self.cell_span(region);
        if Self::cell_count(x0, y0, x1, y1) > MAX_CELLS_PER_ITEM {
            return self
                .items
                .iter()
                .filter(|(_, rect)| rect.intersects(region))
                .map(|(&id, _)| id)
                .collect();
        }
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for &id in &self.oversized {
            if self
                .items
                .get(&id)
                .is_some_and(|rect| rect.intersects(region))
            {
                out.push(id);
            }
        }
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let Some(bucket) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                for &id in bucket {
                    if seen.insert(id)
                        && let Some(&rect) = self.items.get(&id)
                        && rect.intersects(region)
                    {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    pub fn world_bounds(&self) -> Option<SpatialRect> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for rect in self.items.values() {
            min_x = min_x.min(rect.x);
            min_y = min_y.min(rect.y);
            max_x = max_x.max(rect.x + rect.width);
            max_y = max_y.max(rect.y + rect.height);
        }
        if min_x.is_finite() {
            Some(SpatialRect::new(min_x, min_y, max_x - min_x, max_y - min_y))
        } else {
            None
        }
    }

    fn cell_count(x0: i32, y0: i32, x1: i32, y1: i32) -> i64 {
        let columns = i64::from(x1) - i64::from(x0) + 1;
        let rows = i64::from(y1) - i64::from(y0) + 1;
        columns.max(0).saturating_mul(rows.max(0))
    }

    fn cell_span(&self, rect: SpatialRect) -> (i32, i32, i32, i32) {
        let inv = 1.0 / self.cell_size;
        let cell = |value: f32| {
            if value.is_finite() {
                (value * inv)
                    .floor()
                    .clamp(i32::MIN as f32, i32::MAX as f32) as i32
            } else {
                0
            }
        };
        let x0 = cell(rect.x);
        let y0 = cell(rect.y);
        let x1 = cell(rect.x + rect.width);
        let y1 = cell(rect.y + rect.height);
        (x0, y0, x1, y1)
    }
}

fn rect_has_finite_bounds(rect: SpatialRect) -> bool {
    rect.x.is_finite()
        && rect.y.is_finite()
        && rect.width.is_finite()
        && rect.height.is_finite()
        && (rect.x + rect.width).is_finite()
        && (rect.y + rect.height).is_finite()
}

/// Projects a world-space rect into minimap-local coordinates.
pub fn project_to_minimap(
    world_bounds: SpatialRect,
    target: SpatialRect,
    minimap_size: [f32; 2],
) -> SpatialRect {
    if world_bounds.width <= 0.0 || world_bounds.height <= 0.0 {
        return SpatialRect::new(0.0, 0.0, 0.0, 0.0);
    }
    let scale = (minimap_size[0] / world_bounds.width)
        .min(minimap_size[1] / world_bounds.height)
        .max(0.0);
    SpatialRect::new(
        (target.x - world_bounds.x) * scale,
        (target.y - world_bounds.y) * scale,
        target.width * scale,
        target.height * scale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_rects_do_not_iterate_or_register_cells() {
        let mut grid = SpatialHashGrid::new(100.0);
        grid.insert(1_u64, SpatialRect::new(f32::INFINITY, 0.0, 10.0, 10.0));
        grid.insert(2_u64, SpatialRect::new(0.0, f32::NAN, 10.0, 10.0));
        assert!(grid.cells.is_empty());
        assert!(grid.items.is_empty());
        assert!(
            grid.query_rect(SpatialRect::new(f32::NEG_INFINITY, 0.0, 10.0, 10.0))
                .is_empty()
        );
    }

    #[test]
    fn huge_rects_and_queries_do_not_enumerate_unbounded_cells() {
        let mut grid = SpatialHashGrid::new(64.0);
        grid.insert(1u64, SpatialRect::new(0.0, 0.0, 1.0e9, 1.0e9));
        assert_eq!(
            grid.query_rect(SpatialRect::new(50.0, 50.0, 1.0, 1.0)),
            vec![1]
        );
        grid.insert(2u64, SpatialRect::new(10.0, 10.0, 20.0, 20.0));
        let all = grid.query_rect(SpatialRect::new(0.0, 0.0, 1.0e8, 1.0e8));
        assert_eq!(all.len(), 2);
        assert!(grid.remove(1));
        assert_eq!(
            grid.query_rect(SpatialRect::new(0.0, 0.0, 1.0e8, 1.0e8)),
            vec![2]
        );
        assert!(
            grid.query_rect(SpatialRect::new(500.0, 500.0, 1.0, 1.0))
                .is_empty()
        );
    }

    #[test]
    fn spatial_grid_queries_and_minimap_projects_accurately() {
        let mut grid = SpatialHashGrid::new(100.0);
        grid.insert(1_u64, SpatialRect::new(10.0, 10.0, 50.0, 40.0));
        grid.insert(2_u64, SpatialRect::new(500.0, 500.0, 80.0, 80.0));

        let hits = grid.query_rect(SpatialRect::new(0.0, 0.0, 120.0, 120.0));
        assert_eq!(hits, vec![1]);

        let wb = grid.world_bounds().unwrap();
        let proj = project_to_minimap(wb, SpatialRect::new(10.0, 10.0, 50.0, 40.0), [100.0, 100.0]);
        assert!((proj.x - 0.0).abs() < 1e-4);
        assert!(proj.width > 0.0);
    }
}

#[cfg(test)]
mod zero_area_tests {
    use super::*;

    #[test]
    fn zero_area_rects_do_not_intersect() {
        let mut grid = SpatialHashGrid::new(32.0);
        grid.insert(1, SpatialRect::new(20.0, 20.0, 0.0, 10.0));
        assert!(
            grid.query_rect(SpatialRect::new(0.0, 0.0, 100.0, 100.0))
                .is_empty()
        );
    }
}
