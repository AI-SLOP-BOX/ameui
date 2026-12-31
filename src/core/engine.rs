use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use vello::{AaConfig, Renderer, RendererOptions, Scene, peniko::Color, util::RenderSurface};

use crate::color::canvas_format_needs_tone_map as needs_tone_map;
pub use crate::color::{
    CanvasTexturePlan, ZERO_COPY_UNSUPPORTED_REASON, canvas_format_is_supported,
    canvas_format_needs_tone_map, canvas_texture_plan, canvas_texture_plan_with_direct,
};

#[path = "engine_hdr.rs"]
mod engine_hdr;
use engine_hdr::HdrToneMap;
pub use engine_hdr::{
    validate_canvas_texture, validate_canvas_texture_spec, validate_overlay_texture,
    validate_overlay_texture_spec,
};

/// Owns Vello's renderer and a scene that paints the window with Ame's starter color.
pub struct Engine {
    renderer: Renderer,
    /// Kept so HDR sources can be tone-mapped on the same device without the
    /// caller having to pass it to every registration call.
    device: vello::wgpu::Device,
    /// Bound by `CanvasContext`, which is always constructed with a queue.
    queue: Option<Arc<vello::wgpu::Queue>>,
    hdr_tone_map: Option<HdrToneMap>,
    pending_hdr_layers: Vec<crate::core::hdr_overlay::HdrOverlayLayer>,
    hdr_overlay: Option<crate::core::hdr_overlay::HdrOverlay>,
    alpha_mask: Option<crate::core::alpha_mask_gpu::AlphaMaskGpu>,
    last_render_passes: Vec<crate::gpu_profile::GpuPass>,
    gpu_timer: Option<crate::core::gpu_timer::GpuTimestampPool>,
    pipeline_cache: Option<vello::wgpu::PipelineCache>,
    pipeline_cache_path: Option<std::path::PathBuf>,
    surface_retry_count: u32,
    device_lost: Arc<AtomicBool>,
    use_cpu: bool,
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.flush_pipeline_cache();
    }
}

fn create_pipeline_cache(
    device: &vello::wgpu::Device,
) -> (
    Option<vello::wgpu::PipelineCache>,
    Option<std::path::PathBuf>,
) {
    if cfg!(target_os = "windows")
        || !device
            .features()
            .contains(vello::wgpu::Features::PIPELINE_CACHE)
    {
        return (None, None);
    }
    // SAFETY: `data` is `None`, so no untrusted/foreign bytes are passed to the driver.
    let cache = unsafe {
        device.create_pipeline_cache(&vello::wgpu::PipelineCacheDescriptor {
            label: Some("ame-ui pipeline cache"),
            data: None,
            fallback: true,
        })
    };
    (Some(cache), None)
}

fn write_pipeline_cache_file(path: &std::path::Path, bytes: &[u8]) {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        eprintln!(
            "ame-ui: failed to create pipeline cache directory {}: {error}",
            parent.display()
        );
        return;
    }
    if let Err(error) = crate::atomic_file::write_file_atomic(path, bytes) {
        eprintln!(
            "ame-ui: failed to write pipeline cache {}: {error}",
            path.display()
        );
    }
}

fn renderer_options(
    use_cpu: bool,
    pipeline_cache: Option<vello::wgpu::PipelineCache>,
) -> RendererOptions {
    RendererOptions {
        use_cpu,
        antialiasing_support: [AaConfig::Area].into_iter().collect(),
        num_init_threads: NonZeroUsize::new(1),
        pipeline_cache,
    }
}

