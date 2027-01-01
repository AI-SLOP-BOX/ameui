//! 2D shelf-based texture atlas bin packer for glyphs & thumbnails (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl AtlasRect {
    pub fn normalized_uv(self, atlas_w: u32, atlas_h: u32) -> [f32; 4] {
        let aw = (atlas_w.max(1)) as f32;
        let ah = (atlas_h.max(1)) as f32;
        [
            (self.x as f32 / aw).clamp(0.0, 1.0),
            (self.y as f32 / ah).clamp(0.0, 1.0),
            (self.x.saturating_add(self.width) as f32 / aw).clamp(0.0, 1.0),
            (self.y.saturating_add(self.height) as f32 / ah).clamp(0.0, 1.0),
        ]
    }

    /// Converts this atlas rectangle into [`vello::kurbo::Rect`].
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
}

impl From<AtlasRect> for vello::kurbo::Rect {
    fn from(rect: AtlasRect) -> Self {
        rect.to_kurbo()
    }
}

#[derive(Debug, Clone)]
struct Shelf {
    y: u32,
    height: u32,
    next_x: u32,
}

/// Deterministic shelf-first 2D bin packer with configurable padding.
#[derive(Debug, Clone)]
pub struct AtlasPacker {
    pub width: u32,
    pub height: u32,
    pub padding: u32,
    shelves: Vec<Shelf>,
    used_y: u32,
    allocated_area: u64,
}

impl AtlasPacker {
    pub fn new(width: u32, height: u32, padding: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            padding,
            shelves: Vec::new(),
            used_y: 0,
            allocated_area: 0,
        }
    }

    pub fn clear(&mut self) {
        self.shelves.clear();
        self.used_y = 0;
        self.allocated_area = 0;
    }

    pub fn occupancy(&self) -> f32 {
        let total = u64::from(self.width) * u64::from(self.height);
        (self.allocated_area as f64 / total as f64) as f32
    }

    /// Unused vertical space remaining below the last allocated shelf.
    pub fn remaining_height(&self) -> u32 {
        self.height.saturating_sub(self.used_y)
    }

    /// Number of shelves currently opened in the atlas.
    pub fn shelf_count(&self) -> usize {
        self.shelves.len()
    }

    /// Total pixel area allocated across all live entries.
    pub fn allocated_area(&self) -> u64 {
        self.allocated_area
    }

    pub fn allocate(&mut self, w: u32, h: u32) -> Option<AtlasRect> {
        if w == 0 || h == 0 {
            return None;
        }
        if w > self.width || h > self.height {
            return None;
        }
        let pw = w.saturating_add(self.padding);
        let ph = h.saturating_add(self.padding);

        // Best-height-fit among existing shelves
        let mut best_idx = None;
        let mut best_waste = u32::MAX;
        for (idx, shelf) in self.shelves.iter().enumerate() {
            if shelf.height >= h
                && shelf
                    .next_x
                    .checked_add(w)
                    .is_some_and(|end| end <= self.width)
            {
                let waste = shelf.height - h;
                if waste < best_waste {
                    best_waste = waste;
                    best_idx = Some(idx);
                }
            }
        }

        if let Some(idx) = best_idx {
            let shelf = &mut self.shelves[idx];
            let rect = AtlasRect {
                x: shelf.next_x,
                y: shelf.y,
                width: w,
                height: h,
            };
            shelf.next_x = shelf.next_x.saturating_add(w).saturating_add(self.padding);
            self.allocated_area = self
                .allocated_area
                .saturating_add(u64::from(w) * u64::from(h));
            return Some(rect);
        }

        // Open a new shelf
        let next_used_y = self.used_y.checked_add(ph)?;
        if self.used_y.checked_add(h)? > self.height {
            return None;
        }
        let rect = AtlasRect {
            x: 0,
            y: self.used_y,
            width: w,
            height: h,
        };
        self.shelves.push(Shelf {
            y: self.used_y,
            height: ph,
            next_x: pw,
        });
        self.used_y = next_used_y;
        self.allocated_area = self
            .allocated_area
            .saturating_add(u64::from(w) * u64::from(h));
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_packer_allocates_non_overlapping_rects_and_tracks_occupancy() {
        let mut packer = AtlasPacker::new(128, 128, 1);
        let a = packer.allocate(32, 24).unwrap();
        let b = packer.allocate(48, 24).unwrap();
        assert_eq!(a.y, b.y);
        assert!(b.x > a.x + a.width);
        assert!(packer.occupancy() > 0.0);
        assert!(packer.allocate(200, 10).is_none());
    }

    #[test]
    fn atlas_packer_handles_u32_overflow_without_wrapping() {
        let mut packer = AtlasPacker::new(u32::MAX, u32::MAX, 0);
        let first = packer.allocate(u32::MAX - 4, 16).unwrap();
        assert_eq!(first.x, 0);
        assert!(packer.allocate(16, 16).is_some()); // opens a new shelf, does not wrap next_x
        assert!(packer.allocate(u32::MAX, u32::MAX).is_none());

        let uv = AtlasRect {
            x: u32::MAX - 2,
            y: 0,
            width: 10,
            height: 10,
        }
        .normalized_uv(u32::MAX, u32::MAX);
        assert!(uv.iter().all(|v| v.is_finite()));
    }
}
