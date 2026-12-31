//! GPU execution adapter for `PaintEffect(kind: shader)` / `ShaderSpec` (#152).
//!
//! Compiles and executes user-declared WGSL fragment entrypoints on the active
//! `wgpu::Device` + `wgpu::Queue`, binding declared `@group(G) @binding(B)`
//! uniform buffers (`f32`, `vec2<f32>`, `vec3<f32>`, `vec4<f32>`, `i32`, and
//! built-ins `time`, `resolution`, `pointer`), and returns RGBA8 pixels for
//! compositing into the Vello scene.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use vello::wgpu::*;

use crate::shader_effect::{BuiltinUniform, ShaderEffectNode, UniformSource, UniformValue};

const FULLSCREEN_VERTEX_FN: &str = "ame_shader_vs_main";
const FULLSCREEN_VERTEX_PRELUDE: &str = r#"
struct AmeShaderVsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn ame_shader_vs_main(@builtin(vertex_index) index: u32) -> AmeShaderVsOut {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let corner = corners[index];
    var out: AmeShaderVsOut;
    out.position = vec4<f32>(corner, 0.0, 1.0);
    out.uv = vec2<f32>((corner.x + 1.0) * 0.5, 1.0 - (corner.y + 1.0) * 0.5);
    return out;
}
"#;

#[derive(Clone)]
struct UniformSlot {
    binding: u32,
    name: String,
}

struct CompiledShader {
    pipeline: RenderPipeline,
    bind_group_layouts: Vec<(u32, BindGroupLayout, Vec<UniformSlot>)>,
}

/// Thread-safe GPU shader runner installed on `WidgetRenderer` when a `wgpu`
/// device and queue are active (native window or headless `UiTestHarness`).
pub struct GpuShaderHook {
    device: Device,
    queue: Queue,
    pipelines: Mutex<HashMap<u64, Result<CompiledShader, String>>>,
    pixel_cache: Mutex<HashMap<u64, Vec<u8>>>,
}

type GroupUniformSlot = (u32, [u8; 16]);
type GroupUniformBuffer = (u32, Vec<GroupUniformSlot>);

impl GpuShaderHook {
    pub fn new(device: &Device, queue: &Queue) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipelines: Mutex::new(HashMap::new()),
            pixel_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn render_shader(
        &self,
        node: &ShaderEffectNode,
        width: u32,
        height: u32,
        time_secs: f32,
        pointer_uv: [f32; 2],
    ) -> Result<Vec<u8>, String> {
        let width = width.max(1);
        let height = height.max(1);
        let pipeline_key = hash_pipeline_key(node.wgsl_source(), &node.entrypoint);

        // Compile/cache pipeline if needed.
        {
            let mut cache = self
                .pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.entry(pipeline_key).or_insert_with(|| {
                compile_shader_pipeline(&self.device, node.wgsl_source(), &node.entrypoint)
            });
            if let Some(Err(err)) = cache.get(&pipeline_key) {
                return Err(err.clone());
            }
        }

        // Compute uniform buffers and pixel cache key.
        let mut group_buffers: Vec<GroupUniformBuffer> = Vec::new();
        {
            let cache = self
                .pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let compiled = cache
                .get(&pipeline_key)
                .and_then(|res| res.as_ref().ok())
                .ok_or_else(|| "missing compiled shader pipeline".to_owned())?;
            for (group, _layout, slots) in &compiled.bind_group_layouts {
                let mut entries = Vec::with_capacity(slots.len());
                for slot in slots {
                    let bytes =
                        encode_uniform_slot(&slot.name, node, width, height, time_secs, pointer_uv);
                    entries.push((slot.binding, bytes));
                }
                group_buffers.push((*group, entries));
            }
        }

        let pixel_key = hash_pixel_key(pipeline_key, width, height, &group_buffers);
        if let Some(cached) = self
            .pixel_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&pixel_key)
            .cloned()
        {
            return Ok(cached);
        }

