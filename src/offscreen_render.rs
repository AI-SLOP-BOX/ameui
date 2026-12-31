//! REQ-386 GPU bake bridge: the real render-to-texture half of the offscreen cache.
//!
//! [`crate::offscreen_cache::OffscreenCache`] is deliberately std-only: it
//! fingerprints a subtree, accounts bytes and tracks LRU/hit counters, but
//! never touches a GPU. This module supplies the missing half without changing
//! that contract: [`crate::offscreen_cache::render::OffscreenRenderer`]
//! composes that cache with the wgpu textures baked by the real
//! [`crate::core::engine::Engine::render_to_texture`] primitive.
//!
//! On a miss the renderer creates a real `Rgba8Unorm` texture using the same
//! descriptor the measurement rig uses (`STORAGE_BINDING | COPY_SRC`; plus
//! `TEXTURE_BINDING` so a replay can sample the bake back into a scene), paints
//! the scene into it, and records the handle in the pure cache. On a hit it
//! returns the *same* `wgpu::Texture` clone and allocates nothing. Both
//! outcomes are observable through [`crate::offscreen_cache::CacheStats`] and
//! [`crate::offscreen_cache::render::OffscreenRenderer::textures_created`] /
//! [`crate::offscreen_cache::render::OffscreenRenderer::textures_reused`].
//!
//! The path is opt-in: nothing in the default widget draw pipeline calls it.
//! A host that wants baked subtrees constructs an `OffscreenRenderer`, calls
//! `render_or_reuse` with its engine/device/queue and draws the returned
//! texture (or registers it via `Engine::register_canvas_texture`) on a hit.

use std::collections::HashMap;

use vello::{Scene, peniko::Color, wgpu};

use super::{CacheStats, DEFAULT_MAX_BYTES, OffscreenCache, SubtreeKey, TextureId};
use crate::core::engine::{Engine, RenderError};

/// One real, resident GPU bake owned by [`OffscreenRenderer`].
#[derive(Clone, Debug)]
pub struct BakedTexture {
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

impl BakedTexture {
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub fn view(&self) -> wgpu::TextureView {
        self.texture
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Bytes charged to the pure cache (RGBA8, one mip level).
    pub fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// Outcome of [`OffscreenRenderer::render_or_reuse`]. Both variants carry the
/// actual wgpu texture, so a hit is a genuine replay rather than a bare id.
#[derive(Clone, Debug)]
pub enum BakeResult {
    /// A new GPU texture was created and painted on this call (cache miss).
    Baked {
        texture_id: TextureId,
        texture: wgpu::Texture,
        width: u32,
        height: u32,
    },
    /// The resident GPU texture was reused; no texture was created (cache hit).
    Reused {
        texture_id: TextureId,
        texture: wgpu::Texture,
        width: u32,
        height: u32,
    },
}

impl BakeResult {
    pub fn texture_id(&self) -> TextureId {
        match self {
            Self::Baked { texture_id, .. } | Self::Reused { texture_id, .. } => *texture_id,
        }
    }

    pub fn texture(&self) -> &wgpu::Texture {
        match self {
            Self::Baked { texture, .. } | Self::Reused { texture, .. } => texture,
        }
    }

    pub fn width(&self) -> u32 {
        match self {
            Self::Baked { width, .. } | Self::Reused { width, .. } => *width,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            Self::Baked { height, .. } | Self::Reused { height, .. } => *height,
        }
    }

    pub fn bytes(&self) -> usize {
        self.width() as usize * self.height() as usize * 4
    }

    pub fn was_reused(&self) -> bool {
        matches!(self, Self::Reused { .. })
    }
}

fn checked_texture_bytes(width: u32, height: u32, max_bytes: usize) -> Result<usize, BakeError> {
    if width == 0 || height == 0 {
        return Err(BakeError::InvalidDimensions { width, height });
    }
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(BakeError::TooLarge {
            bytes: usize::MAX,
            max_bytes,
        })?;
    if bytes > max_bytes {
        return Err(BakeError::TooLarge { bytes, max_bytes });
    }
    Ok(bytes)
}

/// Failures specific to the bake bridge (the renderer's own errors pass through).
#[derive(Debug)]
pub enum BakeError {
    Render(RenderError),
    InvalidDimensions { width: u32, height: u32 },
    TooLarge { bytes: usize, max_bytes: usize },
}

impl From<RenderError> for BakeError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

impl std::fmt::Display for BakeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Render(error) => write!(formatter, "offscreen bake failed: {error}"),
            Self::InvalidDimensions { width, height } => {
                write!(
                    formatter,
                    "offscreen bake needs positive dimensions, got {width}x{height}"
                )
            }
            Self::TooLarge { bytes, max_bytes } => write!(
                formatter,
                "offscreen bake of {bytes} bytes exceeds the {max_bytes} byte cap"
            ),
        }
    }
}

