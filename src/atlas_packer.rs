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
            self.x as f32 / aw,
            self.y as f32 / ah,
            (self.x + self.width) as f32 / aw,
            (self.y + self.height) as f32 / ah,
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
            width: width.max(16),
            height: height.max(16),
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

    pub fn allocate(&mut self, w: u32, h: u32) -> Option<AtlasRect> {
        if w == 0 || h == 0 {
            return None;
        }
        let pw = w.checked_add(self.padding)?;
        let ph = h.checked_add(self.padding)?;
        if pw > self.width || ph > self.height {
            return None;
        }

        // Best-height-fit among existing shelves
        let mut best_idx = None;
        let mut best_waste = u32::MAX;
        for (idx, shelf) in self.shelves.iter().enumerate() {
            if shelf.height >= ph && shelf.next_x + pw <= self.width {
                let waste = shelf.height - ph;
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
            shelf.next_x += pw;
            self.allocated_area += u64::from(w) * u64::from(h);
            return Some(rect);
        }

        // Open a new shelf
        if self.used_y + ph > self.height {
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
        self.used_y += ph;
        self.allocated_area += u64::from(w) * u64::from(h);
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
        assert!(b.x >= a.x + a.width + 1);
        assert!(packer.occupancy() > 0.0);
        assert!(packer.allocate(200, 10).is_none());
    }
}
