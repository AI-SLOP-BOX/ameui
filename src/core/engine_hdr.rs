use crate::color::{canvas_format_is_supported, canvas_format_needs_tone_map as needs_tone_map};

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

/// Validates the properties a Canvas texture needs for *direct* GPU overlay
/// compositing (`composite_gpu_texture` / `composite_hdr_texture`).
///
/// Those paths sample the source in a render pass instead of letting Vello
/// copy it into its image atlas, so they need `TEXTURE_BINDING` but must not
/// require `COPY_SRC` (which only the atlas copy path uses).
pub fn validate_overlay_texture_spec(
    format: vello::wgpu::TextureFormat,
    width: u32,
    height: u32,
    usage: vello::wgpu::TextureUsages,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("overlay texture dimensions must be non-zero".to_owned());
    }
    if !canvas_format_is_supported(format) {
        return Err(format!(
            "overlay texture format {format:?} is not supported; expected Rgba8Unorm (SDR) or Rgba16Float (HDR)"
        ));
    }
    if !usage.contains(vello::wgpu::TextureUsages::TEXTURE_BINDING) {
        return Err("overlay texture usage must include TEXTURE_BINDING".to_owned());
    }
    Ok(())
}

/// Validates a real wgpu texture for direct overlay compositing.
pub fn validate_overlay_texture(texture: &vello::wgpu::Texture) -> Result<(), String> {
    validate_overlay_texture_spec(
        texture.format(),
        texture.width(),
        texture.height(),
        texture.usage(),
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
pub(super) struct HdrToneMap {
    pipeline: vello::wgpu::RenderPipeline,
    sampler: vello::wgpu::Sampler,
}

impl HdrToneMap {
    pub(super) fn new(device: &vello::wgpu::Device) -> Self {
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

    pub(super) fn tone_map_to_sdr(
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
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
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
        validate_canvas_texture_spec(Fmt::Rgba8Unorm, 64, 32, copy_src, Some((64, 32)))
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

        let error =
            validate_canvas_texture_spec(Fmt::Rgba8Unorm, 4, 4, Usage::TEXTURE_BINDING, None)
                .expect_err("Vello atlas copy needs COPY_SRC");
        assert!(error.contains("COPY_SRC"), "{error}");
    }

    #[test]
    fn zero_size_and_size_change_are_rejected() {
        let error = validate_canvas_texture_spec(Fmt::Rgba8Unorm, 0, 4, Usage::COPY_SRC, None)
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
    fn overlay_validation_requires_sampling_but_not_atlas_copy() {
        let binding = Usage::TEXTURE_BINDING;
        validate_overlay_texture_spec(Fmt::Rgba8Unorm, 64, 32, binding)
            .expect("SDR overlay sources only need TEXTURE_BINDING");
        validate_overlay_texture_spec(Fmt::Rgba16Float, 64, 32, binding)
            .expect("HDR overlay sources only need TEXTURE_BINDING");

        let error = validate_overlay_texture_spec(Fmt::Rgba8Unorm, 64, 32, Usage::COPY_SRC)
            .expect_err("missing TEXTURE_BINDING must be rejected");
        assert!(error.contains("TEXTURE_BINDING"), "{error}");
        assert!(
            validate_overlay_texture_spec(Fmt::Rgba8Uint, 4, 4, binding).is_err(),
            "unsupported format must be rejected"
        );
        assert!(
            validate_overlay_texture_spec(Fmt::Rgba8Unorm, 0, 4, binding).is_err(),
            "zero width must be rejected"
        );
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
                    stages
                        .iter()
                        .any(|(name, stage)| *name == "vs_main"
                            && *stage == naga::ShaderStage::Vertex),
                    "missing vertex entry point: {stages:?}"
                );
                assert!(
                    stages
                        .iter()
                        .any(|(name, stage)| *name == "fs_main"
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
