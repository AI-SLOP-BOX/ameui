//! Direct HDR overlay pass (REQ-541).
//!
//! Vello 0.11's image atlas is `Rgba8Unorm` only, so an `Rgba16Float` canvas
//! cannot be sampled zero-copy through a Vello `Scene`. This pass composites
//! registered wide-range textures straight into the frame's wgpu target with
//! a GPU tone map and alpha blend — no atlas copy and no CPU readback.

use vello::wgpu::*;

/// The WGSL is pinned with `naga` in this module so a typo fails tests even on
/// hosts without a GPU adapter.
pub(super) const HDR_OVERLAY_WGSL: &str = r#"
@group(0) @binding(0) var hdr_sampler: sampler;
@group(0) @binding(1) var hdr_texture: texture_2d<f32>;
@group(0) @binding(2) var<uniform> uv_rect: vec4<f32>;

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
    if (value <= 0.0) { return 0.0; }
    return value / (1.0 + value);
}

fn linear_to_srgb(value: f32) -> f32 {
    if (value <= 0.0031308) { return value * 12.92; }
    return 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let uv = uv_rect.xy + in.uv * uv_rect.zw;
    let hdr = textureSample(hdr_texture, hdr_sampler, uv);
    let alpha = clamp(hdr.a, 0.0, 1.0);
    let r = linear_to_srgb(reinhard(hdr.r));
    let g = linear_to_srgb(reinhard(hdr.g));
    let b = linear_to_srgb(reinhard(hdr.b));
    return vec4<f32>(r * alpha, g * alpha, b * alpha, alpha);
}

@fragment
fn fs_direct(in: VertexOut) -> @location(0) vec4<f32> {
    let uv = uv_rect.xy + in.uv * uv_rect.zw;
    let texel = textureSample(hdr_texture, hdr_sampler, uv);
    let alpha = clamp(texel.a, 0.0, 1.0);
    return vec4<f32>(texel.rgb * alpha, alpha);
}
"#;

/// One wide-range texture and its physical-pixel destination rectangle.
#[derive(Debug, Clone)]
pub struct HdrOverlayLayer {
    pub texture: Texture,
    /// `[x, y, width, height]` in physical pixels of the render target.
    pub rect: [f32; 4],
    /// When true, bypasses Reinhard + linear_to_srgb tone-mapping (for SDR `Rgba8Unorm` video/3D/comp textures).
    pub direct_sdr: bool,
    /// Optional physical-pixel scissor rect `[x, y, width, height]`.
    pub scissor: Option<[u32; 4]>,
}

