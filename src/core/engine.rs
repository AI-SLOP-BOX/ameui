use std::{num::NonZeroUsize, sync::Arc};

use vello::{AaConfig, Renderer, RendererOptions, Scene, peniko::Color, util::RenderSurface};

pub use crate::color::{
    CanvasTexturePlan, ZERO_COPY_UNSUPPORTED_REASON, canvas_format_is_supported,
    canvas_format_needs_tone_map, canvas_texture_plan, canvas_texture_plan_with_direct,
};
use crate::color::canvas_format_needs_tone_map as needs_tone_map;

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
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.flush_pipeline_cache();
    }
}

fn create_pipeline_cache(
    device: &vello::wgpu::Device,
) -> (Option<vello::wgpu::PipelineCache>, Option<std::path::PathBuf>) {
    if !device
        .features()
        .contains(vello::wgpu::Features::PIPELINE_CACHE)
    {
        return (None, None);
    }
    let path = std::env::var_os("AME_PIPELINE_CACHE_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("ame-ui-wgpu-pipeline.cache"));
    let data = std::fs::read(&path).ok();
    // SAFETY: fallback=true lets wgpu ignore stale or incompatible cache blobs safely.
    let cache = unsafe {
        device.create_pipeline_cache(&vello::wgpu::PipelineCacheDescriptor {
            label: Some("ame-ui pipeline cache"),
            data: data.as_deref(),
            fallback: true,
        })
    };
    (Some(cache), Some(path))
}

impl Engine {
    pub fn new(device: &vello::wgpu::Device) -> Result<Self, vello::Error> {
        let (pipeline_cache, pipeline_cache_path) = create_pipeline_cache(device);
        let renderer = Renderer::new(
            device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: [AaConfig::Area].into_iter().collect(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: pipeline_cache.clone(),
            },
        )?;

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
        self.last_render_passes.clear();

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
        self.last_render_passes.push(crate::gpu_profile::GpuPass::from_duration(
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
        let timer_slot = self.gpu_timer.as_mut().and_then(|t| t.begin_encode(&mut encoder));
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
        self.last_render_passes.push(crate::gpu_profile::GpuPass::from_duration(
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
            .map_or(crate::gpu_profile::GPU_TIMING_SOURCE_HOST, |t| t.timing_source())
    }

    /// Reconfigures a surface after wgpu reports it was lost. A lost surface
    /// is recoverable while the device remains valid; device loss itself
    /// requires recreating the render context and renderer.
    pub fn take_surface_retry_count(&mut self) -> u32 {
        std::mem::take(&mut self.surface_retry_count)
    }

    pub fn flush_pipeline_cache(&self) {
        if let (Some(cache), Some(path)) = (&self.pipeline_cache, &self.pipeline_cache_path)
            && let Some(bytes) = cache.get_data()
            && !bytes.is_empty()
        {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, bytes);
        }
    }

    pub fn recover_surface(
        &mut self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
    ) {
        self.surface_retry_count = self.surface_retry_count.saturating_add(1);
        context.configure_surface(surface);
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
        static KEEPALIVE: std::sync::OnceLock<vello::peniko::ImageData> = std::sync::OnceLock::new();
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
        let layers = std::mem::take(&mut self.pending_hdr_layers);
        if !layers.is_empty() {
            let overlay = self
                .hdr_overlay
                .get_or_insert_with(|| crate::core::hdr_overlay::HdrOverlay::new(device));
            overlay.composite(device, queue, target, &layers);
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
        let queue = Arc::clone(
            self.queue
                .as_ref()
                .ok_or_else(|| "HDR canvas texture needs a queue; construct a CanvasContext first".to_owned())?,
        );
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

/// Validates a Canvas texture's properties without needing a wgpu device.
///
/// This is the pure decision layer used by [`validate_canvas_texture`] and
/// pinnable in unit tests. `Rgba8Unorm` (SDR) and `Rgba16Float` (HDR) are the
/// only accepted formats; HDR sources additionally need `TEXTURE_BINDING`
/// because the fallback tone-map pass samples them on the GPU.
pub fn validate_canvas_texture_spec(
    format: vello::wgpu::TextureFormat,
    width: u32,
    height: u32,
    usage: vello::wgpu::TextureUsages,
    expected_size: Option<(u32, u32)>,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("canvas texture dimensions must be non-zero".to_owned());
    }
    if !canvas_format_is_supported(format) {
        return Err(format!(
            "canvas texture format {format:?} is not supported; expected Rgba8Unorm (SDR) or Rgba16Float (HDR)"
        ));
    }
    if !usage.contains(vello::wgpu::TextureUsages::COPY_SRC) {
        return Err("canvas texture usage must include COPY_SRC".to_owned());
    }
    if needs_tone_map(format) && !usage.contains(vello::wgpu::TextureUsages::TEXTURE_BINDING) {
        return Err(
            "Rgba16Float canvas texture usage must include TEXTURE_BINDING for the GPU tone-map pass".to_owned(),
        );
    }
    if let Some((expected_width, expected_height)) = expected_size
        && (width, height) != (expected_width, expected_height)
    {
        return Err(format!(
            "canvas texture size changed from {expected_width}x{expected_height} to {width}x{height}; register a new canvas image"
        ));
    }
    Ok(())
}

/// Validates a real wgpu texture before it is registered as a Canvas image.
pub fn validate_canvas_texture(
    texture: &vello::wgpu::Texture,
    expected_size: Option<(u32, u32)>,
) -> Result<(), String> {
    validate_canvas_texture_spec(
        texture.format(),
        texture.width(),
        texture.height(),
        texture.usage(),
        expected_size,
    )
}

const HDR_TONE_MAP_WGSL: &str = r#"
@group(0) @binding(0) var hdr_sampler: sampler;
@group(0) @binding(1) var hdr_texture: texture_2d<f32>;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = corners[index];
    var out: VertexOut;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5);
    return out;
}

fn reinhard(value: f32) -> f32 {
    if (value <= 0.0) {
        return 0.0;
    }
    return value / (1.0 + value);
}

fn linear_to_srgb(value: f32) -> f32 {
    if (value <= 0.0031308) {
        return value * 12.92;
    }
    return 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv);
    let mapped = vec3<f32>(reinhard(hdr.r), reinhard(hdr.g), reinhard(hdr.b));
    return vec4<f32>(
        linear_to_srgb(mapped.r),
        linear_to_srgb(mapped.g),
        linear_to_srgb(mapped.b),
        clamp(hdr.a, 0.0, 1.0),
    );
}
"#;

/// GPU tone-map pass used for HDR canvas sources.
///
/// Vello 0.11 hard-codes its image atlas to `Rgba8Unorm` (`ImageFormat::Rgba8`)
/// and `register_texture` only accepts that format, so an `Rgba16Float` source
/// cannot be sampled zero-copy. This pass renders the source into an
/// `Rgba8Unorm` staging texture with a Reinhard curve (matching the scalar
/// helper in `core::color`) followed by linear-to-sRGB encoding, then Vello
/// registers that staging texture. No CPU readback is involved.
struct HdrToneMap {
    pipeline: vello::wgpu::RenderPipeline,
    sampler: vello::wgpu::Sampler,
}

impl HdrToneMap {
    fn new(device: &vello::wgpu::Device) -> Self {
        use vello::wgpu::*;

        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ame hdr canvas tone-map shader"),
            source: ShaderSource::Wgsl(std::borrow::Cow::Borrowed(HDR_TONE_MAP_WGSL)),
        });
        let bind_group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ame hdr canvas tone-map bindings"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ame hdr canvas tone-map layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let target = ColorTargetState {
            format: TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: ColorWrites::ALL,
        };
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ame hdr canvas tone-map pipeline"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(target)],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("ame hdr canvas tone-map sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, sampler }
    }

    fn tone_map_to_sdr(
        &self,
        device: &vello::wgpu::Device,
        queue: &vello::wgpu::Queue,
        source: &vello::wgpu::Texture,
        (width, height): (u32, u32),
    ) -> Result<vello::wgpu::Texture, String> {
        use vello::wgpu::*;

        let staging = device.create_texture(&TextureDescriptor {
            label: Some("ame hdr canvas sdr staging"),
            size: Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_SRC
                | TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let source_view = source.create_view(&TextureViewDescriptor::default());
        let staging_view = staging.create_view(&TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("ame hdr canvas tone-map bind group"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&source_view),
                },
            ],
        });
        let mut encoder =
            device.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("ame hdr canvas tone-map"),
            });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("ame hdr canvas tone-map pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &staging_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        Ok(staging)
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
mod tests {
    use super::*;
    use vello::wgpu::{TextureFormat as Fmt, TextureUsages as Usage};

    #[test]
    fn sdr_and_hdr_formats_pass_validate_canvas_texture_spec() {
        let copy_src = Usage::COPY_SRC;
        validate_canvas_texture_spec(Fmt::Rgba8Unorm, 64, 32, copy_src, None)
            .expect("Rgba8Unorm is the SDR path");
        validate_canvas_texture_spec(
            Fmt::Rgba16Float,
            64,
            32,
            copy_src | Usage::TEXTURE_BINDING,
            None,
        )
        .expect("Rgba16Float is the HDR path");
        validate_canvas_texture_spec(
            Fmt::Rgba8Unorm,
            64,
            32,
            copy_src,
            Some((64, 32)),
        )
        .expect("matching size is accepted");
    }

    #[test]
    fn unsupported_format_is_rejected_with_an_honest_error() {
        let error = validate_canvas_texture_spec(Fmt::Rgba8Uint, 4, 4, Usage::COPY_SRC, None)
            .expect_err("Rgba8Uint is not a canvas format");
        assert!(error.contains("Rgba8Uint"), "{error}");
        assert!(error.contains("not supported"), "{error}");
        assert!(error.contains("Rgba8Unorm"), "{error}");
        assert!(error.contains("Rgba16Float"), "{error}");
    }

    #[test]
    fn hdr_source_needs_binding_and_copy_src() {
        let error = validate_canvas_texture_spec(Fmt::Rgba16Float, 4, 4, Usage::COPY_SRC, None)
            .expect_err("HDR tone-map needs TEXTURE_BINDING");
        assert!(error.contains("TEXTURE_BINDING"), "{error}");

        let error = validate_canvas_texture_spec(
            Fmt::Rgba8Unorm,
            4,
            4,
            Usage::TEXTURE_BINDING,
            None,
        )
        .expect_err("Vello atlas copy needs COPY_SRC");
        assert!(error.contains("COPY_SRC"), "{error}");
    }

    #[test]
    fn zero_size_and_size_change_are_rejected() {
        let error = validate_canvas_texture_spec(
            Fmt::Rgba8Unorm,
            0,
            4,
            Usage::COPY_SRC,
            None,
        )
        .expect_err("zero width must be rejected");
        assert!(error.contains("non-zero"), "{error}");

        let error = validate_canvas_texture_spec(
            Fmt::Rgba16Float,
            8,
            4,
            Usage::COPY_SRC | Usage::TEXTURE_BINDING,
            Some((16, 4)),
        )
        .expect_err("size change must be rejected");
        assert!(error.contains("size changed"), "{error}");
    }

    #[test]
    fn hdr_tone_map_wgsl_parses_with_naga() {
        match naga::front::wgsl::parse_str(HDR_TONE_MAP_WGSL) {
            Ok(module) => {
                // Naga keeps entry-point functions out of `module.functions`,
                // so pin the parsed stages by name instead of a function count.
                let stages: Vec<_> = module
                    .entry_points
                    .iter()
                    .map(|entry| (entry.name.as_str(), entry.stage))
                    .collect();
                assert!(
                    stages.iter().any(|(name, stage)| *name == "vs_main"
                        && *stage == naga::ShaderStage::Vertex),
                    "missing vertex entry point: {stages:?}"
                );
                assert!(
                    stages.iter().any(|(name, stage)| *name == "fs_main"
                        && *stage == naga::ShaderStage::Fragment),
                    "missing fragment entry point: {stages:?}"
                );
            }
            Err(error) => panic!(
                "HDR tone-map WGSL must parse:\n{}",
                error.emit_to_string(HDR_TONE_MAP_WGSL)
            ),
        }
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
        let tex = |label, format, usage| device.create_texture(&TextureDescriptor {
            label: Some(label), size: Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format, usage, view_formats: &[],
        });
        let hdr = tex("hdr overlay test source", TextureFormat::Rgba16Float, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC);
        let target = tex("hdr overlay test target", TextureFormat::Rgba8Unorm, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::STORAGE_BINDING);
        let view = target.create_view(&TextureViewDescriptor::default());
        let mut engine = Engine::new(device).expect("engine");
        engine.queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
            texture: hdr,
            rect: [0.0, 0.0, 64.0, 64.0],
        });
        engine
            .render_to_texture(device, queue, &Scene::new(), &view, 64, 64, vello::peniko::Color::WHITE)
            .expect("direct HDR composite must not fail");
    }
}
