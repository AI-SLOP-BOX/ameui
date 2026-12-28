//! REQ-386: pure GPU offscreen-cache composition policy for immutable subtrees.
//!
//! A `static { ... }` subtree is immutable for as long as its content fingerprint
//! is unchanged. A renderer can therefore bake it once into an offscreen texture
//! and reuse that texture across frames until the fingerprint changes. This
//! module is the std-only *policy* half of that contract: it decides when a
//! baked texture is still valid, tracks recency for LRU eviction, and accounts
//! for the bytes retained. It performs **no wgpu/Vello calls, no render-to-
//! texture, and no real GPU texture allocation** — [`TextureId`] is an opaque
//! caller-owned handle, not a live GPU resource.
//!
//! The identity of a subtree is a [`SubtreeKey`]: a stable scope/path plus a
//! deterministic 128-bit fingerprint of the immutable content. Two builds with
//! identical scope and content produce identical keys (so a [`lookup`] hits);
//! changing any content field changes the fingerprint (so the old baked texture
//! is no longer addressable). The scope is hierarchical (`"root/sidebar"`), so
//! [`OffscreenCache::invalidate`] can drop a whole branch with one prefix call
//! when an ancestor is known to have changed.
//!
//! Recency is measured in frames: each entry records the frame in which it was
//! last inserted or looked up, and an internal tie-breaker orders accesses that
//! happen within one frame. Admitting a new texture evicts the least-recently
//! used entries until the byte cap is satisfied. Hits, misses, evictions and
//! invalidations are counted and exposed through [`CacheStats`].
//!
//! Honest scope note: the `static {}` -> bake pass and retained-subtree diff
//! re-baking are still pending in the renderer. The real GPU half of the bake
//! contract lives in [`render`], which composes this pure policy with the
//! engine's `render_to_texture` primitive; no wgpu state is added here.

/// Real render-to-texture bridge: owned GPU textures behind this pure cache.
#[path = "offscreen_render.rs"]
pub mod render;

use std::collections::HashMap;

/// FNV-1a 64-bit primitives (public-domain constants), used the same way as in
/// `snapshot_policy`: fixed constants and length-prefixed, domain-tagged fields
/// give a deterministic fingerprint on every target without a dependency on
/// `DefaultHasher`'s per-version seeding.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const LANE_B_OFFSET: u64 = 0x9e37_79b9_7f4a_7c15;
const LANE_B_PRIME: u64 = 0x0000_0100_0000_01b5;
const DOMAIN_TAG: &[u8] = b"ameui-offscreen-subtree-v1";

fn fnv_step(hash: &mut u64, prime: u64, byte: u8) {
    *hash ^= u64::from(byte);
    *hash = hash.wrapping_mul(prime);
}

/// Feeds one length-prefixed field into both independent hash lanes.
fn mix_field(lane_a: &mut u64, lane_b: &mut u64, bytes: &[u8]) {
    for byte in (bytes.len() as u64).to_le_bytes() {
        fnv_step(lane_a, FNV_PRIME, byte);
        fnv_step(lane_b, LANE_B_PRIME, byte);
    }
    for &byte in bytes {
        fnv_step(lane_a, FNV_PRIME, byte);
        fnv_step(lane_b, LANE_B_PRIME, byte);
    }
}

/// splitmix64-style finalizer: turns the accumulated FNV state into well-
/// distributed bits so single-field content changes flip many digest bits.
fn avalanche(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    value
}