impl std::error::Error for BakeError {}

/// Owns the real GPU textures behind a pure [`OffscreenCache`].
///
/// Invariants (kept by construction, never by a `pub` escape hatch):
/// * every key in `keys` is also in the cache, and vice versa;
/// * every id in `keys` maps to exactly one entry in `baked`;
/// * `baked` never retains a texture for an evicted/invalidated key.
///
/// `reconcile()` restores the last two after every cache mutation.
pub struct OffscreenRenderer {
    cache: OffscreenCache,
    baked: HashMap<TextureId, BakedTexture>,
    keys: HashMap<SubtreeKey, TextureId>,
    next_id: u64,
    textures_created: u64,
    textures_reused: u64,
}

impl std::fmt::Debug for OffscreenRenderer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OffscreenRenderer")
            .field("cache", &self.cache)
            .field("resident_textures", &self.baked.len())
            .field("textures_created", &self.textures_created)
            .field("textures_reused", &self.textures_reused)
            .finish()
    }
}

impl Default for OffscreenRenderer {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_BYTES)
    }
}

impl OffscreenRenderer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            cache: OffscreenCache::new(max_bytes),
            baked: HashMap::new(),
            keys: HashMap::new(),
            next_id: 0,
            textures_created: 0,
            textures_reused: 0,
        }
    }

    /// Read-only access to the pure policy (fingerprints, entries, stats).
    pub fn cache(&self) -> &OffscreenCache {
        &self.cache
    }

    /// Live cache statistics: hits, misses, evictions, bytes, entries, frame.
    pub fn stats(&self) -> CacheStats {
        self.cache.stats()
    }

    pub fn begin_frame(&mut self) -> u64 {
        self.cache.begin_frame()
    }

    pub fn current_frame(&self) -> u64 {
        self.cache.current_frame()
    }

    pub fn set_frame(&mut self, frame: u64) {
        self.cache.set_frame(frame);
    }

    pub fn max_bytes(&self) -> usize {
        self.cache.max_bytes()
    }

    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        self.cache.set_max_bytes(max_bytes);
        self.reconcile();
    }

    /// Real GPU textures created by this renderer (one per successful miss).
    pub fn textures_created(&self) -> u64 {
        self.textures_created
    }

    /// Times a resident texture was replayed instead of re-baked.
    pub fn textures_reused(&self) -> u64 {
        self.textures_reused
    }

    /// Number of wgpu textures currently retained.
    pub fn resident_textures(&self) -> usize {
        self.baked.len()
    }

    /// Pure decision pin: would `render_or_reuse(key, ..)` take the hit path?
    /// Does not touch any counter and does not require a device.
    pub fn would_hit(&self, key: &SubtreeKey) -> bool {
        self.cache.contains_key(key)
            && self
                .keys
                .get(key)
                .is_some_and(|id| self.baked.contains_key(id))
    }

    pub fn contains_key(&self, key: &SubtreeKey) -> bool {
        self.would_hit(key)
    }

    pub fn len(&self) -> usize {
        self.baked.len()
    }

    pub fn is_empty(&self) -> bool {
        self.baked.is_empty()
    }

    /// The real baked texture for a known id, if it is still resident.
    pub fn texture(&self, texture_id: TextureId) -> Option<&BakedTexture> {
        self.baked.get(&texture_id)
    }

    /// The real baked texture for a subtree key, if it is still resident.
    pub fn texture_for(&self, key: &SubtreeKey) -> Option<&BakedTexture> {
        self.keys.get(key).and_then(|id| self.baked.get(id))
    }

    /// Drops every bake under `prefix`. GPU textures are released along with
    /// their cache entries, so no orphan texture is retained.
    pub fn invalidate(&mut self, prefix: impl AsRef<str>) -> usize {
        let removed = self.cache.invalidate(prefix);
        self.reconcile();
        removed
    }

    pub fn clear(&mut self) {
        self.cache.clear();
        self.baked.clear();
        self.keys.clear();
    }

    /// Render `scene` into a real GPU texture, or replay the resident bake.
    ///
    /// A miss creates exactly one `Rgba8Unorm` texture with the measurement
    /// rig's descriptor, paints it through `Engine::render_to_texture`, and
    /// inserts the handle into the pure cache. A hit creates no texture at all
    /// and only refreshes cache recency. Default rendering is untouched: a
    /// host must opt in by calling this method.
    #[allow(clippy::too_many_arguments)]
    pub fn render_or_reuse(
        &mut self,
        key: &SubtreeKey,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        width: u32,
        height: u32,
        background: Color,
    ) -> Result<BakeResult, BakeError> {
        let bytes = checked_texture_bytes(width, height, self.cache.max_bytes())?;

        // Decide on the pure cache first so the single `lookup` below is the
        // only source of hit/miss accounting.
        let resident = self.cache.contains_key(key)
            && self
                .keys
                .get(key)
                .is_some_and(|id| self.baked.contains_key(id));
        if resident {
            let texture_id = self
                .cache
                .lookup(key)
                .expect("a resident key must hit the pure cache");
            let baked = self
                .baked
                .get(&texture_id)
                .expect("residency was checked above");
            self.textures_reused = self.textures_reused.saturating_add(1);
            return Ok(BakeResult::Reused {
                texture_id,
                texture: baked.texture.clone(),
                width: baked.width,
                height: baked.height,
            });
        }

        // Miss: the pure cache records it, then we bake for real.
        let _ = self.cache.lookup(key);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ame-ui offscreen subtree bake"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            // Same descriptor as the measurement rig, plus TEXTURE_BINDING so
            // a hit can be sampled back into a scene as a Vello image.
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        engine.render_to_texture(device, queue, scene, &view, width, height, background)?;

        let texture_id = TextureId::new(self.next_id.saturating_add(1));
        self.next_id = self.next_id.saturating_add(1);
        self.cache.insert(key.clone(), texture_id, bytes);
        self.keys.insert(key.clone(), texture_id);
        self.baked.insert(
            texture_id,
            BakedTexture {
                texture: texture.clone(),
                width,
                height,
            },
        );
        self.textures_created = self.textures_created.saturating_add(1);
        // Admission may have evicted older entries; drop their GPU textures.
        self.reconcile();

        Ok(BakeResult::Baked {
            texture_id,
            texture,
            width,
            height,
        })
    }

    /// Release GPU textures whose cache entries were evicted/invalidated.
    fn reconcile(&mut self) {
        let stale: Vec<(SubtreeKey, TextureId)> = self
            .keys
            .iter()
            .filter(|(key, _)| !self.cache.contains_key(key))
            .map(|(key, id)| (key.clone(), *id))
            .collect();
        for (key, id) in stale {
            self.keys.remove(&key);
            self.baked.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::kurbo::Rect;
    use vello::peniko::Fill;
    use vello::util::RenderContext;

    const W: u32 = 48;
    const H: u32 = 48;
    const BYTES: usize = W as usize * H as usize * 4;

    struct GpuRig {
        context: RenderContext,
        device_id: usize,
        engine: Engine,
    }

    impl GpuRig {
        fn try_new() -> Option<Self> {
            let mut context = RenderContext::new();
            let device_id = pollster::block_on(context.device(None))?;
            let engine = Engine::new(&context.devices[device_id].device).expect("engine builds");
            Some(Self {
                context,
                device_id,
                engine,
            })
        }

        fn device(&self) -> &wgpu::Device {
            &self.context.devices[self.device_id].device
        }

        fn queue(&self) -> &wgpu::Queue {
            &self.context.devices[self.device_id].queue
        }

        /// Disjoint field borrows: engine mutably, context (device/queue) immutably.
        fn parts(&mut self) -> (&mut Engine, &wgpu::Device, &wgpu::Queue) {
            let device = &self.context.devices[self.device_id].device;
            let queue = &self.context.devices[self.device_id].queue;
            (&mut self.engine, device, queue)
        }
    }

    fn painted_scene(red: u8) -> Scene {
        let mut scene = Scene::new();
        scene.fill(
            Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            Color::from_rgb8(red, 40, 200),
            None,
            &Rect::new(0.0, 0.0, W as f64, H as f64),
        );
        scene
    }

    fn pixels(rig: &GpuRig, bake: &BakeResult) -> Vec<u8> {
        crate::testing::read_snapshot_texture(rig.device(), rig.queue(), bake.texture(), W, H)
            .expect("real texture readback")
            .into_raw()
    }

    /// Core proof: a real wgpu texture is painted on the first call, and the
    /// second identical call replays that exact texture with zero allocations.
    #[test]
    fn real_gpu_first_bake_misses_second_identical_bake_hits() {
        let Some(mut rig) = GpuRig::try_new() else {
            eprintln!("offscreen GPU pin skipped: no wgpu adapter");
            return;
        };
        let mut renderer = OffscreenRenderer::new(1 << 20);
        let key = SubtreeKey::from_strings("root/card", ["fill=#dc28c8;w=48;h=48"]);
        let scene = painted_scene(220);

        assert!(!renderer.would_hit(&key));
        let (engine, device, queue) = rig.parts();
        let first = renderer
            .render_or_reuse(&key, engine, device, queue, &scene, W, H, Color::BLACK)
            .expect("first bake renders");
        assert!(matches!(first, BakeResult::Baked { .. }));
        assert_eq!(renderer.textures_created(), 1, "one real texture on miss");
        assert_eq!(renderer.textures_reused(), 0);
        assert_eq!(renderer.resident_textures(), 1);
        let first_stats = renderer.stats();
        assert_eq!(
            (first_stats.misses, first_stats.hits, first_stats.entries),
            (1, 0, 1)
        );
        assert_eq!(first_stats.bytes, BYTES);
        assert_eq!(first_stats.bytes, first.bytes());
        let first_pixels = pixels(&rig, &first);

        // A freshly recorded but content-identical scene must be a hit; the
        // cache keys on the SubtreeKey fingerprint, not on scene identity.
        let same_scene = painted_scene(220);
        let (engine, device, queue) = rig.parts();
        let second = renderer
            .render_or_reuse(&key, engine, device, queue, &same_scene, W, H, Color::BLACK)
            .expect("reuse succeeds");
        assert!(matches!(second, BakeResult::Reused { .. }));
        assert_eq!(second.texture_id(), first.texture_id());
        assert_eq!(
            renderer.textures_created(),
            1,
            "a hit creates no GPU texture"
        );
        assert_eq!(renderer.textures_reused(), 1);
        assert_eq!(renderer.resident_textures(), 1);
        let stats = renderer.stats();
        assert_eq!((stats.hits, stats.misses), (1, 1));
        assert_eq!(stats.bytes, BYTES);
        assert!((stats.hit_rate() - 0.5).abs() < 1e-12);
        assert_eq!(
            pixels(&rig, &second),
            first_pixels,
            "replay keeps real pixels"
        );
    }

    /// Pure decision pin: no device required, no counters moved.
    #[test]
    fn would_hit_is_pure_and_side_effect_free() {
        let renderer = OffscreenRenderer::new(4096);
        let key = SubtreeKey::from_strings("root/card", ["v=1"]);
        let before = renderer.stats();
        for _ in 0..3 {
            assert!(!renderer.would_hit(&key));
        }
        assert_eq!(renderer.stats(), before);
        assert_eq!(renderer.textures_created(), 0);
    }

    /// Changed content re-bakes; invalidation releases the real textures.
    #[test]
    fn real_gpu_changed_content_rebakes_and_invalidation_releases_textures() {
        let Some(mut rig) = GpuRig::try_new() else {
            eprintln!("offscreen GPU pin skipped: no wgpu adapter");
            return;
        };
        let mut renderer = OffscreenRenderer::new(1 << 20);
        let a = SubtreeKey::from_strings("root/panel", ["v=1"]);
        let b = SubtreeKey::from_strings("root/panel", ["v=2"]);
        let scene = painted_scene(120);
        let mut bake = |renderer: &mut OffscreenRenderer, key: &SubtreeKey| {
            let (engine, device, queue) = rig.parts();
            renderer
                .render_or_reuse(key, engine, device, queue, &scene, W, H, Color::BLACK)
                .expect("bake renders")
        };

        let first = bake(&mut renderer, &a);
        let second = bake(&mut renderer, &b);
        assert_ne!(first.texture_id(), second.texture_id());
        assert_eq!(renderer.textures_created(), 2);
        assert_eq!(renderer.resident_textures(), 2);
        assert_eq!(renderer.stats().entries, 2);
        // A repeat of `a` is still a hit while both bakes are resident.
        assert!(bake(&mut renderer, &a).was_reused());

        assert_eq!(renderer.invalidate("root/panel"), 2);
        assert_eq!(renderer.resident_textures(), 0, "GPU textures released");
        assert_eq!(renderer.stats().bytes, 0);
        assert!(!renderer.would_hit(&a));
        // Re-baking after invalidation genuinely creates a new texture.
        let third = bake(&mut renderer, &a);
        assert!(matches!(third, BakeResult::Baked { .. }));
        assert_eq!(renderer.textures_created(), 3);
    }

    /// LRU eviction must also drop the evicted wgpu texture, not just the id.
    #[test]
    fn real_gpu_byte_cap_eviction_releases_the_evicted_texture() {
        let Some(mut rig) = GpuRig::try_new() else {
            eprintln!("offscreen GPU pin skipped: no wgpu adapter");
            return;
        };
        let mut renderer = OffscreenRenderer::new(BYTES * 2);
        let a = SubtreeKey::from_strings("a", ["v"]);
        let b = SubtreeKey::from_strings("b", ["v"]);
        let c = SubtreeKey::from_strings("c", ["v"]);
        let scene = painted_scene(90);
        let mut bake = |renderer: &mut OffscreenRenderer, key: &SubtreeKey| {
            let (engine, device, queue) = rig.parts();
            renderer
                .render_or_reuse(key, engine, device, queue, &scene, W, H, Color::BLACK)
                .expect("bake renders")
        };

        bake(&mut renderer, &a);
        bake(&mut renderer, &b);
        renderer.begin_frame();
        assert!(
            bake(&mut renderer, &a).was_reused(),
            "touch a so b becomes LRU"
        );
        renderer.begin_frame();
        bake(&mut renderer, &c);
        assert_eq!(renderer.stats().evictions, 1);
        assert_eq!(
            renderer.resident_textures(),
            2,
            "evicted texture was released"
        );
        assert!(renderer.texture_for(&b).is_none());
        assert!(renderer.texture_for(&a).is_some());
        assert!(renderer.texture_for(&c).is_some());
        assert_eq!(renderer.textures_created(), 3);
    }

    #[test]
    fn checked_texture_bytes_rejects_zero_and_overflow() {
        assert!(matches!(
            checked_texture_bytes(0, 10, 1024),
            Err(BakeError::InvalidDimensions {
                width: 0,
                height: 10
            })
        ));
        assert!(matches!(
            checked_texture_bytes(u32::MAX, u32::MAX, 1024),
            Err(BakeError::TooLarge { .. })
        ));
        assert_eq!(checked_texture_bytes(8, 8, 1024).unwrap(), 256);
    }
}