/// Vello allocates its intermediate target with only `STORAGE_BINDING |
/// TEXTURE_BINDING`, but the HDR overlay pass composites with a render pass.
/// Recreate the target with `RENDER_ATTACHMENT` before overlaying so the
/// attachment write is valid; the blitter still samples it afterwards.
fn ensure_overlay_target_usage(
    device: &vello::wgpu::Device,
    texture: &mut vello::wgpu::Texture,
    view: &mut vello::wgpu::TextureView,
) {
    use vello::wgpu::TextureUsages;
    if texture.usage().contains(TextureUsages::RENDER_ATTACHMENT) {
        return;
    }
    let replacement = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui overlay target"),
        size: vello::wgpu::Extent3d {
            width: texture.width(),
            height: texture.height(),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: texture.format(),
        usage: texture.usage()
            | TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    *view = replacement.create_view(&vello::wgpu::TextureViewDescriptor::default());
    *texture = replacement;
}

fn install_device_lost_callback(device: &vello::wgpu::Device, flag: Arc<AtomicBool>) {
    device.set_device_lost_callback(move |reason, message| {
        if matches!(reason, vello::wgpu::DeviceLostReason::Destroyed) {
            return;
        }
        eprintln!("ameui: wgpu device lost ({reason:?}): {message}");
        flag.store(true, Ordering::Release);
    });
}

fn adapter_requires_cpu_fallback(adapter: &vello::wgpu::Adapter) -> bool {
    !adapter
        .get_downlevel_capabilities()
        .flags
        .contains(vello::wgpu::DownlevelFlags::SHADER_F16_IN_F32)
}

impl Engine {
    pub fn new(device: &vello::wgpu::Device) -> Result<Self, vello::Error> {
        Self::new_with_use_cpu(device, false)
    }

    pub fn for_adapter(
        device: &vello::wgpu::Device,
        adapter: &vello::wgpu::Adapter,
    ) -> Result<Self, vello::Error> {
        let use_cpu = adapter_requires_cpu_fallback(adapter);
        Self::new_with_use_cpu(device, use_cpu)
    }

    fn new_with_use_cpu(device: &vello::wgpu::Device, use_cpu: bool) -> Result<Self, vello::Error> {
        let device_lost = Arc::new(AtomicBool::new(false));
        install_device_lost_callback(device, Arc::clone(&device_lost));
        let (pipeline_cache, pipeline_cache_path) = create_pipeline_cache(device);
        let renderer = Renderer::new(device, renderer_options(use_cpu, pipeline_cache.clone()))?;

        Ok(Self {
            renderer,
            device: device.clone(),
            queue: None,
            hdr_tone_map: None,
            pending_hdr_layers: Vec::new(),
            hdr_overlay: None,
            alpha_mask: None,
            last_render_passes: Vec::new(),
            gpu_timer: crate::core::gpu_timer::GpuTimestampPool::new_if_supported(device),
            pipeline_cache,
            pipeline_cache_path,
            surface_retry_count: 0,
            device_lost,
            use_cpu,
        })
    }

    /// Binds the queue used for HDR tone-map copies. `CanvasContext::new` calls
    /// this automatically; direct `Engine` users with HDR textures can call it
    /// once themselves. Later calls replace the previous queue handle.
    pub fn bind_queue_arc(&mut self, queue: Arc<vello::wgpu::Queue>) {
        self.queue = Some(queue);
    }

    /// Draws the scene into Vello's surface texture, then presents it to the window.
    pub fn render(
        &mut self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
        scene: &Scene,
        background: Color,
    ) -> Result<bool, RenderError> {
        let device = &context.devices[surface.dev_id];
        let width = surface.config.width;
        let height = surface.config.height;
        if width == 0 || height == 0 {
            return Ok(false);
        }
        self.last_render_passes.clear();

        if !self.pending_hdr_layers.is_empty() {
            ensure_overlay_target_usage(
                &device.device,
                &mut surface.target_texture,
                &mut surface.target_view,
            );
        }

        let vello_started = crate::wasm_time::Instant::now();
        self.render_to_texture(
            &device.device,
            &device.queue,
            scene,
            &surface.target_view,
            width,
            height,
            background,
        )?;
        self.last_render_passes
            .push(crate::gpu_profile::GpuPass::from_duration(
                "vello_render",
                vello_started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
            ));

        let present_started = crate::wasm_time::Instant::now();
        let frame = match surface.surface.get_current_texture() {
            vello::wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            vello::wgpu::CurrentSurfaceTexture::Outdated
            | vello::wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                self.surface_retry_count = self.surface_retry_count.saturating_add(1);
                context.configure_surface(surface);
                return Ok(false);
            }
            vello::wgpu::CurrentSurfaceTexture::Occluded
            | vello::wgpu::CurrentSurfaceTexture::Timeout => {
                self.surface_retry_count = self.surface_retry_count.saturating_add(1);
                return Ok(false);
            }
            vello::wgpu::CurrentSurfaceTexture::Lost => return Err(RenderError::SurfaceLost),
            vello::wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RenderError::SurfaceValidation);
            }
        };

        if let Some(timer) = self.gpu_timer.as_mut()
            && let Some(gpu_pass) = timer.poll_completed(&device.device, &device.queue)
        {
            self.last_render_passes.push(gpu_pass);
        }
        let mut encoder =
            device
                .device
                .create_command_encoder(&vello::wgpu::CommandEncoderDescriptor {
                    label: Some("ame-ui surface blit"),
                });
        let timer_slot = self
            .gpu_timer
            .as_mut()
            .and_then(|t| t.begin_encode(&mut encoder));
        surface.blitter.copy(
            &device.device,
            &mut encoder,
            &surface.target_view,
            &frame
                .texture
                .create_view(&vello::wgpu::TextureViewDescriptor::default()),
        );
        if let (Some(timer), Some(slot)) = (self.gpu_timer.as_mut(), timer_slot) {
            timer.end_encode(&mut encoder, slot);
        }
        device.queue.submit([encoder.finish()]);
        if let (Some(timer), Some(slot)) = (self.gpu_timer.as_mut(), timer_slot) {
            timer.submit_readback(slot);
        }
        device.queue.present(frame);
        self.last_render_passes
            .push(crate::gpu_profile::GpuPass::from_duration(
                "surface_blit_present",
                present_started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
            ));
        Ok(true)
    }

    /// Drains the pass timings recorded during the most recent `render` call.
    pub fn take_last_render_passes(&mut self) -> Vec<crate::gpu_profile::GpuPass> {
        std::mem::take(&mut self.last_render_passes)
    }

    /// Reports whether the latest GPU profile used hardware timestamp queries or host fallback.
    pub fn last_timing_source(&self) -> &'static str {
        self.gpu_timer
            .as_ref()
            .map_or(crate::gpu_profile::GPU_TIMING_SOURCE_HOST, |t| {
                t.timing_source()
            })
    }

    /// Reconfigures a surface after wgpu reports it was lost. A lost surface
    /// is recoverable while the device remains valid; device loss itself
    /// requires recreating the render context and renderer.
    pub fn surface_retry_count(&self) -> u32 {
        self.surface_retry_count
    }

    pub fn take_surface_retry_count(&mut self) -> u32 {
        std::mem::take(&mut self.surface_retry_count)
    }

    pub fn flush_pipeline_cache(&self) {
        if let (Some(cache), Some(path)) = (&self.pipeline_cache, &self.pipeline_cache_path)
            && let Some(bytes) = cache.get_data()
            && !bytes.is_empty()
        {
            write_pipeline_cache_file(path, &bytes);
        }
    }

    pub fn recover_surface(
        &mut self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
    ) {
        self.surface_retry_count = self.surface_retry_count.saturating_add(1);
        if surface.config.width == 0 || surface.config.height == 0 {
            return;
        }
        context.configure_surface(surface);
    }

    /// Returns `true` if the `wgpu::Device` reported a non-normal device loss
    /// since initialization or the last `take_device_lost` call.
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    /// Returns and clears the `wgpu::Device` lost flag so hosts can escalate
    /// through `GpuRecoveryTracker::record_loss(GpuLossKind::DeviceLost)`.
    pub fn take_device_lost(&self) -> bool {
        self.device_lost.swap(false, Ordering::AcqRel)
    }

    #[cfg(test)]
    pub(crate) fn mark_device_lost_for_test(&self) {
        self.device_lost.store(true, Ordering::Release);
    }

    /// Recreates the internal Vello renderer and clears cached GPU pass
    /// resources (HDR tone-map / overlay / alpha-mask) after a device reset
    /// or surface loss while keeping the pipeline cache path intact.
    pub fn recreate_renderer(&mut self, device: &vello::wgpu::Device) -> Result<(), RenderError> {
        self.recreate_renderer_with_use_cpu(device, self.use_cpu)
    }

    pub fn recreate_renderer_for_adapter(
        &mut self,
        device: &vello::wgpu::Device,
        adapter: &vello::wgpu::Adapter,
    ) -> Result<(), RenderError> {
        let use_cpu = adapter_requires_cpu_fallback(adapter);
        self.recreate_renderer_with_use_cpu(device, use_cpu)
    }

    fn recreate_renderer_with_use_cpu(
        &mut self,
        device: &vello::wgpu::Device,
        use_cpu: bool,
    ) -> Result<(), RenderError> {
        // Build the replacement first so a failed renderer initialization
        // leaves the existing engine state (and its caches) intact.
        let (pipeline_cache, _) = create_pipeline_cache(device);
        let renderer =
            vello::Renderer::new(device, renderer_options(use_cpu, pipeline_cache.clone()))?;
        self.device_lost.store(false, Ordering::Release);
        install_device_lost_callback(device, Arc::clone(&self.device_lost));
        self.device = device.clone();
        self.use_cpu = use_cpu;
        self.queue = None;
        self.surface_retry_count = self.surface_retry_count.saturating_add(1);
        self.hdr_tone_map = None;
        self.pending_hdr_layers.clear();
        self.hdr_overlay = None;
        self.alpha_mask = None;
        self.gpu_timer = crate::core::gpu_timer::GpuTimestampPool::new_if_supported(device);
        self.last_render_passes.clear();
        self.pipeline_cache = pipeline_cache;
        self.renderer = renderer;
        Ok(())
    }

    /// Renders a Vello scene into an existing `Rgba8Unorm` storage texture.
    /// This is also the rendering primitive used by isolated visual previews.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_texture(
        &mut self,
        device: &vello::wgpu::Device,
        queue: &vello::wgpu::Queue,
        scene: &Scene,
        target: &vello::wgpu::TextureView,
        width: u32,
        height: u32,
        background: Color,
    ) -> Result<(), RenderError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        static KEEPALIVE: std::sync::OnceLock<vello::peniko::ImageData> =
            std::sync::OnceLock::new();
        let mut keepalive_scene;
        let active_scene = if scene.encoding().resources.patches.is_empty() {
            let img = KEEPALIVE.get_or_init(|| vello::peniko::ImageData {
                data: vello::peniko::Blob::new(Arc::new([0u8; 4])),
                format: vello::peniko::ImageFormat::Rgba8,
                alpha_type: vello::peniko::ImageAlphaType::Alpha,
                width: 1,
                height: 1,
            });
            keepalive_scene = Scene::new();
            keepalive_scene.append(scene, None);
            keepalive_scene.draw_image(img, vello::kurbo::Affine::translate((-16.0, -16.0)));
            &keepalive_scene
        } else {
            scene
        };
        let layers = std::mem::take(&mut self.pending_hdr_layers);
        self.renderer.render_to_texture(
            device,
            queue,
            active_scene,
            target,
            &vello::RenderParams {
                base_color: background,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        if !layers.is_empty() {
            let overlay = self
                .hdr_overlay
                .get_or_insert_with(|| crate::core::hdr_overlay::HdrOverlay::new(device));
            overlay.composite(device, queue, target, (width, height), &layers);
        }
        Ok(())
    }

    /// Apply a gradient alpha mask on the GPU: `source` and `target` are
    /// wgpu texture views, and the smoothstep is computed per pixel by the
    /// WGSL pass — no `width * height` CPU loop or per-pixel `Vec`.
    pub fn apply_alpha_mask_gpu(
        &mut self,
        device: &vello::wgpu::Device,
        queue: &vello::wgpu::Queue,
        source: &vello::wgpu::TextureView,
        target: &vello::wgpu::TextureView,
        mask: &crate::alpha_mask::MaskRect,
    ) {
        let pipeline = self
            .alpha_mask
            .get_or_insert_with(|| crate::core::alpha_mask_gpu::AlphaMaskGpu::new(device));
        pipeline.apply(device, queue, source, target, mask);
    }

    /// Queue a wide-range texture for direct compositing into the next frame.
    /// Unlike `register_texture`, this never touches Vello's `Rgba8Unorm`
    /// atlas: a GPU pass tone-maps it straight onto the render target.
    pub fn queue_hdr_layer(&mut self, layer: crate::core::hdr_overlay::HdrOverlayLayer) {
        self.pending_hdr_layers.push(layer);
    }

    /// Removes the queued HDR layers without rendering them. Used by passes
    /// that render an auxiliary offscreen scene and must leave the main
    /// frame's queued layers untouched.
    pub fn take_pending_hdr_layers(&mut self) -> Vec<crate::core::hdr_overlay::HdrOverlayLayer> {
        std::mem::take(&mut self.pending_hdr_layers)
    }

    /// Puts back layers previously removed by [`Self::take_pending_hdr_layers`],
    /// replacing whatever a nested render may have left queued.
    pub fn restore_pending_hdr_layers(
        &mut self,
        layers: Vec<crate::core::hdr_overlay::HdrOverlayLayer>,
    ) {
        self.pending_hdr_layers = layers;
    }

    /// Registers a host-rendered texture as a Vello image resource.
    ///
    /// Accepts `Rgba8Unorm` (SDR) and `Rgba16Float` (HDR wide range).
    /// Vello 0.11's image atlas is `Rgba8Unorm` only, so an HDR source is
    /// tone-mapped by a GPU render pass into an `Rgba8Unorm` staging texture
    /// which is then registered. That is a GPU-to-GPU copy with no CPU
    /// readback, but it is not a zero-copy atlas reference; see the module
    /// note in `app/canvas.rs` on `CanvasContext::register_texture`.
    pub fn register_canvas_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::peniko::ImageData, String> {
        validate_canvas_texture(&texture, None)?;
        let staging = self.prepare_for_atlas(&texture)?;
        let image = match staging {
            Some(staging) => self.renderer.register_texture(staging),
            None => self.renderer.register_texture(texture),
        };
        Ok(image)
    }

    /// Replaces the GPU texture backing a registered canvas image and returns
    /// the previous texture for reuse. Dimensions must match the registration.
    ///
    /// For HDR sources the returned texture is the previous `Rgba8Unorm`
    /// staging texture (the HDR source itself must be kept by the host).
    pub fn replace_canvas_texture(
        &mut self,
        image: &vello::peniko::ImageData,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        validate_canvas_texture(&texture, Some((image.width, image.height)))?;
        let staging = self.prepare_for_atlas(&texture)?;
        let source_texture = staging.unwrap_or(texture);
        let source = vello::wgpu::TexelCopyTextureInfoBase {
            texture: source_texture,
            mip_level: 0,
            origin: vello::wgpu::Origin3d::ZERO,
            aspect: vello::wgpu::TextureAspect::All,
        };
        self.renderer
            .override_image(image, Some(source))
            .map(|previous| previous.texture)
            .ok_or_else(|| "canvas texture is not registered with this renderer".to_owned())
    }

    /// Releases a texture previously registered with this renderer.
    pub fn unregister_canvas_texture(&mut self, image: vello::peniko::ImageData) {
        self.renderer.unregister_texture(image);
    }

    /// Returns `Some(staging)` when the source must be tone-mapped before
    /// Vello can sample it, `None` for SDR sources that go to the atlas as-is.
    fn prepare_for_atlas(
        &mut self,
        texture: &vello::wgpu::Texture,
    ) -> Result<Option<vello::wgpu::Texture>, String> {
        if !needs_tone_map(texture.format()) {
            return Ok(None);
        }
        let queue = Arc::clone(self.queue.as_ref().ok_or_else(|| {
            "HDR canvas texture needs a queue; construct a CanvasContext first".to_owned()
        })?);
        let device = &self.device;
        let pipeline = self
            .hdr_tone_map
            .get_or_insert_with(|| HdrToneMap::new(device));
        let staging = pipeline.tone_map_to_sdr(
            &self.device,
            &queue,
            texture,
            (texture.width(), texture.height()),
        )?;
        Ok(Some(staging))
    }
}