        let pixels = {
            let cache = self
                .pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let compiled = cache
                .get(&pipeline_key)
                .and_then(|res| res.as_ref().ok())
                .ok_or_else(|| "missing compiled shader pipeline".to_owned())?;
            execute_shader_pass(
                &self.device,
                &self.queue,
                compiled,
                &group_buffers,
                width,
                height,
            )?
        };

        let mut px_cache = self
            .pixel_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if px_cache.len() > 128 {
            px_cache.clear();
        }
        px_cache.insert(pixel_key, pixels.clone());
        Ok(pixels)
    }
}

/// Validates WGSL source and verifies that `entrypoint` is a declared
/// fragment entry point using `naga`.
pub fn validate_wgsl_fragment_entrypoint(wgsl: &str, entrypoint: &str) -> Result<(), String> {
    let module = naga::front::wgsl::parse_str(wgsl)
        .map_err(|err| format!("WGSL parse error: {}", err.emit_to_string(wgsl)))?;
    let has_fragment = module
        .entry_points
        .iter()
        .any(|ep| ep.name == entrypoint && ep.stage == naga::ShaderStage::Fragment);
    if !has_fragment {
        return Err(format!(
            "WGSL shader does not declare a `@fragment` entrypoint named `{entrypoint}`"
        ));
    }
    Ok(())
}

fn uniform_type_size(module: &naga::Module, handle: naga::Handle<naga::Type>) -> Option<u32> {
    match &module.types[handle].inner {
        naga::TypeInner::Scalar(scalar) => Some(u32::from(scalar.width)),
        naga::TypeInner::Vector { size, scalar } => {
            Some(u32::from(scalar.width) * u32::from(*size))
        }
        _ => None,
    }
}

fn compile_shader_pipeline(
    device: &Device,
    wgsl: &str,
    entrypoint: &str,
) -> Result<CompiledShader, String> {
    let parsed = naga::front::wgsl::parse_str(wgsl)
        .map_err(|err| format!("WGSL parse error: {}", err.emit_to_string(wgsl)))?;

    let fragment_entry = parsed
        .entry_points
        .iter()
        .find(|ep| ep.name == entrypoint && ep.stage == naga::ShaderStage::Fragment)
        .map(|ep| ep.name.clone())
        .ok_or_else(|| {
            format!("WGSL shader does not declare a `@fragment` entrypoint named `{entrypoint}`")
        })?;

    let (full_wgsl, vertex_entry) = if let Some(vs) = parsed
        .entry_points
        .iter()
        .find(|ep| ep.stage == naga::ShaderStage::Vertex)
    {
        (wgsl.to_owned(), vs.name.clone())
    } else {
        (
            format!("{FULLSCREEN_VERTEX_PRELUDE}\n{wgsl}"),
            FULLSCREEN_VERTEX_FN.to_owned(),
        )
    };

    // Discover all `@group(G) @binding(B) var<uniform> name: ...` slots.
    let mut by_group: BTreeMap<u32, Vec<UniformSlot>> = BTreeMap::new();
    for (_handle, var) in parsed.global_variables.iter() {
        if var.space != naga::AddressSpace::Uniform {
            continue;
        }
        let Some(ref binding) = var.binding else {
            continue;
        };
        let name = var
            .name
            .clone()
            .unwrap_or_else(|| format!("binding_{}", binding.binding));
        let Some(type_size) = uniform_type_size(&parsed, var.ty) else {
            return Err(format!(
                "uniform `{name}` uses an unsupported WGSL layout; only scalar and vector uniforms up to 16 bytes are supported"
            ));
        };
        if type_size > 16 {
            return Err(format!(
                "uniform `{name}` requires {type_size} bytes, but paint-effect uniforms support at most 16 bytes"
            ));
        }
        by_group
            .entry(binding.group)
            .or_default()
            .push(UniformSlot {
                binding: binding.binding,
                name,
            });
    }
    for slots in by_group.values_mut() {
        slots.sort_by_key(|s| s.binding);
    }

    let scope = device.push_error_scope(ErrorFilter::Validation);
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("ameui_paint_effect_shader"),
        source: ShaderSource::Wgsl(full_wgsl.into()),
    });

    let mut bind_group_layouts = Vec::with_capacity(by_group.len());
    for (group, slots) in by_group {
        let entries: Vec<BindGroupLayoutEntry> = slots
            .iter()
            .map(|slot| BindGroupLayoutEntry {
                binding: slot.binding,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ameui_paint_effect_shader_bgl"),
            entries: &entries,
        });
        bind_group_layouts.push((group, layout, slots));
    }

    // Build contiguous layout slice up to max group index if needed.
    let max_group = bind_group_layouts.iter().map(|(g, _, _)| *g).max();
    let empty_layout = max_group.map(|_| {
        device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ameui_paint_effect_shader_empty_bgl"),
            entries: &[],
        })
    });
    let mut layout_refs: Vec<Option<&BindGroupLayout>> = Vec::new();
    if let Some(max_g) = max_group {
        for g in 0..=max_g {
            if let Some((_, layout, _)) = bind_group_layouts.iter().find(|(grp, _, _)| *grp == g) {
                layout_refs.push(Some(layout));
            } else {
                layout_refs.push(empty_layout.as_ref());
            }
        }
    }

    let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("ameui_paint_effect_shader_pl"),
        bind_group_layouts: &layout_refs,
        immediate_size: 0,
    });

    let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("ameui_paint_effect_shader_pipeline"),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module: &module,
            entry_point: Some(&vertex_entry),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some(&fragment_entry),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });

    if let Some(err) = pollster::block_on(scope.pop()) {
        return Err(format!("wgpu shader validation error: {err}"));
    }

    Ok(CompiledShader {
        pipeline,
        bind_group_layouts,
    })
}

