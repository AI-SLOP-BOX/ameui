use super::*;

#[test]
fn zero_or_invalid_material_elevation_records_no_shadow() {
    for elevation in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut scene = Scene::new();
        let spec = crate::view::MaterialSpec {
            elevation,
            ..Default::default()
        };
        let mut renderer = WidgetRenderer::new();
        renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

        assert!(
            !scene
                .encoding()
                .draw_tags
                .contains(&vello::low_level::vello_encoding::DrawTag::BLUR_RECT),
            "elevation {elevation} must not record a blurred shadow"
        );
    }
}

#[test]
fn neumorphic_material_records_opposing_light_and_shadow_layers() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::Neumorphic,
        elevation: 16.0,
        light_angle: 45.0,
        ..Default::default()
    };
    let mut renderer = WidgetRenderer::new();
    renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

    assert_eq!(
        scene
            .encoding()
            .draw_tags
            .iter()
            .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
            .count(),
        2,
        "Neumorphic elevation must draw both a light and a dark shadow"
    );
}

#[test]
fn material_intensity_zero_is_transparent_and_default_is_full_strength() {
    let full = crate::view::MaterialSpec {
        tint: Some([1.0, 0.0, 0.0, 0.8]),
        ..Default::default()
    };
    let mut full_scene = Scene::new();
    let renderer = WidgetRenderer::new();
    renderer.paint_material_overlay(&mut full_scene, &full, 10.0, 20.0, 120.0, 64.0);

    let transparent = crate::view::MaterialSpec {
        tint: full.tint,
        intensity: 0.0,
        ..Default::default()
    };
    let mut transparent_scene = Scene::new();
    renderer.paint_material_overlay(
        &mut transparent_scene,
        &transparent,
        10.0,
        20.0,
        120.0,
        64.0,
    );

    assert_ne!(
        full_scene.encoding().draw_data,
        transparent_scene.encoding().draw_data,
        "explicit zero intensity must not fall back to full opacity"
    );
}

#[test]
fn iridescence_changes_the_material_highlight_colors() {
    let neutral = crate::view::MaterialSpec {
        specular_border: 70.0,
        iridescence: 0.0,
        ..Default::default()
    };
    let mut neutral_scene = Scene::new();
    let renderer = WidgetRenderer::new();
    renderer.paint_material_overlay(&mut neutral_scene, &neutral, 10.0, 20.0, 120.0, 64.0);

    let iridescent = crate::view::MaterialSpec {
        specular_border: 70.0,
        iridescence: 1.0,
        ..Default::default()
    };
    let mut iridescent_scene = Scene::new();
    renderer.paint_material_overlay(&mut iridescent_scene, &iridescent, 10.0, 20.0, 120.0, 64.0);

    assert_ne!(
        neutral_scene.encoding().resources.color_stops,
        iridescent_scene.encoding().resources.color_stops,
        "iridescence must shift the specular highlight hues"
    );
}

// Canvas slot scene caching and host-declared canvas accessibility,
// moved here from the orphaned rendering_controls split so the tests run
// in the live suite.

/// A canvas dispatch that records how often each slot's host callback runs
/// and honors a controllable dirty flag.
#[test]
fn clean_canvas_slots_replay_the_cached_scene_without_host_callbacks() {
    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 1, "a dirty canvas records its host content");

    dispatch.dirty = false;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(
        dispatch.draws, 1,
        "a clean canvas must not invoke the host callback again"
    );
    assert_eq!(
        renderer.canvas_scene_reuse_count(),
        1,
        "the reused slot must be reported for the frame metrics"
    );

    // A dirty flag flips the slot back to full recording.
    dispatch.dirty = true;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 2, "a dirty canvas records again");
}