fn fingerprint(scope: &str, parts: &[&[u8]]) -> [u8; 16] {
    let mut lane_a = FNV_OFFSET;
    let mut lane_b = LANE_B_OFFSET;
    mix_field(&mut lane_a, &mut lane_b, DOMAIN_TAG);
    mix_field(&mut lane_a, &mut lane_b, scope.as_bytes());
    // The content is the ordered *concatenation* of all parts: only the bytes
    // and their order matter, not where one chunk ends and the next begins.
    // A single total-length prefix keeps the field unambiguous.
    let total: usize = parts.iter().map(|part| part.len()).sum();
    for byte in (total as u64).to_le_bytes() {
        fnv_step(&mut lane_a, FNV_PRIME, byte);
        fnv_step(&mut lane_b, LANE_B_PRIME, byte);
    }
    for part in parts {
        for &byte in *part {
            fnv_step(&mut lane_a, FNV_PRIME, byte);
            fnv_step(&mut lane_b, LANE_B_PRIME, byte);
        }
    }
    let mut digest = [0u8; 16];
    digest[..8].copy_from_slice(&avalanche(lane_a).to_le_bytes());
    digest[8..].copy_from_slice(&avalanche(lane_b).to_le_bytes());
    digest
}

/// Opaque, caller-owned handle to a baked offscreen texture. The cache stores
/// and returns it but never interprets or drops it; a real host maps this to a
/// wgpu/Vello texture id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextureId(u64);

impl TextureId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for TextureId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "tex-{}", self.0)
    }
}

/// Hierarchical scope of a subtree, used as the invalidation prefix. Scopes use
/// `/` as a separator so `"root"` covers `"root/sidebar"` but not `"rootish"`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct SubtreePrefix(String);

impl SubtreePrefix {
    pub fn new(scope: impl Into<String>) -> Self {
        Self(scope.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether an entry with the given `scope` falls under this prefix. An
    /// empty prefix matches everything (useful for a full invalidation).
    pub fn matches(&self, scope: &str) -> bool {
        prefix_matches(&self.0, scope)
    }
}

impl AsRef<str> for SubtreePrefix {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for SubtreePrefix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn prefix_matches(prefix: &str, scope: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    scope == prefix
        || scope
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Fingerprint of one immutable subtree: a stable `scope` plus a deterministic
/// digest over the content bytes that the baked texture represents.
///
/// Equality is structural: the same scope and the same content parts always
/// produce the same key, which is what makes a [`lookup`] a hit. Changing the
/// content (or the scope) produces a different key, which is what makes a stale
/// baked texture unreachable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubtreeKey {
    scope: String,
    digest: [u8; 16],
}

impl SubtreeKey {
    /// Builds a key from a scope and an ordered list of content chunks. Only
    /// the ordered concatenation of the chunks is fingerprinted, so callers
    /// may split the same content into chunks however they like.
    pub fn new(scope: impl Into<String>, parts: &[&[u8]]) -> Self {
        let scope = scope.into();
        let digest = fingerprint(&scope, parts);
        Self { scope, digest }
    }

    /// Convenience constructor for textual content descriptions.
    pub fn from_strings<'a>(
        scope: impl Into<String>,
        parts: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let chunks: Vec<&[u8]> = parts.into_iter().map(str::as_bytes).collect();
        Self::new(scope, &chunks)
    }

    /// The stable scope/path of the subtree (its invalidation prefix).
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// The 128-bit content fingerprint.
    pub fn digest(&self) -> &[u8; 16] {
        &self.digest
    }

    /// The prefix that invalidates this key (and any descendant scope).
    pub fn prefix(&self) -> SubtreePrefix {
        SubtreePrefix::new(self.scope.clone())
    }
}

impl std::fmt::Display for SubtreeKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.digest {
            write!(formatter, "{byte:02x}")?;
        }
        write!(formatter, "@{}", self.scope)
    }
}

/// One resident baked texture: the handle, its accounted byte size, and the
/// frame in which it was last inserted or looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OffscreenEntry {
    texture: TextureId,
    bytes: usize,
    last_frame: u64,
    /// Internal tie-breaker for accesses within a single frame. Not part of the
    /// public contract; it only makes LRU ordering deterministic.
    touch: u64,
}

