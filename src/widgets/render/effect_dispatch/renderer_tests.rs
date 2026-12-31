use super::*;
use crate::view::View;
use vello::peniko::Color;

fn sample_tree() -> ViewTree {
    View::Card(vec![View::Text("glass and morph".to_owned())])
        .build()
        .expect("tree builds")
        .tree
}

fn viewport() -> crate::app::Viewport {
    crate::app::Viewport {
        width: 480,
        height: 320,
    }
}

fn glass_effect() -> ViewPaintEffect {
    let mut px = vec![0u8; 32 * 32 * 4];
    for (i, byte) in px.iter_mut().enumerate() {
        *byte = if i % 4 == 3 { 255 } else { (i % 256) as u8 };
    }
    ViewPaintEffect::LiquidGlass(GlassPaint::new(px, 32, 32))
}

fn morph_effect() -> ViewPaintEffect {
    ViewPaintEffect::PathMorph(
        PathMorphPaint::new("M 0 0 L 24 0", "M 0 0 L 48 0 L 48 48", 0.5).with_style(
            MorphPaintStyle {
                origin: (12.0, 12.0),
                scale: 2.0,
                stroke_width: 4.0,
                color: Color::from_rgb8(255, 255, 255),
            },
        ),
    )
}

fn draws_with(effects: &[NodeEffect]) -> usize {
    let tree = sample_tree();
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            effects,
        )
        .expect("frame draws");
    scene.encoding().draw_tags.len()
}

/// PIN: a real view tree with no effects paints exactly like the ordinary
/// draw path — the new entry point adds no scene operations by itself.
#[test]
fn empty_effect_list_matches_plain_draw() {
    let tree = sample_tree();
    let mut plain_renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut plain_states = context.view_state_store();
    let mut plain_scene = Scene::new();
    plain_renderer
        .draw(
            &mut plain_scene,
            &tree,
            viewport(),
            &mut plain_states,
            &Theme::light(),
            1.0,
        )
        .expect("plain frame draws");
    assert_eq!(draws_with(&[]), plain_scene.encoding().draw_tags.len());
}

/// PIN: attaching a glass effect to a real Card routes through the glass
/// adapter and adds its recorded image draw to the frame.
#[test]
fn glass_effect_reaches_the_adapter_from_a_real_view_tree() {
    let tree = sample_tree();
    let target = tree.root.identity.clone();
    let baseline = draws_with(&[]);
    let with_glass = draws_with(&[NodeEffect::new(target, glass_effect())]);
    assert!(
        with_glass > baseline,
        "glass adapter must add scene ops: baseline={baseline} glass={with_glass}"
    );
}

/// PIN: a path-morph effect attached to the Card's text child routes
/// through `paint_path_morph` (a stroke draw op) on a real view tree.
#[test]
fn path_morph_effect_reaches_the_adapter_from_a_real_view_tree() {
    let tree = sample_tree();
    let target = tree.root.children[0].identity.clone();
    let baseline = draws_with(&[]);
    let with_morph = draws_with(&[NodeEffect::new(target, morph_effect())]);
    assert!(
        with_morph > baseline,
        "path-morph adapter must add scene ops: baseline={baseline} morph={with_morph}"
    );
}

/// PIN: the pure decision helper used by the dispatch agrees with the
/// effect kind carried through the draw pipeline.
#[test]
fn dispatch_decision_matches_painted_effect() {
    assert_eq!(glass_effect().adapter(), EffectAdapter::Glass);
    assert_eq!(morph_effect().adapter(), EffectAdapter::PathMorph);
}

fn declarative_tree() -> ViewTree {
    View::paint_effect(
        crate::view::PaintEffectSpec::LiquidGlass {
            color: "#3366ff".to_owned(),
            gradient: None,
            radius: 16.0,
            blur_radius: 3,
            swell: 0.0,
            light_dir: None,
        },
        View::Text("glass panel".to_owned()),
    )
    .build()
    .expect("tree builds")
    .tree
}

/// PIN: a real View tree carrying the declarative kind yields a NodeEffect
/// targeted at the wrapper's identity, and the pure decision helper names
/// the adapter without running any renderer.
#[test]
fn declarative_kind_produces_a_targeted_effect_request() {
    let tree = declarative_tree();
    let effects = collect_declarative_effects(&tree);
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].target, tree.root.identity);
    assert_eq!(effects[0].effect.adapter(), EffectAdapter::Glass);
    assert_eq!(
        declarative_effect_adapters(&tree),
        vec![EffectAdapter::Glass]
    );
}

/// PIN: the automatic draw hook paints the declarative effect even when
/// the host passes no effects at all — the whole point of closing the
/// declarative gap.
#[test]
fn declarative_effect_paints_without_host_effects() {
    let tree = declarative_tree();
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            &[],
        )
        .expect("frame draws");
    let mut plain_scene = Scene::new();
    let mut plain_states = context.view_state_store();
    renderer
        .draw(
            &mut plain_scene,
            &View::Text("glass panel".to_owned())
                .build()
                .expect("builds")
                .tree,
            viewport(),
            &mut plain_states,
            &Theme::light(),
            1.0,
        )
        .expect("plain frame draws");
    assert!(
        scene.encoding().draw_tags.len() > plain_scene.encoding().draw_tags.len(),
        "declarative glass must add scene ops without host effects"
    );
}