#[test]
fn canvas_revision_and_oneshot_dirty_share_frame_evaluation() {
    struct OneShotAndRevisionDispatch {
        draws: usize,
        one_shot_dirty: std::cell::Cell<bool>,
        revision: Option<u64>,
    }
    impl crate::app::CanvasSlotDispatch for OneShotAndRevisionDispatch {
        fn draw(
            &mut self,
            _canvas_id: &str,
            scene: &mut vello::Scene,
            _bounds: crate::app::CanvasBounds,
        ) {
            self.draws += 1;
            scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Color::from_rgba8(40, 120, 200, 255),
                None,
                &vello::kurbo::Rect::new(0.0, 0.0, 20.0, 20.0),
            );
        }

        fn scene_dirty(&self, _canvas_id: &str) -> bool {
            self.one_shot_dirty.replace(false)
        }

        fn scene_revision(&self, _canvas_id: &str) -> Option<u64> {
            self.revision
        }
    }

    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = OneShotAndRevisionDispatch {
        draws: 0,
        one_shot_dirty: std::cell::Cell::new(true),
        revision: None,
    };

    let mut paint = |renderer: &mut WidgetRenderer, dispatch: &mut OneShotAndRevisionDispatch| {
        let mut scene = Scene::new();
        renderer
            .draw_with_assets_and_canvas(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
                false,
                &AssetStore::default(),
                &context,
                dispatch,
            )
            .expect("canvas draws");
    };

    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 1);
    assert_eq!(renderer.canvas_scene_reuse_count(), 0);

    // One-shot dirty flag must not be dropped by full-scene cache precheck.
    dispatch.one_shot_dirty.set(true);
    paint(&mut renderer, &mut dispatch);
    assert_eq!(
        dispatch.draws, 2,
        "one-shot dirty flag must trigger re-draw in slot paint"
    );

    // Clean frame reuses full-scene cache and reports 1 reused without accumulating.
    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 2);
    assert_eq!(renderer.canvas_scene_reuse_count(), 1);
    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 2);
    assert_eq!(renderer.canvas_scene_reuse_count(), 1);

    // Revision-based host: revision change must bypass full-scene cache even if dirty is false.
    dispatch.revision = Some(1);
    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 3);
    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 3);
    assert_eq!(renderer.canvas_scene_reuse_count(), 1);
    dispatch.revision = Some(2);
    paint(&mut renderer, &mut dispatch);
    assert_eq!(dispatch.draws, 4);
}

#[test]
fn canvas_geometry_changes_force_a_re_record_even_when_clean() {
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    dispatch.dirty = false;

    // An unchanged slot keeps replaying even when the host reports clean.
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(
        dispatch.draws, 1,
        "an unchanged, clean slot must keep replaying the cache"
    );

    // A scale-factor change alters the recorded raster geometry, so the
    // slot must re-record even when the host reports clean.
    paint_canvas_at_scale(&mut renderer, &mut dispatch, viewport, 2.0);
    assert_eq!(
        dispatch.draws, 2,
        "a geometry or scale change must re-record even when clean"
    );
    assert_ne!(
        dispatch.last_bounds.map(|bounds| bounds.scale_factor),
        Some(1.0),
        "the re-record must see the new slot geometry"
    );
}