#[derive(Debug)]
pub enum RenderError {
    Vello(vello::Error),
    SurfaceLost,
    SurfaceValidation,
}

impl From<vello::Error> for RenderError {
    fn from(error: vello::Error) -> Self {
        Self::Vello(error)
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Vello(error) => write!(formatter, "Vello render failed: {error}"),
            Self::SurfaceLost => formatter.write_str("window surface was lost"),
            Self::SurfaceValidation => formatter.write_str("window surface validation failed"),
        }
    }
}

impl std::error::Error for RenderError {}

#[cfg(test)]
mod pipeline_cache_tests {
    use super::*;

    #[test]
    fn pipeline_cache_write_creates_parents_and_leaves_no_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_pipeline_cache_write_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let nested = dir.join("nested");
        let target = nested.join("pipeline.bin");

        write_pipeline_cache_file(&target, b"first-version");
        assert_eq!(std::fs::read(&target).unwrap(), b"first-version");

        write_pipeline_cache_file(&target, b"second-version");
        assert_eq!(std::fs::read(&target).unwrap(), b"second-version");

        let entries: Vec<_> = std::fs::read_dir(&nested)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], "pipeline.bin");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn pipeline_cache_write_rejects_symlink_destination_without_touching_target() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_pipeline_cache_symlink_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.bin");
        let link = dir.join("pipeline.bin");
        std::fs::write(&real, b"keep-me").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_pipeline_cache_file(&link, b"new-cache");

        assert_eq!(std::fs::read(&real).unwrap(), b"keep-me");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod hdr_overlay_gpu_tests {
    use super::*;

    #[test]
    fn direct_hdr_layer_composites_into_an_sdr_target() {
        use vello::wgpu::*;
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            eprintln!("no wgpu adapter; HDR overlay GPU pin skipped");
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let tex = |label, format, usage| {
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let hdr = tex(
            "hdr overlay test source",
            TextureFormat::Rgba16Float,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        );
        let target = tex(
            "hdr overlay test target",
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::STORAGE_BINDING,
        );
        let view = target.create_view(&TextureViewDescriptor::default());
        let mut engine = Engine::new(device).expect("engine");
        engine.queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
            texture: hdr,
            rect: [0.0, 0.0, 64.0, 64.0],
            direct_sdr: false,
            scissor: None,
        });
        engine
            .render_to_texture(
                device,
                queue,
                &Scene::new(),
                &view,
                64,
                64,
                vello::peniko::Color::WHITE,
            )
            .expect("direct HDR composite must not fail");
    }

    #[test]
    fn overlay_target_without_render_attachment_is_upgraded_for_compositing() {
        use vello::wgpu::*;
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            eprintln!("no wgpu adapter; overlay target usage pin skipped");
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        // Mirrors Vello's RenderSurface target: storage + sampled, no render attachment.
        let mut target = device.create_texture(&TextureDescriptor {
            label: Some("vello style target"),
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut view = target.create_view(&TextureViewDescriptor::default());
        ensure_overlay_target_usage(device, &mut target, &mut view);
        assert!(target.usage().contains(TextureUsages::RENDER_ATTACHMENT));
        assert!(target.usage().contains(TextureUsages::STORAGE_BINDING));
        assert!(target.usage().contains(TextureUsages::TEXTURE_BINDING));

        let source = device.create_texture(&TextureDescriptor {
            label: Some("overlay source"),
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut engine = Engine::new(device).expect("engine");
        engine.queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
            texture: source,
            rect: [0.0, 0.0, 64.0, 64.0],
            direct_sdr: false,
            scissor: None,
        });
        engine
            .render_to_texture(
                device,
                queue,
                &Scene::new(),
                &view,
                64,
                64,
                vello::peniko::Color::BLACK,
            )
            .expect("render with overlay layer must not hit an invalid attachment");
    }

    #[test]
    fn zero_dimension_render_and_recreate_renderer_are_safe() {
        use vello::wgpu::*;
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            eprintln!("no wgpu adapter; zero-dimension GPU pin skipped");
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let target = device.create_texture(&TextureDescriptor {
            label: Some("zero-dim fallback target"),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let view = target.create_view(&TextureViewDescriptor::default());
        let mut engine = Engine::new(device).expect("engine");
        engine
            .render_to_texture(
                device,
                queue,
                &Scene::new(),
                &view,
                0,
                0,
                vello::peniko::Color::BLACK,
            )
            .expect("0x0 render_to_texture must skip cleanly");
        engine
            .recreate_renderer(device)
            .expect("recreate_renderer must succeed");
        assert_eq!(engine.surface_retry_count(), 1);
    }
}