impl OffscreenEntry {
    pub fn texture(&self) -> TextureId {
        self.texture
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn last_frame(&self) -> u64 {
        self.last_frame
    }
}

/// Default byte cap used by [`OffscreenCache::default`] (8 MiB of VRAM).
pub const DEFAULT_MAX_BYTES: usize = 8 * 1024 * 1024;

/// A byte-capped LRU cache of baked offscreen textures keyed by immutable
/// subtree fingerprint. All operations are pure state transitions; no GPU
/// resources are created or destroyed here.
#[derive(Clone, Debug)]
pub struct OffscreenCache {
    entries: HashMap<SubtreeKey, OffscreenEntry>,
    accounted_bytes: usize,
    max_bytes: usize,
    current_frame: u64,
    access_clock: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    invalidations: u64,
}

impl Default for OffscreenCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_BYTES)
    }
}

impl OffscreenCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            accounted_bytes: 0,
            max_bytes,
            current_frame: 0,
            access_clock: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
            invalidations: 0,
        }
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes;
        self.enforce_cap();
    }

    /// Advances the frame counter and returns the new frame number. Entries
    /// inserted or looked up afterwards record this frame as their recency.
    pub fn begin_frame(&mut self) -> u64 {
        self.current_frame = self.current_frame.saturating_add(1);
        self.current_frame
    }

    /// Sets the frame counter explicitly (useful for hosts with their own
    /// clock). The value is stored as-is; prefer [`Self::begin_frame`].
    pub fn set_frame(&mut self, frame: u64) {
        self.current_frame = frame;
    }

    pub fn current_frame(&self) -> u64 {
        self.current_frame
    }

    fn touch(&mut self) -> u64 {
        self.access_clock = self.access_clock.saturating_add(1);
        self.access_clock
    }

    /// Looks up a subtree's baked texture. A hit refreshes recency and counts
    /// as a hit; a miss (including a stale content fingerprint) counts as a
    /// miss and returns `None`, which tells the host to re-bake.
    pub fn lookup(&mut self, key: &SubtreeKey) -> Option<TextureId> {
        let touch = self.touch();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_frame = self.current_frame;
            entry.touch = touch;
            self.hits = self.hits.saturating_add(1);
            Some(entry.texture)
        } else {
            self.misses = self.misses.saturating_add(1);
            None
        }
    }

    /// Bakes-in a texture for `key`. An oversized entry (`bytes > max_bytes`)
    /// is refused so the cap is never broken. Re-inserting an existing key
    /// replaces its handle/size without double-counting its bytes. Least-
    /// recently used residents are evicted until the incoming bytes fit.
    pub fn insert(&mut self, key: SubtreeKey, texture: TextureId, bytes: usize) {
        if bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.accounted_bytes = self.accounted_bytes.saturating_sub(old.bytes);
        }
        self.evict_until(bytes);
        let stamp = self.touch();
        let entry = OffscreenEntry {
            texture,
            bytes,
            last_frame: self.current_frame,
            touch: stamp,
        };
        self.entries.insert(key, entry);
        self.accounted_bytes = self.accounted_bytes.saturating_add(bytes);
    }

    /// Evicts least-recently-used entries until `incoming_bytes` fits under the
    /// cap. Ordering is `(last_frame, touch)` so same-frame accesses are stable.
    fn evict_until(&mut self, incoming_bytes: usize) {
        while self
            .accounted_bytes
            .checked_add(incoming_bytes)
            .is_none_or(|sum| sum > self.max_bytes)
            && !self.entries.is_empty()
        {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| (entry.last_frame, entry.touch))
                .map(|(key, _)| key.clone())
                .expect("entries is not empty");
            if let Some(removed) = self.entries.remove(&victim) {
                self.accounted_bytes = self.accounted_bytes.saturating_sub(removed.bytes);
                self.evictions = self.evictions.saturating_add(1);
            }
        }
    }

    /// Re-satisfies the cap after the limit changes.
    fn enforce_cap(&mut self) {
        self.evict_until(0);
    }

    /// Drops every entry whose scope falls under `prefix`, returning the number
    /// of entries removed. Accepts a `&str` or a `SubtreePrefix` (via
    /// `AsRef<str>`); an empty prefix clears the whole cache.
    pub fn invalidate(&mut self, prefix: impl AsRef<str>) -> usize {
        let prefix = prefix.as_ref();
        let before = self.entries.len();
        self.entries
            .retain(|key, _| !prefix_matches(prefix, &key.scope));
        let removed = before - self.entries.len();
        if removed > 0 {
            self.accounted_bytes = self.entries.values().map(|entry| entry.bytes).sum();
            self.invalidations = self.invalidations.saturating_add(removed as u64);
        }
        removed
    }

    pub fn entry(&self, key: &SubtreeKey) -> Option<&OffscreenEntry> {
        self.entries.get(key)
    }

    pub fn contains_key(&self, key: &SubtreeKey) -> bool {
        self.entries.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Sum of the bytes currently accounted for by resident entries.
    pub fn bytes(&self) -> usize {
        self.accounted_bytes
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.accounted_bytes = 0;
    }

    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            invalidations: self.invalidations,
            entries: self.entries.len(),
            bytes: self.accounted_bytes,
            max_bytes: self.max_bytes,
            frame: self.current_frame,
        }
    }
}

