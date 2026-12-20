//! GPU text decoration (gradient fill / outline / drop shadow).
//!
//! The CPU profile in `widgets::render::text` remains the pure reference and
//! the fallback when no wgpu device is available. This module is the real
//! paint path for decorated text: a glyph coverage raster is uploaded once and
//! a single WGSL fragment pass computes the gradient, the dilated outline and
//! the offset shadow, replacing the per-ink-pixel CPU loop (and its `|paint:…|`
//! string cache signature) with one draw.

use std::sync::Mutex;

use vello::wgpu::*;

use crate::text_style::{GradientGeometry, TextPaintStyle, outline_radius, shadow_pixel_offset};

/// WGSL pin: naga parses this even on hosts without a GPU adapter.
pub const TEXT_DECORATION_WGSL: &str = r#"
struct Params {
    geometry: vec4<f32>,       // width, height, ink min_x, ink max_x
    shadow_stroke: vec4<f32>,  // shadow dx, shadow dy, stroke radius, gradient kind
    base: vec4<f32>,           // reserved (base colour is already in the mask)
    shadow_color: vec4<f32>,
    stroke_color: vec4<f32>,
    counts: vec4<u32>,           // flags, stop count, 0, 0
    stop_pos: array<vec4<f32>, 8>,
    stop_color: array<vec4<f32>, 8>,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var decoration_sampler: sampler;
@group(0) @binding(2) var source_texture: texture_2d<f32>;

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
    let corner = corners[index];
    var out: VertexOut;
    out.position = vec4<f32>(corner, 0.0, 1.0);
    out.uv = vec2<f32>((corner.x + 1.0) * 0.5, 1.0 - (corner.y + 1.0) * 0.5);
    return out;
}

fn over(dst: vec4<f32>, color: vec3<f32>, alpha: f32) -> vec4<f32> {
    if (alpha > dst.a) { return vec4<f32>(color, alpha); }
    return dst;
}

fn gradient_at(t: f32) -> vec4<f32> {
    let count = p.counts.y;
    if (count == 0u) { return p.stop_color[0]; }
    let first = p.stop_pos[0].x;
    let last = p.stop_pos[count - 1u].x;
    if (t <= first) { return p.stop_color[0]; }
    if (t >= last) { return p.stop_color[count - 1u]; }
    for (var i = 0u; i < 7u; i = i + 1u) {
        if (i + 1u >= count) { break; }
        let a0 = p.stop_pos[i].x;
        let a1 = p.stop_pos[i + 1u].x;
        if (t >= a0 && t <= a1) {
            let f = clamp((t - a0) / max(a1 - a0, 1e-6), 0.0, 1.0);
            return vec4<f32>(mix(p.stop_color[i].rgb, p.stop_color[i + 1u].rgb, f), 1.0);
        }
    }
    return p.stop_color[0];
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let size = max(p.geometry.xy, vec2<f32>(1.0, 1.0));
    let base = textureSample(source_texture, decoration_sampler, uv);
    var out = vec4<f32>(0.0);

    if ((p.counts.x & 4u) != 0u) {
        let offset = vec2<f32>(p.shadow_stroke.x, p.shadow_stroke.y) / size;
        let shadow_cov = textureSample(source_texture, decoration_sampler, uv - offset).a;
        out = over(out, p.shadow_color.rgb, shadow_cov * p.shadow_color.a);
    }

    if ((p.counts.x & 2u) != 0u) {
        let radius = i32(ceil(p.shadow_stroke.z));
        var dilated = 0.0;
        for (var sy = -radius; sy <= radius; sy = sy + 1) {
            for (var sx = -radius; sx <= radius; sx = sx + 1) {
                let delta = vec2<f32>(f32(sx), f32(sy)) / size;
                dilated = max(dilated, textureSample(source_texture, decoration_sampler, uv + delta).a);
            }
        }
        out = over(out, p.stroke_color.rgb, dilated * p.stroke_color.a);
    }

    let coverage = base.a;
    var fill = base.rgb;
    if ((p.counts.x & 1u) != 0u) {
        let point = uv * size;
        var t = 0.0;
        if (u32(p.shadow_stroke.w) == 0u) {
            let span = max(p.geometry.w - p.geometry.z, 1.0);
            t = (point.x - p.geometry.z) / span;
        } else {
            t = distance(point, size * 0.5) / max(size.x * 0.5, 1.0);
        }
        fill = gradient_at(clamp(t, 0.0, 1.0)).rgb;
    }
    if (coverage >= out.a) {
        out = vec4<f32>(fill.rgb, coverage);
    }
    return out;
}
"#;

/// Cached WGSL pipeline. Created once per device and reused for every
/// decorated label in the frame.
pub struct TextDecorationGpu {
    pipeline: RenderPipeline,
    sampler: Sampler,
    bind_layout: BindGroupLayout,
}

impl TextDecorationGpu {
    pub fn new(device: &Device) -> Self {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ame text decoration shader"),
            source: ShaderSource::Wgsl(std::borrow::Cow::Borrowed(TEXT_DECORATION_WGSL)),
        });
        let bind_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ame text decoration bindings"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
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
            label: Some("ame text decoration layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ame text decoration pipeline"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("ame text decoration sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            mipmap_filter: MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            bind_layout,
        }
    }
}