fn execute_shader_pass(
    device: &Device,
    queue: &Queue,
    compiled: &CompiledShader,
    group_buffers: &[GroupUniformBuffer],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let target = device.create_texture(&TextureDescriptor {
        label: Some("ameui_paint_effect_shader_rt"),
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
    let target_view = target.create_view(&TextureViewDescriptor::default());

    let mut bind_groups: Vec<(u32, BindGroup)> =
        Vec::with_capacity(compiled.bind_group_layouts.len());
    for (group, layout, _slots) in &compiled.bind_group_layouts {
        let Some((_, entries_data)) = group_buffers.iter().find(|(g, _)| g == group) else {
            continue;
        };
        let mut buffers = Vec::with_capacity(entries_data.len());
        for (binding, data) in entries_data {
            let buf = device.create_buffer(&BufferDescriptor {
                label: Some("ameui_paint_effect_uniform"),
                size: 16,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buf, 0, data);
            buffers.push((*binding, buf));
        }
        let bg_entries: Vec<BindGroupEntry<'_>> = buffers
            .iter()
            .map(|(binding, buf)| BindGroupEntry {
                binding: *binding,
                resource: buf.as_entire_binding(),
            })
            .collect();
        let bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("ameui_paint_effect_shader_bg"),
            layout,
            entries: &bg_entries,
        });
        bind_groups.push((*group, bg));
    }

    let align = COPY_BYTES_PER_ROW_ALIGNMENT;
    let unpadded_row = width
        .checked_mul(4)
        .ok_or_else(|| "shader target width overflow".to_owned())?;
    let padded_row = unpadded_row
        .div_ceil(align)
        .checked_mul(align)
        .ok_or_else(|| "shader padded row width overflow".to_owned())?;
    let total_bytes = (unpadded_row as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "shader target byte size overflow".to_owned())?;
    let readback_size = u64::from(padded_row) * u64::from(height);
    let readback = device.create_buffer(&BufferDescriptor {
        label: Some("ameui_paint_effect_shader_readback"),
        size: readback_size,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("ameui_paint_effect_shader_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("ameui_paint_effect_shader_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &target_view,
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
        pass.set_pipeline(&compiled.pipeline);
        for (group, bg) in &bind_groups {
            pass.set_bind_group(*group, bg, &[]);
        }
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
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(PollType::wait_indefinitely())
        .map_err(|e| format!("wgpu poll failed: {e:?}"))?;
    rx.recv()
        .map_err(|_| "wgpu readback channel closed".to_owned())?
        .map_err(|e| format!("wgpu readback map failed: {e:?}"))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|e| format!("wgpu mapped range failed: {e:?}"))?;
    let mut pixels = Vec::with_capacity(total_bytes);
    for row in 0..height as usize {
        let start = row * padded_row as usize;
        pixels.extend_from_slice(&mapped[start..start + unpadded_row as usize]);
    }
    drop(mapped);
    readback.unmap();
    Ok(pixels)
}

fn encode_uniform_slot(
    name: &str,
    node: &ShaderEffectNode,
    width: u32,
    height: u32,
    time_secs: f32,
    pointer_uv: [f32; 2],
) -> [u8; 16] {
    let mut out = [0u8; 16];
    let write_f32s = |dst: &mut [u8; 16], vals: &[f32]| {
        for (i, v) in vals.iter().take(4).enumerate() {
            dst[i * 4..(i + 1) * 4].copy_from_slice(&v.to_le_bytes());
        }
    };

    if let Some(uniform) = node.uniform(name) {
        match &uniform.source {
            UniformSource::State(UniformValue::Float(v)) => write_f32s(&mut out, &[*v]),
            UniformSource::State(UniformValue::Vec2(v)) => write_f32s(&mut out, v),
            UniformSource::State(UniformValue::Vec3(v)) => write_f32s(&mut out, v),
            UniformSource::State(UniformValue::Vec4(v)) => write_f32s(&mut out, v),
            UniformSource::State(UniformValue::Int(v)) => {
                out[0..4].copy_from_slice(&v.to_le_bytes());
            }
            UniformSource::Builtin(BuiltinUniform::Time) => write_f32s(&mut out, &[time_secs]),
            UniformSource::Builtin(BuiltinUniform::Resolution) => {
                write_f32s(&mut out, &[width as f32, height as f32])
            }
            UniformSource::Builtin(BuiltinUniform::Pointer) => write_f32s(&mut out, &pointer_uv),
        }
        return out;
    }

    match name {
        "time" | "u_time" => write_f32s(&mut out, &[time_secs]),
        "resolution" | "u_resolution" => write_f32s(&mut out, &[width as f32, height as f32]),
        "pointer" | "u_pointer" => write_f32s(&mut out, &pointer_uv),
        _ => {}
    }
    out
}

fn hash_pipeline_key(wgsl: &str, entrypoint: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wgsl.hash(&mut hasher);
    entrypoint.hash(&mut hasher);
    hasher.finish()
}

fn hash_pixel_key(
    pipeline_key: u64,
    width: u32,
    height: u32,
    group_buffers: &[GroupUniformBuffer],
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pipeline_key.hash(&mut hasher);
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    for (g, entries) in group_buffers {
        g.hash(&mut hasher);
        for (b, bytes) in entries {
            b.hash(&mut hasher);
            bytes.hash(&mut hasher);
        }
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use crate::app::Viewport;
    use crate::lang::compile;
    use crate::testing::UiTestHarness;

    #[test]
    fn paint_effect_shader_executes_wgsl_entrypoint_on_wgpu() {
        let src = r##"
app ShaderSmoke {
  window { title: "Shader" size: 120, 80 min_size: 80, 60 }
  view {
    PaintEffect(
      kind: shader,
      entrypoint: "fs_solid_green",
      wgsl: "@fragment fn fs_solid_green(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> { return vec4<f32>(0.0, 1.0, 0.0, 1.0); }"
    ) {
      Text("Hi").frame(width: 100, height: 60)
    }
  }
}
"##;
        let runtime = compile("shader_smoke.ame", src).expect("shader app compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 120,
                height: 80,
            },
        )
        .unwrap();
        let img = harness.capture_snapshot().expect("renders offscreen");
        assert!(harness.renderer().has_gpu_shader_hook());
        let has_bright_green = img
            .pixels()
            .any(|p| p.0[1] >= 240 && p.0[0] <= 20 && p.0[2] <= 20);
        assert!(
            has_bright_green,
            "expected WGSL fragment shader to paint green pixels"
        );
    }
}