/// Snapshot of an [`OffscreenCache`]'s counters, for diagnostics and pins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub invalidations: u64,
    pub entries: usize,
    pub bytes: usize,
    pub max_bytes: usize,
    pub frame: u64,
}

impl CacheStats {
    pub fn lookups(&self) -> u64 {
        self.hits.saturating_add(self.misses)
    }

    /// Fraction of lookups that hit, in `0.0..=1.0` (`0.0` when no lookups).
    pub fn hit_rate(&self) -> f64 {
        let lookups = self.lookups();
        if lookups == 0 {
            0.0
        } else {
            self.hits as f64 / lookups as f64
        }
    }
}

/// 2D tiled offscreen cache backed by [`crate::tile_cache::TileCache`] with parent-level fallback.
#[derive(Debug, Clone)]
pub struct OffscreenTileCache<T> {
    inner: crate::tile_cache::TileCache<T>,
}

impl<T> OffscreenTileCache<T> {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: crate::tile_cache::TileCache::new(max_bytes),
        }
    }

    pub fn advance_frame(&mut self) {
        self.inner.advance_frame();
    }

    pub fn insert_tile(&mut self, key: crate::tile_cache::TileKey, data: T, bytes: usize) {
        self.inner.insert(key, data, bytes);
    }

    pub fn get_or_parent(
        &mut self,
        key: crate::tile_cache::TileKey,
    ) -> Option<(crate::tile_cache::TileKey, &T)> {
        self.inner.get_with_fallback(key)
    }

    pub fn used_bytes(&self) -> usize {
        self.inner.used_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(scope: &str, content: &str) -> SubtreeKey {
        SubtreeKey::from_strings(scope, [content])
    }

    /// Pin: an identical key hits (returning the baked texture) while an
    /// unknown key misses; hits/misses are counted exactly.
    #[test]
    fn identical_key_hits_and_stats_track_lookups() {
        let mut cache = OffscreenCache::new(1_000);
        let texture = TextureId::new(7);
        let k = key("root/panel", "alpha=1;layout=X");
        cache.insert(k.clone(), texture, 32);

        assert_eq!(cache.lookup(&k), Some(texture));
        assert_eq!(cache.lookup(&k), Some(texture));
        assert_eq!(cache.lookup(&key("root/panel", "never-baked")), None);

        let stats = cache.stats();
        assert_eq!(stats.hits, 2);
        assert_eq!(stats.misses, 1);
        assert_eq!(stats.lookups(), 3);
        assert!((stats.hit_rate() - 2.0 / 3.0).abs() < 1e-12);
    }

    /// Pin: content change invalidates. Same scope with different immutable
    /// content yields a different fingerprint, so the new key misses and the
    /// old texture is not addressable by it.
    #[test]
    fn content_change_invalidates_previous_texture() {
        let mut cache = OffscreenCache::new(1_000);
        let k1 = key("root/sidebar", "rows=10;theme=dark");
        let k2 = key("root/sidebar", "rows=11;theme=dark");
        assert_ne!(k1, k2, "a content change must change the fingerprint");
        assert_eq!(k1.prefix(), k2.prefix(), "scope stays stable across bakes");

        cache.insert(k1.clone(), TextureId::new(1), 16);
        assert_eq!(cache.lookup(&k1), Some(TextureId::new(1)));
        assert_eq!(cache.lookup(&k2), None, "changed content must miss");
        assert!(!cache.contains_key(&k2));
        assert!(cache.contains_key(&k1));
    }

    /// Pin: identical content (even across independently built keys) is a hit.
    #[test]
    fn identical_content_builds_equal_keys() {
        let a = key("root/card", "text=hello;width=120");
        let b = key("root/card", "text=hello;width=120");
        assert_eq!(a, b);
        assert_eq!(a.digest(), b.digest());

        // Chunk boundaries are irrelevant: only the concatenation is hashed.
        let chunked = SubtreeKey::new("root/card", &[b"text=hello;", b"width=120"]);
        let unsplit = SubtreeKey::new("root/card", &[b"text=hello;width=120"]);
        assert_eq!(chunked, unsplit, "content concatenation is what matters");
        let different_split = SubtreeKey::new("root/card", &[b"text=hello", b";width=120"]);
        assert_eq!(different_split, unsplit);
    }

    /// Pin: prefix invalidation drops only the matching branch and does not
    /// touch sibling scopes; the count and invalidation stat are exact.
    #[test]
    fn invalidate_prefix_drops_only_matching_branch() {
        let mut cache = OffscreenCache::new(1_000);
        let a = key("root/sidebar", "x");
        let b = key("root/header", "y");
        let other = key("other/panel", "z");
        for (k, id) in [(&a, 1), (&b, 2), (&other, 3)] {
            cache.insert(k.clone(), TextureId::new(id), 8);
        }

        assert_eq!(cache.invalidate(SubtreePrefix::new("root")), 2);
        assert!(!cache.contains_key(&a));
        assert!(!cache.contains_key(&b));
        assert!(cache.contains_key(&other));
        assert_eq!(cache.stats().invalidations, 2);
        assert_eq!(cache.bytes(), 8);

        // A string prefix works too; an exact scope and an empty prefix work.
        cache.insert(a.clone(), TextureId::new(9), 8);
        assert_eq!(cache.invalidate("root/sidebar"), 1);
        assert_eq!(cache.invalidate(""), 1);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }

    /// Pin: `"root"` does not match `"rootish"` (boundary-aware prefixes).
    #[test]
    fn prefix_matching_respects_scope_boundaries() {
        let prefix = SubtreePrefix::new("root");
        assert!(prefix.matches("root"));
        assert!(prefix.matches("root/sidebar"));
        assert!(!prefix.matches("rootish"));
        assert!(!prefix.matches("other/root"));
        assert!(SubtreePrefix::new("").matches("anything"));
    }

    /// Pin: the byte cap evicts the least recently used entry. Touching `a`
    /// before admitting `c` must change the victim from `a` to `b`, separating
    /// true LRU from FIFO.
    #[test]
    fn byte_cap_evicts_least_recently_used_entry() {
        let mut cache = OffscreenCache::new(100);
        let a = key("a", "v");
        let b = key("b", "v");
        let c = key("c", "v");

        cache.insert(a.clone(), TextureId::new(1), 40);
        cache.insert(b.clone(), TextureId::new(2), 40);
        assert_eq!(cache.bytes(), 80);

        cache.begin_frame(); // frame 1: touch `a`
        assert_eq!(cache.lookup(&a), Some(TextureId::new(1)));

        cache.begin_frame(); // frame 2: admit `c`, forcing one eviction
        cache.insert(c.clone(), TextureId::new(3), 40);

        assert!(!cache.contains_key(&b), "b is LRU after a was touched");
        assert!(cache.contains_key(&a));
        assert!(cache.contains_key(&c));
        assert_eq!(cache.bytes(), 80);
        assert_eq!(cache.stats().evictions, 1);
        assert_eq!(cache.entry(&a).unwrap().last_frame(), 1);
        assert_eq!(cache.entry(&c).unwrap().last_frame(), 2);
    }

    /// Pin: an entry larger than the cap is never cached, and lowering the cap
    /// evicts existing residents until they fit.
    #[test]
    fn oversized_entry_refused_and_lower_cap_evicts() {
        let mut cache = OffscreenCache::new(50);
        let big = key("big", "v");
        cache.insert(big.clone(), TextureId::new(1), 51);
        assert!(cache.is_empty(), "oversized bake is refused");
        assert_eq!(cache.bytes(), 0);

        let a = key("a", "v");
        let b = key("b", "v");
        cache.insert(a.clone(), TextureId::new(2), 30);
        cache.insert(b.clone(), TextureId::new(3), 20);
        assert_eq!(cache.bytes(), 50);

        cache.set_max_bytes(35);
        assert!(cache.contains_key(&b), "b was touched most recently");
        assert!(!cache.contains_key(&a));
        assert!(cache.bytes() <= 35);
    }

    /// Pin: replacing an existing key updates its handle and size without
    /// double-counting bytes or spuriously evicting a neighbour.
    #[test]
    fn reinserting_key_replaces_without_double_counting() {
        let mut cache = OffscreenCache::new(100);
        let a = key("a", "v1");
        let b = key("b", "v");
        cache.insert(a.clone(), TextureId::new(1), 30);
        cache.insert(b.clone(), TextureId::new(2), 30);
        assert_eq!(cache.bytes(), 60);

        cache.insert(a.clone(), TextureId::new(9), 40);
        assert_eq!(cache.lookup(&a), Some(TextureId::new(9)));
        assert_eq!(cache.bytes(), 70);
        assert!(cache.contains_key(&b));
        assert_eq!(cache.stats().evictions, 0);
    }

    /// Pin: frame counters advance deterministically and are reflected in each
    /// entry's `last_frame`, including updates from a lookup hit.
    #[test]
    fn frame_counter_and_last_frame_are_consistent() {
        let mut cache = OffscreenCache::new(1_000);
        let k = key("root/clock", "v");
        assert_eq!(cache.current_frame(), 0);
        assert_eq!(cache.begin_frame(), 1);
        cache.insert(k.clone(), TextureId::new(1), 4);
        assert_eq!(cache.entry(&k).unwrap().last_frame(), 1);

        cache.begin_frame();
        cache.begin_frame();
        assert_eq!(cache.current_frame(), 3);
        cache.lookup(&k);
        assert_eq!(cache.entry(&k).unwrap().last_frame(), 3);
        assert_eq!(cache.stats().frame, 3);
    }

    #[test]
    fn offscreen_tile_cache_falls_back_to_parent_tile() {
        let mut cache = OffscreenTileCache::new(4096);
        let parent = crate::tile_cache::TileKey {
            level: 0,
            tx: 1,
            ty: 2,
        };
        let child = crate::tile_cache::TileKey {
            level: 1,
            tx: 2,
            ty: 4,
        };
        cache.insert_tile(parent, TextureId::new(99), 512);
        let (found_key, tex) = cache.get_or_parent(child).unwrap();
        assert_eq!(found_key, parent);
        assert_eq!(*tex, TextureId::new(99));
        assert_eq!(cache.used_bytes(), 512);
    }
}
