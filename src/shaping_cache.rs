//! REQ-019: pure text-shaping cache identity + bounded LRU + prewarm order.
//!
//! Text measurement/shaping is expensive for large `TextArea` content, so the
//! result of a shape (text + font size + family + wrap width) is worth reusing.
//! This module is the *policy* half of that story: a compact [`ShapeKey`], a
//! bounded [`ShapingCache`] with hit/miss accounting, and a deterministic
//! [`prewarm_order`] that shapes the most impactful views first.
//!
//! It performs **no shaping, no font parsing, no GPU, no widget/layout and no
//! async scheduling** of its own. Hosts feed it a shaped value of their choice
//! (`V`, e.g. a paragraph/layout object) and the keys this module computes.
//! Keeping the slice `std`-only makes cache reuse, eviction and prewarm order
//! directly pin-able without inheriting a Vello/Parley dependency.

use std::collections::HashMap;

/// FNV-1a 64-bit offset basis and prime (public-domain constants). A fixed hash
/// keeps [`ShapeKey::text_hash`] stable across processes/targets; the cache does
/// not depend on a particular `std` hasher seed.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Font sizes are quantized to 1/64 logical pixel so an `f32` size can live in
/// an `Eq + Hash` key without float equality surprises. Non-finite / non-positive
/// sizes collapse to 0 (an explicit "unset" bucket).
fn quantize_font_size(size: f32) -> u32 {
    if !size.is_finite() || size <= 0.0 {
        0
    } else {
        (size * 64.0).round() as u32
    }
}

/// Identity of one shaping result: the *hash* of the text (never the full text,
/// so large `TextArea` content does not get duplicated into every cache key),
/// the quantized font size, the hash of the font family name and the wrap width.
///
/// Two keys are equal exactly when all four inputs are equal, so changing any
/// one of text / size / family / width produces a distinct cache entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeKey {
    pub text_hash: u64,
    pub font_size: u32,
    pub family_hash: u64,
    pub width: u32,
}

impl ShapeKey {
    /// Build a key from human inputs. `font_size` is in logical pixels and is
    /// quantized to 1/64 px; `width` is the wrap width in logical pixels.
    pub fn new(text: &str, font_size: f32, family: &str, width: u32) -> Self {
        Self {
            text_hash: fnv1a(text.as_bytes()),
            font_size: quantize_font_size(font_size),
            family_hash: fnv1a(family.as_bytes()),
            width,
        }
    }

    /// Build a key from already-computed hashes (useful for hosts that intern
    /// text/family ids and want to avoid re-hashing).
    pub const fn from_hashes(text_hash: u64, font_size: u32, family_hash: u64, width: u32) -> Self {
        Self {
            text_hash,
            font_size,
            family_hash,
            width,
        }
    }
}

/// Cumulative counters for one [`ShapingCache`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub inserts: u64,
}

impl CacheStats {
    /// Total lookups (`get` calls), hits + misses.
    pub fn lookups(self) -> u64 {
        self.hits.saturating_add(self.misses)
    }

    /// Hit ratio in `[0.0, 1.0]`; an empty history reports `0.0`.
    pub fn hit_rate(self) -> f64 {
        let lookups = self.lookups();
        if lookups == 0 {
            0.0
        } else {
            self.hits as f64 / lookups as f64
        }
    }
}

/// One resident: the caller-owned shaped value plus its last-use stamp.
struct Entry<V> {
    value: V,
    used_at: u64,
}

/// A bounded least-recently-used cache of shaped values keyed by [`ShapeKey`].
///
/// `get` refreshes recency and counts a hit/miss; `insert` refreshes recency and,
/// when full, evicts the least recently used resident. A monotonically
/// increasing clock makes recency stamps unique, so eviction ties do not occur.
/// All counters are saturating and wrap-free in practice.
pub struct ShapingCache<V> {
    entries: HashMap<ShapeKey, Entry<V>>,
    clock: u64,
    capacity: usize,
    stats: CacheStats,
}