/// Pure geometry check used before a layer reaches the GPU.
pub fn layer_rect_is_valid(rect: [f32; 4]) -> bool {
    rect.iter().all(|value| value.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0
}

/// Lazily created pipeline for direct HDR-to-target compositing.
pub struct HdrOverlay {
    pipeline: RenderPipeline,
    direct_pipeline: RenderPipeline,
    sampler: Sampler,
    bind_layout: BindGroupLayout,
}

impl HdrOverlay {
    pub fn new(device: &Device) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ame hdr overlay shader"),
            source: ShaderSource::Wgsl(std::borrow::Cow::Borrowed(HDR_OVERLAY_WGSL)),
        });
        let bind_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ame hdr overlay bindings"),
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
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ame hdr overlay layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ame hdr overlay pipeline"),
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
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let direct_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ame direct gpu overlay pipeline"),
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
                entry_point: Some("fs_direct"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("ame hdr overlay sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            direct_pipeline,
            sampler,
            bind_layout,
        }
    }

    /// Composite all queued layers onto `target` in submission order.
    pub fn composite(
        &self,
        device: &Device,
        queue: &Queue,
        target: &TextureView,
        target_size: (u32, u32),
        layers: &[HdrOverlayLayer],
    ) {
        if layers.is_empty() {
            return;
        }
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("ame hdr overlay composite"),
        });
        let mut layer_uniforms: Vec<Buffer> = Vec::new();
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("ame hdr overlay pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (target_w, target_h) = (target_size.0.max(1), target_size.1.max(1));
            let target_w_f = target_w as f32;
            let target_h_f = target_h as f32;
            for layer in layers {
                if !layer_rect_is_valid(layer.rect) {
                    continue;
                }
                let (sx, sy, sw, sh) = match layer.scissor {
                    Some([x, y, w, h]) => {
                        let cx = x.min(target_w);
                        let cy = y.min(target_h);
                        let cw = w.min(target_w.saturating_sub(cx));
                        let ch = h.min(target_h.saturating_sub(cy));
                        if cw == 0 || ch == 0 {
                            continue;
                        }
                        (cx, cy, cw, ch)
                    }
                    None => (0, 0, target_w, target_h),
                };
                let vx = layer.rect[0].clamp(0.0, target_w_f);
                let vy = layer.rect[1].clamp(0.0, target_h_f);
                let vright = (layer.rect[0] + layer.rect[2]).clamp(0.0, target_w_f);
                let vbottom = (layer.rect[1] + layer.rect[3]).clamp(0.0, target_h_f);
                if vright <= vx || vbottom <= vy {
                    continue;
                }
                // The viewport is clamped to the target, so the shader must
                // sample only the matching sub-rect of the source texture
                // instead of stretching the whole layer into the visible part.
                let u0 = ((vx - layer.rect[0]) / layer.rect[2]).clamp(0.0, 1.0);
                let u1 = ((vright - layer.rect[0]) / layer.rect[2]).clamp(0.0, 1.0);
                let v0 = ((vy - layer.rect[1]) / layer.rect[3]).clamp(0.0, 1.0);
                let v1 = ((vbottom - layer.rect[1]) / layer.rect[3]).clamp(0.0, 1.0);
                let mut uv_bytes = [0u8; 16];
                uv_bytes[0..4].copy_from_slice(&u0.to_le_bytes());
                uv_bytes[4..8].copy_from_slice(&v0.to_le_bytes());
                uv_bytes[8..12].copy_from_slice(&(u1 - u0).to_le_bytes());
                uv_bytes[12..16].copy_from_slice(&(v1 - v0).to_le_bytes());
                let uv_buffer = device.create_buffer(&BufferDescriptor {
                    label: Some("ame hdr overlay uv rect"),
                    size: 16,
                    usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&uv_buffer, 0, &uv_bytes);
                pass.set_pipeline(if layer.direct_sdr {
                    &self.direct_pipeline
                } else {
                    &self.pipeline
                });
                let view = layer.texture.create_view(&TextureViewDescriptor::default());
                let bind = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("ame hdr overlay layer"),
                    layout: &self.bind_layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::Sampler(&self.sampler),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(&view),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: BindingResource::Buffer(BufferBinding {
                                buffer: &uv_buffer,
                                offset: 0,
                                size: None,
                            }),
                        },
                    ],
                });
                pass.set_bind_group(0, &bind, &[]);
                pass.set_scissor_rect(sx, sy, sw, sh);
                pass.set_viewport(vx, vy, vright - vx, vbottom - vy, 0.0, 1.0);
                pass.draw(0..3, 0..1);
                layer_uniforms.push(uv_buffer);
            }
        }
        queue.submit(Some(encoder.finish()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_overlay_wgsl_parses_with_naga() {
        match naga::front::wgsl::parse_str(HDR_OVERLAY_WGSL) {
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
                assert!(
                    stages.iter().any(|(name, stage)| *name == "fs_direct"
                        && *stage == naga::ShaderStage::Fragment)
                );
            }
            Err(error) => panic!(
                "HDR overlay WGSL must parse:\n{}",
                error.emit_to_string(HDR_OVERLAY_WGSL)
            ),
        }
    }

    #[test]
    fn overlay_rect_rejects_degenerate_and_nonfinite_boxes() {
        assert!(layer_rect_is_valid([0.0, 0.0, 64.0, 64.0]));
        assert!(!layer_rect_is_valid([0.0, 0.0, 0.0, 64.0]));
        assert!(!layer_rect_is_valid([f32::NAN, 0.0, 64.0, 64.0]));
    }

    #[test]
    fn direct_sdr_overlay_passes_through_colors_and_honors_scissor_clip() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            eprintln!("no wgpu adapter; direct SDR overlay GPU pin skipped");
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let (w, h) = (64u32, 64u32);
        let src_tex = device.create_texture(&TextureDescriptor {
            label: Some("direct sdr source"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let src_pixels = [200u8, 100, 50, 255].repeat((w * h) as usize);
        queue.write_texture(
            src_tex.as_image_copy(),
            &src_pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        let dst_tex = device.create_texture(&TextureDescriptor {
            label: Some("direct sdr target"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bg_pixels = [10u8, 20, 30, 255].repeat((w * h) as usize);
        queue.write_texture(
            dst_tex.as_image_copy(),
            &bg_pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        let dst_view = dst_tex.create_view(&TextureViewDescriptor::default());
        let overlay = HdrOverlay::new(device);
        overlay.composite(
            device,
            queue,
            &dst_view,
            (w, h),
            &[HdrOverlayLayer {
                texture: src_tex,
                rect: [0.0, 0.0, w as f32, h as f32],
                direct_sdr: true,
                scissor: Some([16, 16, 32, 32]),
            }],
        );

        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("direct sdr readback"),
            size: (w * h * 4) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            dst_tex.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let idx = ((y * w + x) * 4) as usize;
            [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
        };
        assert_eq!(
            pixel(24, 24),
            [200, 100, 50, 255],
            "inside scissor must preserve exact SDR RGB"
        );
        assert_eq!(
            pixel(4, 4),
            [10, 20, 30, 255],
            "outside scissor must remain untouched"
        );
    }

    #[test]
    fn partially_clipped_overlay_samples_only_the_visible_source_subrect() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let (w, h) = (64u32, 8u32);
        let src_tex = device.create_texture(&TextureDescriptor {
            label: Some("clipped overlay source"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut src_pixels = Vec::with_capacity((w * h * 4) as usize);
        for _y in 0..h {
            for x in 0..w {
                if x < w / 2 {
                    src_pixels.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    src_pixels.extend_from_slice(&[0, 0, 255, 255]);
                }
            }
        }
        queue.write_texture(
            src_tex.as_image_copy(),
            &src_pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let dst_tex = device.create_texture(&TextureDescriptor {
            label: Some("clipped overlay target"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let blank = vec![0u8; (w * h * 4) as usize];
        queue.write_texture(
            dst_tex.as_image_copy(),
            &blank,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let dst_view = dst_tex.create_view(&TextureViewDescriptor::default());
        HdrOverlay::new(device).composite(
            device,
            queue,
            &dst_view,
            (w, h),
            &[HdrOverlayLayer {
                texture: src_tex,
                // Only the right half (source columns 32..64) is on-target.
                rect: [-32.0, 0.0, 64.0, h as f32],
                direct_sdr: true,
                scissor: None,
            }],
        );
        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("clipped overlay readback"),
            size: (w * h * 4) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            dst_tex.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let idx = ((4 * w + 2) * 4) as usize;
        assert_eq!(
            [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]],
            [0, 0, 255, 255],
            "visible half must show the source's right half, not a stretched copy"
        );
    }
}