#[test]
fn timeline_keyboard_steps_follow_the_ruler_subdivision() {
    let tree = View::Timeline(crate::view::TimelineView::new(10.0, 120.0, 96).zoom(120.0))
        .frame(Some(480), Some(96))
        .build()
        .expect("timeline builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("timeline draws");

    // Focus the timeline: it is the only focusable target in the tree.
    renderer.move_focus(false);
    let identity = renderer
        .focused_timeline_identity()
        .expect("tabbing must reach the timeline")
        .clone();
    let navigation = |states: &mut ViewStateStore| {
        states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .expect("navigation state")
            .get()
    };

    // At 120 px/s the ruler's major tick is 1s, so one keyboard step moves
    // 1s / 5 = 0.2s. The playhead starts outside the 4s visible window, so
    // the first step also scrolls it into view.
    let (id, time) = renderer
        .adjust_focused_timeline(&mut states, 1.0, false)
        .expect("the focused timeline steps");
    assert!((time - 10.2).abs() < 1e-6, "one step is 0.2s, got {time}");
    let nav = navigation(&mut states);
    assert!(
        (nav.zoom - 120.0).abs() < 1e-6,
        "declared zoom seeds the state"
    );
    assert!(
        (nav.offset - 6.2).abs() < 1e-6,
        "stepping past the right edge scrolls minimally, got {}",
        nav.offset
    );

    // The coarse modifier moves a whole major tick instead of a subdivision.
    let (_, coarse) = renderer
        .adjust_focused_timeline(&mut states, 1.0, true)
        .expect("coarse steps");
    assert!(
        (coarse - 11.2).abs() < 1e-6,
        "a coarse step is 1s, got {coarse}"
    );

    // Stepping left inside the window leaves the offset alone.
    let (_, back) = renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("left steps");
    assert!((back - 11.0).abs() < 1e-6);
    assert!((navigation(&mut states).offset - 7.2).abs() < 1e-6);

    // Home jumps to zero and scrolls back; repeating it reports nothing.
    let (home_id, start) = renderer
        .seek_focused_timeline(&mut states, true)
        .expect("home seeks");
    assert_eq!(home_id, id);
    assert!((start - 0.0).abs() < 1e-6);
    assert!((navigation(&mut states).offset - 0.0).abs() < 1e-6);
    assert!(renderer.seek_focused_timeline(&mut states, true).is_none());

    // Repeated coarse steps accumulate exactly (1s is a binary-exact step)
    // and clamp at the duration; stepping past the end reports nothing.
    for _ in 0..120 {
        renderer
            .adjust_focused_timeline(&mut states, 1.0, true)
            .expect("steps accumulate");
    }
    assert!(
        renderer
            .adjust_focused_timeline(&mut states, 1.0, true)
            .is_none(),
        "no step past the end"
    );

    // End from inside the duration jumps to the end and scrolls the window
    // so the playhead stays visible at the right edge.
    renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("step back inside");
    let (_, end) = renderer
        .seek_focused_timeline(&mut states, false)
        .expect("end seeks");
    assert!((end - 120.0).abs() < 1e-6);
    assert!(
        (navigation(&mut states).offset - 116.0).abs() < 1e-6,
        "End scrolls to keep the playhead visible"
    );

    // Clicking elsewhere clears the keyboard focus; clicking the timeline
    // focuses it again, and an unfocused timeline ignores arrow keys.
    let bounds = renderer.timeline_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(bounds.x + bounds.width + 10.0),
        f64::from(bounds.y + 10.0)
    ));
    assert!(renderer.focused_timeline_identity().is_none());
    assert!(
        renderer
            .adjust_focused_timeline(&mut states, 1.0, false)
            .is_none(),
        "an unfocused timeline ignores arrow keys"
    );
    assert!(renderer.set_focus_at(f64::from(bounds.x + 10.0), f64::from(bounds.y + 10.0)));
    assert_eq!(renderer.focused_timeline_identity(), Some(&identity));
}

#[test]
fn timeline_beats_domain_steps_subdivide_measures() {
    // 4/4 at 60 px/beat: a measure spans 240px, so majors are single measures
    // and whole beats form the minor grid.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 4, 4), (4.0, 1.0));
    // At 128 px/beat even quarter beats are 32px wide (the minor threshold).
    assert_eq!(timeline_beat_domain_steps(128.0, 64.0, 4, 4), (4.0, 0.25));
    // One pixel less and quarter beats drop below the threshold: halves win.
    assert_eq!(timeline_beat_domain_steps(127.0, 64.0, 4, 4), (4.0, 0.5));
    // Zoomed out, measures bunch into groups of four (16 beats) to stay
    // legible, and nothing subdivides below the major step.
    assert_eq!(timeline_beat_domain_steps(5.0, 64.0, 4, 4), (16.0, 16.0));
    // A 6/8 measure spans 3 quarter-note beats, matching the seconds Beats axis.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 6, 8), (3.0, 1.0));
    // Degenerate signatures clamp to 1/1 (4-beat measures), never divide by zero.
    assert_eq!(timeline_beat_domain_steps(60.0, 64.0, 0, 0), (4.0, 1.0));
}