fn align256(bytes: u32) -> Option<u32> {
    bytes.div_ceil(256).checked_mul(256)
}

/// Device + queue + cached pipeline, handed to the widget renderer so real
/// frames decorate glyph masks on the GPU instead of in a CPU pixel loop.
pub struct GpuDecorationHook {
    device: Device,
    queue: Queue,
    pipeline: Mutex<Option<TextDecorationGpu>>,
}

impl GpuDecorationHook {
    pub fn new(device: &Device, queue: &Queue) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipeline: Mutex::new(None),
        }
    }

    /// Decorate a glyph coverage raster and return tightly packed RGBA bytes.
    /// Returns `None` only for an empty/invalid raster or a poisoned pipeline.
    pub(crate) fn decorate(
        &self,
        mask: &[u8],
        width: u32,
        height: u32,
        paint: &TextPaintStyle,
        font_size: f32,
        scale: f32,
    ) -> Option<Vec<u8>> {
        let expected_bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())?;
        if width == 0 || height == 0 || mask.len() < expected_bytes {
            return None;
        }
        let params = decoration_params(mask, width, height, paint, font_size, scale);
        let device = &self.device;
        let queue = &self.queue;
        let mut slot = self
            .pipeline
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let pipeline = slot.get_or_insert_with(|| TextDecorationGpu::new(device));
        decorate_with_pipeline(device, queue, pipeline, mask, width, height, &params)
    }
}

#[derive(Clone, Copy)]
struct DecorationParams {
    bytes: [u8; 352],
}

