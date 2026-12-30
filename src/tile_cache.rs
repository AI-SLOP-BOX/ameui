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
    last_used_seq: u64,
}

/// Byte-budgeted 2D tile cache supporting visible-tile enumeration and parent-level fallback.
#[derive(Debug, Clone)]
pub struct TileCache<T> {
    max_bytes: usize,
    used_bytes: usize,
    frame: u64,
    use_seq: u64,
    entries: HashMap<TileKey, CacheEntry<T>>,
}

impl<T> TileCache<T> {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(1024),
            used_bytes: 0,
            frame: 0,
            use_seq: 0,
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
        let cost = bytes.max(1);
        if cost > self.max_bytes {
            // Never exceed the configured byte budget or evict unrelated
            // residents for an entry that can never fit (#1215).
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old.bytes);
        }
        self.evict_until(self.max_bytes.saturating_sub(cost));
        self.entries.insert(
            key,
            CacheEntry {
                data,
                bytes: cost,
                last_used_frame: self.frame,
                last_used_seq: {
                    self.use_seq += 1;
                    self.use_seq
                },
            },
        );
        self.used_bytes = self.used_bytes.saturating_add(cost);
    }

    pub fn get(&mut self, key: TileKey) -> Option<&T> {
        if let Some(entry) = self.entries.get_mut(&key) {
            self.use_seq += 1;
            entry.last_used_frame = self.frame;
            entry.last_used_seq = self.use_seq;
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
        self.use_seq += 1;
        let entry = self.entries.get_mut(&k)?;
        entry.last_used_frame = self.frame;
        entry.last_used_seq = self.use_seq;
        Some((k, &entry.data))
    }

    fn evict_until(&mut self, target_bytes: usize) {
        while self.used_bytes > target_bytes && !self.entries.is_empty() {
            let oldest_key = self
                .entries
                .iter()
                .min_by_key(|(_, v)| (v.last_used_frame, v.last_used_seq))
                .map(|(k, _)| *k);
            let Some(k) = oldest_key else { break };
            if let Some(removed) = self.entries.remove(&k) {
                self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
            }
        }
    }
}

/// Upper bound on the number of tiles one [`visible_tiles`] query may
/// enumerate. A finite but absurd viewport extent or overscan margin would
/// otherwise expand into billions of entries; such a request is rejected
/// (empty result) instead of allocating without bound.
pub const MAX_VISIBLE_TILES: usize = 4096;