impl<V> ShapingCache<V> {
    /// Create a cache holding at most `capacity` entries. A capacity of 0 stores
    /// nothing and hands inserted values straight back to the caller.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            clock: 0,
            capacity,
            stats: CacheStats::default(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up `key`, refreshing its recency on a hit. Counts exactly one hit or
    /// miss. A miss leaves the cache contents untouched.
    pub fn get(&mut self, key: &ShapeKey) -> Option<&V> {
        if !self.entries.contains_key(key) {
            self.stats.misses = self.stats.misses.saturating_add(1);
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(key) {
            entry.used_at = self.clock;
        }
        self.stats.hits = self.stats.hits.saturating_add(1);
        self.entries.get(key).map(|entry| &entry.value)
    }

    /// Read a value without refreshing recency or touching the statistics.
    pub fn peek(&self, key: &ShapeKey) -> Option<&V> {
        self.entries.get(key).map(|entry| &entry.value)
    }

    /// Insert (or replace) a value, refreshing its recency. When at capacity
    /// and inserting a new key, the least recently used resident is evicted.
    /// Returns the replaced value, or the incoming value when `capacity == 0`.
    pub fn insert(&mut self, key: ShapeKey, value: V) -> Option<V> {
        self.stats.inserts = self.stats.inserts.saturating_add(1);
        if self.capacity == 0 {
            self.stats.evictions = self.stats.evictions.saturating_add(1);
            return Some(value);
        }

        let replacing = self.entries.remove(&key);
        if replacing.is_none() && self.entries.len() >= self.capacity {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.used_at)
                .map(|(key, _)| *key);
            if let Some(victim) = victim {
                self.entries.remove(&victim);
                self.stats.evictions = self.stats.evictions.saturating_add(1);
            }
        }

        self.clock = self.clock.wrapping_add(1);
        self.entries.insert(
            key,
            Entry {
                value,
                used_at: self.clock,
            },
        );
        replacing.map(|entry| entry.value)
    }

    pub fn stats(&self) -> CacheStats {
        self.stats
    }

    /// Drop all residents. Statistics are cumulative and are *not* reset.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Reset the cumulative counters (residents are kept).
    pub fn reset_stats(&mut self) {
        self.stats = CacheStats::default();
    }
}

/// A view participating in prewarming. Hosts build these from their view tree;
/// the module deliberately does not depend on `crate::view::View`.
#[derive(Debug, Clone, PartialEq)]
pub struct PrewarmView {
    /// Stable identity used as the final deterministic tiebreaker.
    pub id: u64,
    pub text: String,
    pub font_size: f32,
    pub family: String,
    pub wrap_width: u32,
    /// Local `[x0, y0, x1, y1]` rectangle; its area drives "largest first".
    pub bounds: [f32; 4],
    pub visible: bool,
}

impl PrewarmView {
    pub fn new(
        id: u64,
        text: impl Into<String>,
        font_size: f32,
        family: impl Into<String>,
        wrap_width: u32,
        bounds: [f32; 4],
        visible: bool,
    ) -> Self {
        Self {
            id,
            text: text.into(),
            font_size,
            family: family.into(),
            wrap_width,
            bounds,
            visible,
        }
    }

    /// Non-negative clamped `bounds` area in squared logical pixels.
    pub fn area(&self) -> u64 {
        let width = (self.bounds[2] - self.bounds[0]).max(0.0);
        let height = (self.bounds[3] - self.bounds[1]).max(0.0);
        (width * height).round().max(0.0) as u64
    }

    pub fn shape_key(&self) -> ShapeKey {
        ShapeKey::new(&self.text, self.font_size, &self.family, self.wrap_width)
    }
}

/// Indices into `views` in deterministic prewarm order: visible views first,
/// then larger areas first, then ascending `id`, then ascending input index.
///
/// Sorting by index last makes the order stable even for duplicate `id`s, so
/// prewarming is reproducible on every run regardless of hash-map iteration.
pub fn prewarm_indices(views: &[PrewarmView]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..views.len()).collect();
    indices.sort_by(|&a, &b| {
        let a_view = &views[a];
        let b_view = &views[b];
        b_view
            .visible
            .cmp(&a_view.visible)
            .then_with(|| b_view.area().cmp(&a_view.area()))
            .then_with(|| a_view.id.cmp(&b_view.id))
            .then_with(|| a.cmp(&b))
    });
    indices
}