fn push_f32(bytes: &mut [u8], offset: usize, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        bytes[offset + index * 4..offset + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn push_u32(bytes: &mut [u8], offset: usize, values: &[u32]) {
    for (index, value) in values.iter().enumerate() {
        bytes[offset + index * 4..offset + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn decoration_params(
    mask: &[u8],
    width: u32,
    height: u32,
    paint: &TextPaintStyle,
    font_size: f32,
    scale: f32,
) -> DecorationParams {
    let mut bytes = [0u8; 352];
    let mut min_x = u32::MAX;
    let mut max_x = 0u32;
    for y in 0..height {
        for x in 0..width {
            let alpha = mask[((y * width + x) * 4 + 3) as usize];
            if alpha > 0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    if min_x == u32::MAX {
        min_x = 0;
    }
    push_f32(
        &mut bytes,
        0,
        &[width as f32, height as f32, min_x as f32, max_x as f32],
    );
    let (dx, dy) = paint
        .shadow
        .map(|shadow| shadow_pixel_offset(shadow, font_size, scale))
        .unwrap_or((0, 0));
    let radius = paint
        .stroke
        .map(|stroke| outline_radius(stroke, font_size, scale))
        .unwrap_or(0);
    let kind = match paint.gradient.as_ref().map(|gradient| gradient.geometry) {
        Some(GradientGeometry::Radial) => 1.0,
        _ => 0.0,
    };
    push_f32(&mut bytes, 16, &[dx as f32, dy as f32, radius as f32, kind]);
    let shadow_color = paint.shadow.map(|shadow| shadow.color).unwrap_or([0; 4]);
    let stroke_color = paint.stroke.map(|stroke| stroke.color).unwrap_or([0; 4]);
    push_f32(
        &mut bytes,
        48,
        &shadow_color.map(|value| f32::from(value) / 255.0),
    );
    push_f32(
        &mut bytes,
        64,
        &stroke_color.map(|value| f32::from(value) / 255.0),
    );
    let mut flags = 0u32;
    if paint.gradient.is_some() {
        flags |= 1;
    }
    if paint.stroke.is_some() {
        flags |= 2;
    }
    if paint.shadow.is_some() {
        flags |= 4;
    }
    let stops = paint
        .gradient
        .as_ref()
        .map(|gradient| gradient.stops.as_slice())
        .unwrap_or(&[]);
    let count = stops.len().min(8);
    push_u32(&mut bytes, 80, &[flags, count as u32, 0, 0]);
    for (index, &(position, color)) in stops.iter().take(8).enumerate() {
        let position = if position.is_nan() || position < 0.0 {
            0.0
        } else if position.is_infinite() {
            1.0
        } else {
            position.clamp(0.0, 1.0)
        };
        push_f32(&mut bytes, 96 + index * 16, &[position, 0.0, 0.0, 0.0]);
        push_f32(
            &mut bytes,
            224 + index * 16,
            &color.map(|value| f32::from(value) / 255.0),
        );
    }
    DecorationParams { bytes }
}

fn decorate_with_pipeline(
    device: &Device,
    queue: &Queue,
    pipeline: &TextDecorationGpu,
    mask: &[u8],
    width: u32,
    height: u32,
    params: &DecorationParams,
) -> Option<Vec<u8>> {
    let unpadded_row = width.checked_mul(4)?;
    let row_bytes = align256(unpadded_row)?;
    let padded_bytes = row_bytes.checked_mul(height)?;
    let out_bytes = unpadded_row.checked_mul(height)?;
    let row_usize = usize::try_from(row_bytes).ok()?;
    let unpadded_usize = usize::try_from(unpadded_row).ok()?;
    let mut padded = vec![0u8; usize::try_from(padded_bytes).ok()?];
    for y in 0..height as usize {
        let src = &mask[y * unpadded_usize..(y + 1) * unpadded_usize];
        let dst = &mut padded[y * row_usize..][..unpadded_usize];
        dst.copy_from_slice(src);
    }
    let source = device.create_texture(&TextureDescriptor {
        label: Some("ame text decoration source"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &source,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        &padded,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes),
            rows_per_image: Some(height),
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let target = device.create_texture(&TextureDescriptor {
        label: Some("ame text decoration target"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let uniform = device.create_buffer(&BufferDescriptor {
        label: Some("ame text decoration params"),
        size: 352,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&uniform, 0, &params.bytes);
    let bind = device.create_bind_group(&BindGroupDescriptor {
        label: Some("ame text decoration layer"),
        layout: &pipeline.bind_layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &uniform,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(&pipeline.sampler),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::TextureView(
                    &source.create_view(&TextureViewDescriptor::default()),
                ),
            },
        ],
    });
    let readback = device.create_buffer(&BufferDescriptor {
        label: Some("ame text decoration readback"),
        size: u64::from(row_bytes * height),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("ame text decoration pass"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("ame text decoration"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &target.create_view(&TextureViewDescriptor::default()),
                resolve_target: None,
                depth_slice: None,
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
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device.poll(PollType::wait_indefinitely()).ok()?;
    receiver.recv().ok()?.ok()?;
    let mapped = slice.get_mapped_range().ok()?;
    let mut out = vec![0u8; usize::try_from(out_bytes).ok()?];
    for y in 0..height as usize {
        let src = &mapped[y * row_usize..][..unpadded_usize];
        let dst = &mut out[y * unpadded_usize..(y + 1) * unpadded_usize];
        dst.copy_from_slice(src);
    }
    drop(mapped);
    readback.unmap();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_decoration_wgsl_parses_with_naga() {
        match naga::front::wgsl::parse_str(TEXT_DECORATION_WGSL) {
            Ok(module) => {
                let stages: Vec<_> = module
                    .entry_points
                    .iter()
                    .map(|entry| (entry.name.as_str(), entry.stage))
                    .collect();
                assert!(
                    stages
                        .iter()
                        .any(|(name, stage)| *name == "vs_main"
                            && *stage == naga::ShaderStage::Vertex)
                );
                assert!(stages.iter().any(
                    |(name, stage)| *name == "fs_main" && *stage == naga::ShaderStage::Fragment
                ));
            }
            Err(error) => panic!(
                "text decoration WGSL must parse:\n{}",
                error.emit_to_string(TEXT_DECORATION_WGSL)
            ),
        }
    }

    #[test]
    fn gpu_decorates_a_real_mask_with_a_gradient() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            return; // no adapter in this environment; WGSL parse pin still holds
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let (width, height) = (64u32, 32u32);
        let mut mask = vec![0u8; (width * height * 4) as usize];
        for y in 8..24u32 {
            for x in 8..56u32 {
                let offset = ((y * width + x) * 4) as usize;
                mask[offset..offset + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let style = TextPaintStyle {
            gradient: Some(crate::text_style::GradientFill::linear(
                [255, 0, 0, 255],
                [0, 0, 255, 255],
            )),
            ..Default::default()
        };
        let hook = GpuDecorationHook::new(device, queue);
        let out = hook
            .decorate(&mask, width, height, &style, 14.0, 1.0)
            .expect("GPU decoration pass succeeds");
        let at = |x: u32, y: u32| -> Vec<u8> {
            let offset = ((y * width + x) * 4) as usize;
            out[offset..offset + 4].to_vec()
        };
        let left = at(10, 16);
        let right = at(54, 16);
        assert!(left[0] > left[2], "left stop must be red: {left:?}");
        assert!(right[2] > right[0], "right stop must be blue: {right:?}");
        assert_eq!(left[3], 255, "gradient keeps glyph coverage");
    }

    #[test]
    fn params_layout_is_wgsl_aligned() {
        let mask = vec![0u8; 16 * 16 * 4];
        let paint = TextPaintStyle {
            gradient: Some(crate::text_style::GradientFill::linear(
                [255, 0, 0, 255],
                [0, 0, 255, 255],
            )),
            stroke: None,
            shadow: None,
        };
        let params = decoration_params(&mask, 16, 16, &paint, 14.0, 1.0);
        assert_eq!(params.bytes.len(), 352);
        assert_eq!(&params.bytes[0..4], &16f32.to_le_bytes());
        assert_eq!(
            u32::from_le_bytes(params.bytes[80..84].try_into().unwrap()),
            1
        );
        assert_eq!(
            u32::from_le_bytes(params.bytes[84..88].try_into().unwrap()),
            2
        );
    }
}