/// PIN: a real `.ame`-shaped `ViewKind::PaintEffect` carrying the new SDF
/// spec is collected into a `GpuEffect` request and painted by the automatic
/// declarative hook — no draw-pipeline change is required.
#[test]
fn declarative_gpu_effect_reaches_the_adapter_without_host_effects() {
    let tree = View::sdf_effect("circle(0, 0, 0.6)", View::Text("gpu".to_owned()))
        .build()
        .expect("tree builds")
        .tree;
    let effects = collect_declarative_effects(&tree);
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].target, tree.root.identity);
    assert_eq!(effects[0].effect.adapter(), EffectAdapter::GpuEffect);
    assert_eq!(
        declarative_effect_adapters(&tree),
        vec![EffectAdapter::GpuEffect]
    );

    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            &[],
        )
        .expect("frame draws");
    let mut plain_scene = Scene::new();
    let mut plain_states = context.view_state_store();
    renderer
        .draw(
            &mut plain_scene,
            &View::Text("gpu".to_owned()).build().expect("builds").tree,
            viewport(),
            &mut plain_states,
            &Theme::light(),
            1.0,
        )
        .expect("plain frame draws");
    assert!(
        scene.encoding().draw_tags.len() > plain_scene.encoding().draw_tags.len(),
        "declarative GPU effect must add scene ops without host effects"
    );
}

#[test]
fn live_backdrop_capture_and_pointer_lighting_apply_to_glass() {
    let tree = View::Text("glass".to_owned())
        .with_liquid_glass("#3366ff")
        .build()
        .expect("tree builds")
        .tree;
    let target = tree.root.identity.clone();
    let raw = vec![240u8; 64 * 64 * 4];
    let regions = vec![(target.clone(), Rect::new(4.0, 4.0, 24.0, 20.0))];
    let cropped = crop_liquid_glass_backdrops(&raw, 64, 64, &regions, 2.0);
    let (buf, w, h) = cropped.get(&target).expect("cropped region");
    assert_eq!((*w, *h), (40, 32));
    assert_eq!(buf.len(), 40 * 32 * 4);

    let mut renderer = WidgetRenderer::new();
    renderer.set_liquid_glass_backdrops(cropped);
    renderer.pointer_position = Some((18.0, 14.0));
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            &[],
        )
        .expect("frame draws with live backdrop and pointer lighting");
    assert!(!scene.encoding().draw_tags.is_empty());
}

#[test]
fn border_beam_and_aurora_paint_and_dispatch() {
    let beam = ViewPaintEffect::BorderBeam(BorderBeamPaint::default());
    let aurora = ViewPaintEffect::Aurora(AuroraPaint::default());
    assert_eq!(beam.adapter(), EffectAdapter::BorderBeam);
    assert_eq!(aurora.adapter(), EffectAdapter::Aurora);
    assert_eq!(beam.kind_name(), "border_beam");
    assert_eq!(aurora.kind_name(), "aurora");

    let bounds = Rect::new(10.0, 10.0, 180.0, 90.0);
    for effect in [beam, aurora] {
        let mut scene = Scene::new();
        paint_effect(&mut scene, bounds, &effect);
        assert!(!scene.encoding().draw_tags.is_empty());
    }

    let tree = View::Text("Neon".to_owned())
        .neon_glass_card("#38bdf8")
        .build()
        .expect("neon_glass_card builds")
        .tree;
    let adapters = declarative_effect_adapters(&tree);
    assert_eq!(
        adapters,
        vec![EffectAdapter::BorderBeam, EffectAdapter::Glass]
    );

    let mut renderer = WidgetRenderer::new();
    renderer.pointer_position = Some((20.0, 20.0));
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::dark(),
            1.0,
            &[],
        )
        .expect("neon glass card draws");
    assert!(!scene.encoding().draw_tags.is_empty());
}

#[test]
fn host_attached_gpu_shader_effect_uses_the_gpu_hook() {
    let mut context = vello::util::RenderContext::new();
    let Some(device_id) = pollster::block_on(context.device(None)) else {
        eprintln!("no wgpu adapter; overlay GPU shader pin skipped");
        return;
    };
    let device = &context.devices[device_id].device;
    let queue = &context.devices[device_id].queue;
    let tree = View::Text("shader target".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let target = tree.root.identity.clone();
    let spec = crate::shader_effect::ShaderSpec::new(
        "@fragment fn fs_solid_green(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> { return vec4<f32>(0.0, 1.0, 0.0, 1.0); }",
        "fs_solid_green",
    );
    let kind = crate::widgets::gpu_effect_paint::GpuEffectKind::from_shader_spec(&spec)
        .expect("shader lowers");
    let mut renderer = WidgetRenderer::new();
    renderer.set_gpu_shader_hook(Some(std::sync::Arc::new(
        crate::core::shader_effect_gpu::GpuShaderHook::new(device, queue),
    )));
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_effects(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::dark(),
            1.0,
            &[NodeEffect::new(target, ViewPaintEffect::GpuEffect(kind))],
        )
        .expect("effect frame draws");
    let (width, height) = (480u32, 320u32);
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("overlay shader test target"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING
            | vello::wgpu::TextureUsages::COPY_SRC
            | vello::wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    let mut engine = crate::core::engine::Engine::new(device).expect("engine builds");
    engine
        .render_to_texture(
            device,
            queue,
            &scene,
            &view,
            width,
            height,
            vello::peniko::Color::TRANSPARENT,
        )
        .expect("scene renders");
    let image =
        crate::testing::read_snapshot_texture(device, queue, &texture, width, height)
            .expect("readback");
    let has_green = image.pixels().any(|p| {
        p.0[1] >= 240 && p.0[0] <= 20 && p.0[2] <= 20
    });
    assert!(
        has_green,
        "GPU shader hook must execute the WGSL fragment instead of the CPU glow fallback"
    );
}