/// Enumerates visible tiles for a viewport rectangle `[x, y, w, h]` with optional overscan margin.
/// Returns an empty list when the request would span more than
/// [`MAX_VISIBLE_TILES`] tiles.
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
    let w = viewport[2].max(0.0);
    let h = viewport[3].max(0.0);
    if (w == 0.0 || h == 0.0) && pad == 0 {
        return Vec::new();
    }
    let ts64 = f64::from(ts);
    let vx0 = f64::from(viewport[0]);
    let vy0 = f64::from(viewport[1]);
    let w64 = f64::from(w);
    let h64 = f64::from(h);
    let start_tx = (vx0 / ts64).floor() as i32;
    let start_ty = (vy0 / ts64).floor() as i32;
    let x0 = start_tx.saturating_sub(pad);
    let y0 = start_ty.saturating_sub(pad);
    let x1 = if w == 0.0 {
        start_tx.saturating_add(pad)
    } else {
        (((vx0 + w64) / ts64).ceil() as i32)
            .saturating_sub(1)
            .max(start_tx)
            .saturating_add(pad)
    };
    let y1 = if h == 0.0 {
        start_ty.saturating_add(pad)
    } else {
        (((vy0 + h64) / ts64).ceil() as i32)
            .saturating_sub(1)
            .max(start_ty)
            .saturating_add(pad)
    };
    let span_x = i64::from(x1) - i64::from(x0) + 1;
    let span_y = i64::from(y1) - i64::from(y0) + 1;
    let total = (span_x.max(0) as u128) * (span_y.max(0) as u128);
    if total == 0 || total > MAX_VISIBLE_TILES as u128 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(total as usize);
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
        assert_eq!(vis.len(), 2);
    }

    #[test]
    fn fallback_hit_refreshes_same_frame_lru_order() {
        let mut cache = TileCache::new(1024);
        let a = TileKey {
            level: 0,
            tx: 0,
            ty: 0,
        };
        let b = TileKey {
            level: 0,
            tx: 1,
            ty: 0,
        };
        let c = TileKey {
            level: 0,
            tx: 2,
            ty: 0,
        };
        cache.insert(a, "a", 512);
        cache.insert(b, "b", 512);
        assert_eq!(cache.get_with_fallback(a), Some((a, &"a")));
        cache.insert(c, "c", 512);
        assert!(
            cache.get(a).is_some(),
            "recently used fallback tile must survive"
        );
        assert!(
            cache.get(b).is_none(),
            "untouched same-frame tile must be evicted"
        );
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
        assert_eq!(cache.used_bytes(), 0);
    }

    #[test]
    fn oversized_insert_does_not_evict_existing_or_exceed_budget() {
        let mut c = TileCache::new(1024);
        let a = TileKey {
            level: 0,
            tx: 0,
            ty: 0,
        };
        let b = TileKey {
            level: 0,
            tx: 1,
            ty: 0,
        };
        c.insert(a, 1u8, 256);
        c.insert(b, 2u8, 2048);
        assert!(c.used_bytes() <= 1024);
        assert_eq!(c.used_bytes(), 256);
        assert_eq!(c.get(a), Some(&1));
        assert_eq!(c.get(b), None);
    }

    #[test]
    fn huge_viewport_extent_is_rejected_instead_of_enumerating_billions_of_tiles() {
        // A finite viewport wider than i32 tile coordinates used to loop
        // billions of times and grow the result vector without bound.
        assert!(visible_tiles(0, [-1.0e20, 0.0, 1.0e20, 256.0], 256.0, 0).is_empty());
        assert!(visible_tiles(0, [0.0, 0.0, 256.0, 256.0], 256.0, 1_000_000).is_empty());
        // Requests within the cap still enumerate normally.
        assert_eq!(
            visible_tiles(0, [0.0, 0.0, 256.0, 256.0], 256.0, 1).len(),
            9
        );
        assert_eq!(
            visible_tiles(0, [0.0, 0.0, 256.0 * 64.0, 256.0 * 64.0], 256.0, 0).len(),
            MAX_VISIBLE_TILES
        );
    }

    #[test]
    fn aligned_viewport_uses_half_open_tile_bounds() {
        assert_eq!(
            visible_tiles(0, [0.0, 0.0, 256.0, 256.0], 256.0, 0),
            vec![TileKey {
                level: 0,
                tx: 0,
                ty: 0
            }]
        );
        assert_eq!(
            visible_tiles(0, [-256.0, -256.0, 256.0, 256.0], 256.0, 0),
            vec![TileKey {
                level: 0,
                tx: -1,
                ty: -1
            }]
        );
        assert!(visible_tiles(0, [0.0, 0.0, 0.0, 256.0], 256.0, 0).is_empty());
        assert_eq!(
            visible_tiles(0, [0.0, 0.0, 256.0, 256.0], 256.0, 1).len(),
            9
        );
    }
}

#[cfg(test)]
mod same_frame_lru_tests {
    use super::*;

    #[test]
    fn same_frame_get_updates_lru_order() {
        let key = |tx| TileKey {
            level: 0,
            tx,
            ty: 0,
        };
        let mut c = TileCache::new(1024);
        c.insert(key(0), "a", 512);
        c.insert(key(1), "b", 512);
        assert_eq!(c.get(key(0)), Some(&"a"));
        c.insert(key(2), "c", 512);
        assert_eq!(c.get(key(0)), Some(&"a"));
        assert_eq!(c.get(key(1)), None);
    }
}
