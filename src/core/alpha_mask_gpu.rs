//! GPU implementation of the REQ-443 gradient alpha mask.
//!
//! The CPU profile in `crate::alpha_mask` remains the pure reference and the
//! fallback for readback buffers. This module is the real paint path: one
//! fullscreen fragment pass computes the same smoothstep per pixel on the GPU,
//! so a 4K scene costs one draw instead of `width * height` CPU evaluations.

use vello::wgpu::*;

/// WGSL pin: naga parses this even on hosts without a GPU adapter.
pub const ALPHA_MASK_WGSL: &str = r#"
struct MaskParams {
    size: vec2<f32>,
    fade: f32,
    edges: u32,
};
@group(0) @binding(0) var<uniform> mask_params: MaskParams;
@group(0) @binding(1) var source_sampler: sampler;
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
    let p = corners[index];
    var out: VertexOut;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5);
    return out;
}

fn edge_alpha(distance: f32, fade: f32) -> f32 {
    if (fade <= 0.0) { return 1.0; }
    let t = clamp(distance / fade, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let pixel = in.uv * mask_params.size;
    var alpha = 1.0;
    if ((mask_params.edges & 1u) != 0u) { alpha *= edge_alpha(pixel.y, mask_params.fade); }
    if ((mask_params.edges & 2u) != 0u) { alpha *= edge_alpha(mask_params.size.y - pixel.y, mask_params.fade); }
    if ((mask_params.edges & 4u) != 0u) { alpha *= edge_alpha(pixel.x, mask_params.fade); }
    if ((mask_params.edges & 8u) != 0u) { alpha *= edge_alpha(mask_params.size.x - pixel.x, mask_params.fade); }
    let src = textureSample(source_texture, source_sampler, in.uv);
    return vec4<f32>(src.rgb, src.a * clamp(alpha, 0.0, 1.0));
}
"#;

/// Lazily created pipeline applying the mask in one draw call.
pub struct AlphaMaskGpu {
    pipeline: RenderPipeline,
    sampler: Sampler,
    bind_layout: BindGroupLayout,
}

impl AlphaMaskGpu {
    pub fn new(device: &Device) -> Self {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ame alpha mask shader"),
            source: ShaderSource::Wgsl(std::borrow::Cow::Borrowed(ALPHA_MASK_WGSL)),
        });
        let bind_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ame alpha mask bindings"),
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
            label: Some("ame alpha mask layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ame alpha mask pipeline"),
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
            label: Some("ame alpha mask sampler"),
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

    /// Render `source` into `target` with the edge fade applied on the GPU.
    pub fn apply(
        &self,
        device: &Device,
        queue: &Queue,
        source: &TextureView,
        target: &TextureView,
        mask: &crate::alpha_mask::MaskRect,
    ) {
        let params = device.create_buffer(&BufferDescriptor {
            label: Some("ame alpha mask params"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &params,
            0,
            &[
                mask.width.to_le_bytes(),
                mask.height.to_le_bytes(),
                mask.fade.to_le_bytes(),
                u32::from(mask.edges).to_le_bytes(),
            ]
            .concat(),
        );
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: Some("ame alpha mask layer"),
            layout: &self.bind_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &params,
                        offset: 0,
                        size: None,
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(source),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("ame alpha mask pass"),
        });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("ame alpha mask"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: target,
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_mask_wgsl_parses_with_naga() {
        match naga::front::wgsl::parse_str(ALPHA_MASK_WGSL) {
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
                "alpha mask WGSL must parse:\n{}",
                error.emit_to_string(ALPHA_MASK_WGSL)
            ),
        }
    }
}
