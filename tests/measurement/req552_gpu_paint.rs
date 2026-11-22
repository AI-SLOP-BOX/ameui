//! REQ-552 completion pin (paint side).
//!
//! A declared `ShaderSpec` is lowered into a renderer-facing `GpuEffectKind`
//! (the payload of the future `ViewKind::GpuEffect`) and painted into a Vello
//! `Scene`; an `SdfExpr` declaration is lowered the same way. The headless rig
//! renders each scene offscreen and compares pixels against a no-effect frame
//! and against declaration variants. A paint path that ignores the declaration
//! (or draws nothing) makes those frames identical and trips these assertions.

use ame_ui::{
    shader_effect::{ShaderSpec, UniformBinding, UniformValue},
    sdf::{self, SdfExpr},
    testing::compare_snapshots,
    widgets::gpu_effect_paint::{GpuEffectKind, paint_gpu_effect},
};
use vello::{kurbo::Rect, peniko::Color};

const WIDTH: u32 = 192;
const HEIGHT: u32 = 192;

/// Effect rect: deliberately offset and smaller than the frame so the pin can
/// also verify that paint is confined to the declared bounds.
const EFFECT: Rect = Rect::new(32.0, 24.0, 160.0, 152.0);

const WGSL: &str = r#"@fragment
fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(uv, 0.0, 1.0);
}
"#;

fn shader_spec(amplitude: f32, tint: [f32; 3], center: [f32; 2]) -> ShaderSpec {
    ShaderSpec::new(WGSL, "main")
        .with_uniform(
            "u_tint",
            UniformBinding::state(UniformValue::Vec3(tint)),
        )
        .with_uniform(
            "u_center",
            UniformBinding::state(UniformValue::Vec2(center)),
        )
        .with_uniform(
            "u_amp",
            UniformBinding::state(UniformValue::Float(amplitude)),
        )
}

/// One GPU rig reused by every frame so only the painted effect varies.
struct Rig {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: ame_ui::core::engine::Engine,
}

impl Rig {
    fn new() -> Self {
        let mut context = vello::util::RenderContext::new();
        let device_id = pollster::block_on(context.device(None)).expect("wgpu adapter available");
        let engine = ame_ui::core::engine::Engine::new(&context.devices[device_id].device)
            .expect("engine builds");
        Self {
            context,
            device_id,
            engine,
        }
    }

    fn render(&mut self, scene: &vello::Scene) -> image::RgbaImage {
        use vello::wgpu;
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-552 gpu-effect frame"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.engine
            .render_to_texture(
                device,
                queue,
                scene,
                &view,
                WIDTH,
                HEIGHT,
                Color::TRANSPARENT,
            )
            .expect("frame renders");
        readback(device, queue, &texture).expect("frame reads back")
    }
}

/// Copy an Rgba8Unorm texture into CPU pixels, respecting wgpu's row padding.
fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
) -> Result<image::RgbaImage, String> {
    use vello::wgpu;
    let row_bytes = WIDTH * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-552 gpu-effect readback"),
        size: u64::from(padded) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-552 gpu-effect copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| format!("poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("map callback missing: {error}"))?
        .map_err(|error| format!("map failed: {error}"))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|error| format!("map range failed: {error}"))?;
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).ok_or_else(|| "bad image size".to_owned())
}

/// Render one frame: `None` is the no-effect baseline (empty scene).
fn frame(rig: &mut Rig, effect: Option<(&GpuEffectKind, Rect)>) -> image::RgbaImage {
    let mut scene = vello::Scene::new();
    if let Some((kind, bounds)) = effect {
        paint_gpu_effect(&mut scene, kind, bounds);
    }
    rig.render(&scene)
}

fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> ame_ui::testing::SnapshotDiff {
    compare_snapshots(a, b, 8).expect("snapshot comparison succeeds")
}

/// Changed pixels must lie inside `EFFECT`, with a small antialiasing margin.
fn assert_confined_to_effect(d: &ame_ui::testing::SnapshotDiff) {
    let b = d.bounds.expect("effect paints visible pixels");
    assert!(
        b[0] >= 30 && b[1] >= 22 && b[0] + b[2] <= 162 && b[1] + b[3] <= 154,
        "paint escaped the declared bounds: {b:?}"
    );
}