#[test]
fn timeline_beats_domain_keyboard_steps_follow_the_beat_grid() {
    let tree = View::Timeline(
        crate::view::TimelineView::new(10.0, 64.0, 96)
            .beats_domain(4, 4)
            .zoom(240.0),
    )
    .frame(Some(480), Some(96))
    .build()
    .expect("timeline builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("timeline draws");
    renderer.move_focus(false);
    let identity = renderer
        .focused_timeline_identity()
        .expect("tabbing must reach the timeline")
        .clone();
    let navigation = |states: &mut ViewStateStore| {
        states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .expect("navigation state")
            .get()
    };

    // At 240 px/beat the ruler subdivides to quarter beats, so a fine step is
    // 0.25 beats with no tempo involved. The 480px window shows 2 beats; the
    // playhead starts outside it, so the first step also scrolls minimally.
    let (_, time) = renderer
        .adjust_focused_timeline(&mut states, 1.0, false)
        .expect("the focused timeline steps");
    assert!(
        (time - 10.25).abs() < 1e-9,
        "one fine step is 0.25 beats, got {time}"
    );
    assert!(
        (navigation(&mut states).offset - 8.25).abs() < 1e-9,
        "stepping past the right edge scrolls minimally"
    );

    // The coarse modifier jumps a whole 4/4 measure (4 beats).
    let (_, coarse) = renderer
        .adjust_focused_timeline(&mut states, 1.0, true)
        .expect("coarse steps");
    assert!(
        (coarse - 14.25).abs() < 1e-9,
        "a coarse step is one measure, got {coarse}"
    );
    assert!((navigation(&mut states).offset - 12.25).abs() < 1e-9);

    // Stepping left inside the window leaves the offset alone.
    let (_, back) = renderer
        .adjust_focused_timeline(&mut states, -1.0, false)
        .expect("left steps");
    assert!((back - 14.0).abs() < 1e-9);
    assert!((navigation(&mut states).offset - 12.25).abs() < 1e-9);
}

#[test]
fn gradient_border_material_is_render_supported_and_draws_gradient_stroke() {
    let spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::GradientBorder,
        ..Default::default()
    };
    assert!(spec.is_valid());
    assert!(spec.is_render_supported());

    let mut scene = Scene::new();
    let renderer = WidgetRenderer::new();
    renderer.paint_material_overlay(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);
    assert!(
        !scene.encoding().draw_tags.is_empty(),
        "GradientBorder with default parameters must record its gradient border stroke"
    );
}

#[test]
fn mesh_gradient_gradient_border_and_bloom_compile_and_build_view_tree() {
    let source = r##"
app MaterialEffectsRepro {
  theme dark;
  window { title: "Materials Repro" size: 480, 320 min_size: 320, 240 }
  material HomeMeshBg { kind: mesh_gradient }
  material AccentBorder { kind: gradient_border }
  material HeroBloom { kind: bloom }
  view {
    Surface(padding: 16, spacing: 8, radius: 12, border: true, background: "#0b101b") {
      VStack(spacing: 8) {
        Text("Ambient VFX Stage", size: 16).weight(semibold)
        Caption("mesh_gradient / gradient_border / bloom")
      }
    }.material(HomeMeshBg).material(AccentBorder).material(HeroBloom)
  }
}
"##;
    let runtime = crate::lang::compile("issue327_repro.ame", source).expect("repro compiles");
    let tree = runtime
        .view_tree()
        .expect("mesh_gradient, gradient_border, and bloom all build into view_tree");
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::Material { .. }
    ));
}

