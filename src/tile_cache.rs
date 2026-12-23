//! 2D tiled raster/PDF/map viewport cache with LRU eviction & parent fallback (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileKey {
    pub level: u8,
    pub tx: i32,
    pub ty: i32,
}

impl TileKey {
    pub fn parent(self) -> Option<Self> {
        if self.level == 0 {
            None
        } else {
            Some(Self {
                level: self.level - 1,
                tx: self.tx.div_euclid(2),
                ty: self.ty.div_euclid(2),
            })
        }
    }
}

#[derive(Debug, Clone)]
struct CacheEntry<T> {
    data: T,
    bytes: usize,
    last_used_frame: u64,
}

/// Byte-budgeted 2D tile cache supporting visible-tile enumeration and parent-level fallback.
#[derive(Debug, Clone)]
pub struct TileCache<T> {
    max_bytes: usize,
    used_bytes: usize,
    frame: u64,
    entries: HashMap<TileKey, CacheEntry<T>>,
}

impl<T> TileCache<T> {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(1024),
            used_bytes: 0,
            frame: 0,
            entries: HashMap::new(),
        }
    }

    pub fn advance_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn insert(&mut self, key: TileKey, data: T, bytes: usize) {
        if let Some(old) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old.bytes);
        }
        let cost = bytes.max(1);
        self.evict_until(self.max_bytes.saturating_sub(cost));
        self.entries.insert(
            key,
            CacheEntry {
                data,
                bytes: cost,
                last_used_frame: self.frame,
            },
        );
        self.used_bytes = self.used_bytes.saturating_add(cost);
    }

    pub fn get(&mut self, key: TileKey) -> Option<&T> {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_frame = self.frame;
            Some(&entry.data)
        } else {
            None
        }
    }

    /// Finds the exact tile or walks up parent mip levels so zooming never flashes blank.
    pub fn get_with_fallback(&mut self, key: TileKey) -> Option<(TileKey, &T)> {
        let mut cur = Some(key);
        let mut found = None;
        while let Some(k) = cur {
            if self.entries.contains_key(&k) {
                found = Some(k);
                break;
            }
            cur = k.parent();
        }
        let k = found?;
        let entry = self.entries.get_mut(&k)?;
        entry.last_used_frame = self.frame;
        Some((k, &entry.data))
    }

    fn evict_until(&mut self, target_bytes: usize) {
        while self.used_bytes > target_bytes && !self.entries.is_empty() {
            let oldest_key = self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used_frame)
                .map(|(k, _)| *k);
            let Some(k) = oldest_key else { break };
            if let Some(removed) = self.entries.remove(&k) {
                self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
            }
        }
    }
}

/// Enumerates visible tiles for a viewport rectangle `[x, y, w, h]` with optional overscan margin.
pub fn visible_tiles(
    level: u8,
    viewport: [f32; 4],
    tile_size_px: f32,
    overscan_tiles: i32,
) -> Vec<TileKey> {
    if !tile_size_px.is_finite() || !viewport.iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    let ts = tile_size_px.max(16.0);
    let pad = overscan_tiles.max(0);
    let x0 = ((viewport[0] / ts).floor() as i32).saturating_sub(pad);
    let y0 = ((viewport[1] / ts).floor() as i32).saturating_sub(pad);
    let x1 = (((viewport[0] + viewport[2].max(0.0)) / ts).floor() as i32).saturating_add(pad);
    let y1 = (((viewport[1] + viewport[3].max(0.0)) / ts).floor() as i32).saturating_add(pad);
    let mut out = Vec::new();
    for ty in y0..=y1 {
        for tx in x0..=x1 {
            out.push(TileKey { level, tx, ty });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_cache_evicts_lru_and_falls_back_to_parent() {
        let mut cache = TileCache::new(1024);
        let parent = TileKey {
            level: 1,
            tx: 1,
            ty: 2,
        };
        let child = TileKey {
            level: 2,
            tx: 3,
            ty: 5,
        };
        cache.insert(parent, "parent_tile", 600);
        cache.advance_frame();
        assert_eq!(
            cache.get_with_fallback(child),
            Some((parent, &"parent_tile"))
        );

        cache.advance_frame();
        cache.insert(
            TileKey {
                level: 1,
                tx: 9,
                ty: 9,
            },
            "new_tile",
            600,
        );
        assert!(cache.used_bytes() <= 1024);
        assert_eq!(cache.get(parent), None);

        let vis = visible_tiles(2, [0.0, 0.0, 512.0, 256.0], 256.0, 0);
        assert_eq!(vis.len(), 6);
    }

    #[test]
    fn visible_tiles_guards_non_finite_and_overscan_overflow() {
        assert!(visible_tiles(1, [f32::NAN, 0.0, 100.0, 100.0], 256.0, 0).is_empty());
        assert!(visible_tiles(1, [0.0, 0.0, 100.0, f32::INFINITY], 256.0, 0).is_empty());
        assert!(visible_tiles(1, [0.0, 0.0, 100.0, 100.0], f32::NAN, 0).is_empty());

        let mut cache = TileCache::new(1024);
        cache.insert(
            TileKey {
                level: 0,
                tx: 0,
                ty: 0,
            },
            "huge",
            usize::MAX,
        );
        assert_eq!(cache.used_bytes(), usize::MAX);
    }
}