/// PIN (REQ-552): a declared shader lowers into the renderer-facing effect
/// kind with its uniforms intact, then paints real offscreen pixels that
/// differ from the no-effect baseline. Changing a declared uniform repaints
/// those pixels, so a declaration-ignoring paint path cannot pass.
#[test]
fn req552_shader_declaration_lowers_and_paints_offscreen() {
    let spec = shader_spec(0.9, [0.2, 0.6, 1.0], [0.5, 0.5]);
    let kind = GpuEffectKind::from_shader_spec(&spec).expect("valid shader spec lowers");
    let GpuEffectKind::Shader(node) = &kind else {
        panic!("shader declaration must lower into the shader paint kind");
    };
    assert_eq!(node.uniform_names().collect::<Vec<_>>(), ["u_amp", "u_center", "u_tint"]);
    assert_eq!(
        node.uniform("u_tint").unwrap().source,
        ame_ui::shader_effect::UniformSource::State(UniformValue::Vec3([0.2, 0.6, 1.0]))
    );

    let mut rig = Rig::new();
    let baseline = frame(&mut rig, None);
    let painted = frame(&mut rig, Some((&kind, EFFECT)));
    let effect_diff = diff(&baseline, &painted);
    assert!(
        effect_diff.changed_pixels >= 1000,
        "declared shader must repaint pixels vs no effect: changed={} total={}",
        effect_diff.changed_pixels,
        effect_diff.total_pixels
    );
    assert_confined_to_effect(&effect_diff);

    // Same declaration with a different amplitude/tint: the paint must follow.
    let variant_spec = shader_spec(0.1, [1.0, 0.0, 0.0], [0.5, 0.5]);
    let variant = GpuEffectKind::from_shader_spec(&variant_spec).expect("variant lowers");
    let variant_frame = frame(&mut rig, Some((&variant, EFFECT)));
    let variant_diff = diff(&painted, &variant_frame);
    assert!(
        variant_diff.changed_pixels >= 1000,
        "changing declared uniforms must repaint pixels: changed={}",
        variant_diff.changed_pixels
    );
}

/// PIN (REQ-552): a declared SDF shape tree lowers into the same renderer kind
/// and paints inside its bounds; two different declarations produce different
/// pixels. A constant or no-op SDF paint fails all three comparisons.
#[test]
fn req552_sdf_declaration_lowers_and_paints_offscreen() {
    let circle = SdfExpr::shape(sdf::SdfShape::circle(0.0, 0.0, 0.6));
    let kind = GpuEffectKind::from_sdf_expr(&circle);
    assert_eq!(kind.kind_name(), "sdf");

    let mut rig = Rig::new();
    let baseline = frame(&mut rig, None);
    let painted = frame(&mut rig, Some((&kind, EFFECT)));
    let effect_diff = diff(&baseline, &painted);
    assert!(
        effect_diff.changed_pixels >= 300,
        "declared SDF must repaint pixels vs no effect: changed={}",
        effect_diff.changed_pixels
    );
    assert_confined_to_effect(&effect_diff);

    let box_expr = SdfExpr::shape(sdf::SdfShape::box2d(0.0, 0.0, 0.5, 0.5));
    let box_kind = GpuEffectKind::from_sdf_expr(&box_expr);
    let box_frame = frame(&mut rig, Some((&box_kind, EFFECT)));
    let shape_diff = diff(&painted, &box_frame);
    assert!(
        shape_diff.changed_pixels >= 100,
        "different declared SDF shapes must repaint differently: changed={}",
        shape_diff.changed_pixels
    );
}

/// PIN (REQ-552): the liquid-glass declaration uses the pure refraction/bezel
/// math as paint, so it too produces real offscreen pixels rather than only a
/// computation result.
#[test]
fn req552_liquid_glass_declaration_paints_offscreen() {
    let sdf_expr = SdfExpr::shape(sdf::SdfShape::circle(0.0, 0.0, 0.7));
    let kind = GpuEffectKind::liquid_glass(sdf_expr);
    assert_eq!(kind.kind_name(), "liquid_glass");

    let mut rig = Rig::new();
    let baseline = frame(&mut rig, None);
    let painted = frame(&mut rig, Some((&kind, EFFECT)));
    let effect_diff = diff(&baseline, &painted);
    assert!(
        effect_diff.changed_pixels >= 300,
        "liquid-glass declaration must repaint pixels vs no effect: changed={}",
        effect_diff.changed_pixels
    );
}

/// PIN (REQ-552): empty bounds are a genuine no-op — the paint helper emits no
/// scene operations, so the frame matches the untouched baseline exactly.
#[test]
fn req552_empty_bounds_are_a_noop() {
    let spec = shader_spec(0.9, [0.2, 0.6, 1.0], [0.5, 0.5]);
    let kind = GpuEffectKind::from_shader_spec(&spec).expect("spec lowers");
    let mut rig = Rig::new();
    let baseline = frame(&mut rig, None);
    let empty = frame(&mut rig, Some((&kind, Rect::new(0.0, 0.0, 0.0, 0.0))));
    let d = diff(&baseline, &empty);
    assert_eq!(d.changed_pixels, 0, "empty bounds must paint nothing");
}