/// [`ShapeKey`]s in deterministic prewarm order (see [`prewarm_indices`]).
/// Feed these to a [`ShapingCache`] in order to warm the largest/first-visible
/// text first.
pub fn prewarm_order(views: &[PrewarmView]) -> Vec<ShapeKey> {
    prewarm_indices(views)
        .into_iter()
        .map(|index| views[index].shape_key())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str, size: f32, family: &str, width: u32) -> ShapeKey {
        ShapeKey::new(text, size, family, width)
    }

    #[test]
    fn shape_key_stable_and_distinguishes_every_field() {
        let base = key("Hello", 16.0, "Sans", 200);
        assert_eq!(base, key("Hello", 16.0, "Sans", 200));

        // Hash-based identity: no full text is stored in the key.
        assert_ne!(base.text_hash, 0);
        assert_ne!(base.text_hash, fnv1a(b"Goodbye"));

        // Each field change yields a distinct key.
        assert_ne!(base, key("Goodbye", 16.0, "Sans", 200));
        assert_ne!(base, key("Hello", 17.0, "Sans", 200));
        assert_ne!(base, key("Hello", 16.0, "Serif", 200));
        assert_ne!(base, key("Hello", 16.0, "Sans", 240));

        // Font size is quantized: sub-1/64-px differences collapse, and
        // non-finite sizes share a bucket.
        assert_eq!(
            key("Hello", 16.0, "Sans", 200),
            key("Hello", 16.001, "Sans", 200)
        );
        assert_eq!(key("x", f32::NAN, "Sans", 10), key("x", 0.0, "Sans", 10));

        assert_eq!(
            ShapeKey::from_hashes(1, 2, 3, 4),
            ShapeKey::from_hashes(1, 2, 3, 4)
        );
    }

    #[test]
    fn cache_reuses_entry_and_counts_hits_and_misses() {
        let mut cache = ShapingCache::new(4);
        let k = key("long text", 16.0, "Sans", 320);
        assert!(cache.get(&k).is_none());
        assert_eq!(
            cache.stats(),
            CacheStats {
                misses: 1,
                ..Default::default()
            }
        );

        assert!(cache.insert(k, String::from("shaped")).is_none());
        assert_eq!(cache.get(&k).map(String::as_str), Some("shaped"));
        // A second hit; peek does not affect recency/stats.
        assert_eq!(cache.get(&k).map(String::as_str), Some("shaped"));
        assert_eq!(cache.peek(&k).map(String::as_str), Some("shaped"));
        assert_eq!(cache.get(&key("missing", 16.0, "Sans", 320)), None);

        let stats = cache.stats();
        assert_eq!((stats.hits, stats.misses, stats.inserts), (2, 2, 1));
        assert_eq!(stats.lookups(), 4);
        assert!((stats.hit_rate() - 0.5).abs() < f64::EPSILON);

        // Replacing an existing key returns the old value without evicting.
        let old = cache.insert(k, String::from("shaped-v2"));
        assert_eq!(old.as_deref(), Some("shaped"));
        assert_eq!(cache.stats().evictions, 0);
        assert_eq!(cache.get(&k).map(String::as_str), Some("shaped-v2"));

        cache.reset_stats();
        assert_eq!(cache.stats(), CacheStats::default());
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn lru_eviction_drops_least_recently_used_entry() {
        let mut cache = ShapingCache::new(2);
        let a = key("a", 16.0, "Sans", 100);
        let b = key("b", 16.0, "Sans", 100);
        let c = key("c", 16.0, "Sans", 100);

        cache.insert(a, 1);
        cache.insert(b, 2);
        // Touch `a` so `b` becomes the least recently used resident.
        assert_eq!(cache.get(&a), Some(&1));
        assert!(cache.insert(c, 3).is_none());

        // Without recency refresh `a` would have been evicted; pin that `b` is.
        assert_eq!(cache.peek(&a), Some(&1));
        assert_eq!(cache.peek(&b), None);
        assert_eq!(cache.peek(&c), Some(&3));
        assert_eq!(cache.stats().evictions, 1);
        assert_eq!(cache.len(), 2);

        // A zero-capacity cache stores nothing and returns the value back.
        let mut zero = ShapingCache::new(0);
        assert_eq!(zero.insert(a, 9), Some(9));
        assert!(zero.is_empty());
        assert_eq!(zero.stats().evictions, 1);
    }

    #[test]
    fn prewarm_order_is_visible_then_largest_then_stable() {
        let views = [
            PrewarmView::new(
                1,
                "hidden-huge",
                16.0,
                "Sans",
                100,
                [0.0, 0.0, 1000.0, 1000.0],
                false,
            ),
            PrewarmView::new(
                2,
                "visible-small",
                16.0,
                "Sans",
                100,
                [0.0, 0.0, 10.0, 10.0],
                true,
            ),
            PrewarmView::new(
                3,
                "visible-large",
                16.0,
                "Sans",
                100,
                [0.0, 0.0, 100.0, 100.0],
                true,
            ),
            PrewarmView::new(
                4,
                "hidden-small",
                16.0,
                "Sans",
                100,
                [0.0, 0.0, 5.0, 5.0],
                false,
            ),
        ];

        // Visible first, then by descending area; hidden ones keep the same
        // relative order and always trail the visible ones.
        assert_eq!(prewarm_indices(&views), vec![2, 1, 0, 3]);
        let expected = vec![
            views[2].shape_key(),
            views[1].shape_key(),
            views[0].shape_key(),
            views[3].shape_key(),
        ];
        assert_eq!(prewarm_order(&views), expected);

        // Deterministic across repeated calls, independent of view insertion
        // order only up to the explicit id tiebreaker.
        assert_eq!(prewarm_order(&views), prewarm_order(&views));

        // Equal ids fall back to input index (stable sort).
        let tied = [
            PrewarmView::new(7, "first", 16.0, "Sans", 100, [0.0, 0.0, 50.0, 50.0], true),
            PrewarmView::new(7, "second", 16.0, "Sans", 100, [0.0, 0.0, 50.0, 50.0], true),
        ];
        assert_eq!(prewarm_indices(&tied), vec![0, 1]);

        // Degenerate bounds never produce a negative area.
        assert_eq!(
            PrewarmView::new(0, "x", 16.0, "Sans", 10, [10.0, 10.0, 0.0, 0.0], true).area(),
            0
        );
    }
}