#[test]
fn mesh_gradient_and_gradient_border_support_custom_colors_and_tint() {
    let source = r##"
app MaterialPaletteRepro {
  theme dark;
  window { title: "Material Palette" size: 480, 320 min_size: 320, 240 }
  material HomeMeshBg {
    kind: mesh_gradient
    colors: ["#F28B3C", "#07090e", "#38BDF8"]
    tint: "#0b101b"
  }
  material AccentBorder {
    kind: gradient_border
    border_width: 1
    stops: ["#F28B3C", "#38BDF8"]
  }
  view {
    Surface(padding: 16, spacing: 8, radius: 12, border: true, background: "#0b101b") {
      Text("Brand Palette Materials", size: 16).weight(semibold)
    }.material(HomeMeshBg).material(AccentBorder)
  }
}
"##;
    let program = crate::lang::compile("material_palette.ame", source)
        .expect("custom colors/stops/tint on materials compile");
    let tree = program.view_tree().expect("builds view_tree");
    let renderer = WidgetRenderer::new();
    let mut mesh_scene = Scene::new();
    let mesh_spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::MeshGradient,
        colors: vec![
            [0.95, 0.55, 0.24, 1.0],
            [0.03, 0.04, 0.05, 1.0],
            [0.22, 0.74, 0.97, 1.0],
        ],
        tint: Some([0.04, 0.06, 0.11, 1.0]),
        ..Default::default()
    };
    renderer.paint_material_overlay(&mut mesh_scene, &mesh_spec, 0.0, 0.0, 200.0, 120.0);
    assert!(mesh_scene.encoding().resources.color_stops.len() >= 12);

    let mut border_scene = Scene::new();
    let border_spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::GradientBorder,
        border_width: 1.0,
        colors: vec![[0.95, 0.55, 0.24, 1.0], [0.22, 0.74, 0.97, 1.0]],
        ..Default::default()
    };
    renderer.paint_material_overlay(&mut border_scene, &border_spec, 0.0, 0.0, 200.0, 120.0);
    assert_eq!(border_scene.encoding().resources.color_stops.len(), 2);
    let _ = tree;
}

#[test]
fn non_ascii_hex_color_inputs_do_not_panic_on_byte_boundaries() {
    for bad in ["#aééa", "#あいう", "#éééé", "#12é456"] {
        let material_src = format!(
            r#"
app BadHexMaterial {{
  window {{ title: "Bad Hex" size: 320, 240 min_size: 200, 120 }}
  material M {{ kind: mesh_gradient tint: "{bad}" }}
  view {{ Text("hi").material(M) }}
}}
"#
        );
        assert!(crate::lang::compile("bad_mat.ame", &material_src).is_err());

        let color_src = format!(
            r#"
app BadHexText {{
  window {{ title: "Bad Hex" size: 320, 240 min_size: 200, 120 }}
  view {{ Text("hi").color("{bad}") }}
}}
"#
        );
        let _ = crate::lang::compile("bad_text.ame", &color_src);
    }
}

#[test]
fn timeline_tick_labels_and_zoomed_out_measure_groups_keep_step_precision() {
    use crate::widgets::render::timeline::format_tick_label;
    // Centisecond and quarter-second major steps must not collapse onto one
    // decimal label (which duplicated 0:00.0 / rounded 0.25 to 0:00.2).
    assert_eq!(format_tick_label(0.05, 0.05), "0:00.05");
    assert_eq!(format_tick_label(0.25, 0.25), "0:00.25");
    assert_eq!(format_tick_label(1.0, 1.0), "0:01");
    assert_eq!(format_tick_label(59.999, 0.01), "1:00.00");

    // Measures narrower than a pixel must group until the major tick reaches
    // the minimum label spacing instead of stalling at 64 measures per tick.
    let (major, _) = timeline_beat_domain_steps(0.1, 48.0, 1, 64);
    assert!(
        major * 0.1 >= 48.0 - 1e-9,
        "zoomed-out major ticks must meet the ruler spacing, got {major} beats"
    );
}
