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
fn req745_canvas_revision_and_oneshot_dirty_share_frame_evaluation() {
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
fn command_palette_filter_ranks_prefixes_then_subsequences() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    // Empty queries without history keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &[]),
        vec![0, 1, 2]
    );
    // Prefix matches win over later substring matches.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &[]),
        vec![2]
    );
    // Fuzzy subsequence matches still find the command.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "svprj", &[]),
        vec![1]
    );
    // Whitespace is trimmed, and misses return nothing.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "  save ", &[]),
        vec![1]
    );
    assert!(crate::widgets::palette_filter(&commands, "zzz", &[]).is_empty());
    // Hints match last.
    let hinted = [CommandEntry::new("a", "Render").with_hint("⌘R")];
    assert_eq!(crate::widgets::palette_filter(&hinted, "r", &[]), vec![0]);
}

#[test]
fn req742_command_palette_filter_matches_category_after_label_and_hint_within_scope() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.save", "Save Project").with_category("File"),
        CommandEntry::new("nav.open", "Go To Symbol")
            .with_hint("Jump")
            .with_category("Navigation"),
        CommandEntry::new("file.nav_help", "Navigation Guide").with_category("Help"),
    ];
    // Case-insensitive category match includes commands whose label/hint don't match,
    // while ranking label and hint matches ahead of category-only matches.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "NAVIGATION", &[]),
        vec![2, 1]
    );
    // Scoped `id:` query still restricts category matches to the active scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "nav:navigation", &[]),
        vec![1]
    );
    assert!(crate::widgets::palette_filter(&commands, "file:navigation", &[]).contains(&2));
    assert!(!crate::widgets::palette_filter(&commands, "file:navigation", &[]).contains(&1));
}

#[test]
fn req739_command_palette_autofocus_in_rust_and_ame() {
    use crate::view::{CommandEntry, CommandPaletteView, View};
    let make_tree = |autofocus: bool| {
        View::CommandPalette(
            CommandPaletteView::new([
                CommandEntry::new("file.save", "Save Project"),
                CommandEntry::new("file.open", "Open Recent"),
            ])
            .autofocus(autofocus),
        )
        .build()
        .expect("palette builds")
        .tree
    };
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let viewport = Viewport {
        width: 480,
        height: 360,
    };

    // Default (autofocus: false) does not claim focus automatically.
    let mut renderer = WidgetRenderer::new();
    let no_auto = make_tree(false);
    renderer
        .draw(&mut Scene::new(), &no_auto, viewport, &mut states, &Theme::light(), 1.0)
        .expect("draws");
    assert!(!renderer.palette_focused());

    // Opt-in autofocus claims focus on appearance without clearing on redraw.
    let auto_tree = make_tree(true);
    renderer
        .draw(&mut Scene::new(), &auto_tree, viewport, &mut states, &Theme::light(), 1.0)
        .expect("draws");
    assert!(renderer.palette_focused());
    assert!(renderer.palette_append_text(&mut states, "op"));
    assert!(renderer.palette_update_preedit("あ"));
    assert!(renderer.palette_ime_cursor_geometry().is_some());
    assert!(renderer.palette_clear_preedit());
    let activated = renderer.commit_palette(&mut states);
    assert_eq!(activated.map(|(_, id)| id), Some("file.open".to_owned()));

    // Redraw keeps query and does not steal focus back after user blurs.
    assert!(renderer.blur_palette());
    assert!(!renderer.palette_focused());
    renderer
        .draw(&mut Scene::new(), &auto_tree, viewport, &mut states, &Theme::light(), 1.0)
        .expect("redraws");
    assert!(!renderer.palette_focused());

    // Hiding then re-showing the palette re-arms autofocus.
    let empty = View::Text("hidden".to_owned()).build().unwrap().tree;
    renderer
        .draw(&mut Scene::new(), &empty, viewport, &mut states, &Theme::light(), 1.0)
        .expect("hidden draws");
    assert!(!renderer.palette_focused());
    renderer
        .draw(&mut Scene::new(), &auto_tree, viewport, &mut states, &Theme::light(), 1.0)
        .expect("re-shown draws");
    assert!(renderer.palette_focused());

    // `.ame` lowering supports `autofocus: true`.
    let source = r#"
app PaletteFocusProbe {
  window { title: "Palette" size: 480, 320 min_size: 320, 200 }
  action run_cmd;
  view {
    CommandPalette(action: run_cmd, placeholder: "Type...", autofocus: true) {
      Command("one", "First")
    }
  }
}
"#;
    let runtime = crate::lang::compile("palette_focus.ame", source).expect("compiles");
    let ame_tree = runtime.view_tree().expect("lowers");
    match &ame_tree.root.kind {
        crate::view::ViewKind::CommandPalette { autofocus: true, .. } => {}
        other => panic!("expected autofocus CommandPalette, got {other:?}"),
    }
}

#[test]
fn command_palette_preview_text_follows_selected_row_hint() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.save", "Save Project").with_hint("Save the active project to disk"),
        CommandEntry::new("file.open", "Open Project…"),
        CommandEntry::new("git.commit", "Commit").with_hint("Stage every change and record it"),
    ];
    // Highlighted row with a hint paints preview text.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 0),
        Some("Save the active project to disk".to_owned()),
    );
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 2),
        Some("Stage every change and record it".to_owned()),
    );
    // Row without hint shows nothing — the preview stays empty even when other
    // commands have one.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 1),
        None
    );
    // Out-of-range selection does not panic.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 99),
        Some("Stage every change and record it".to_owned()),
    );
    // Empty hint trimmed to None.
    let with_blank = [CommandEntry::new("x", "x").with_hint("   ")];
    assert_eq!(
        crate::widgets::palette_preview_text(&with_blank, &[0], 0),
        None
    );
}

#[test]
fn command_palette_filter_scopes_by_command_id_prefix() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.new", "New File"),
        CommandEntry::new("file.save", "Save"),
        CommandEntry::new("git.commit", "Commit"),
        CommandEntry::new("git.open_graph", "Open Graph"),
        CommandEntry::new("edit.paste", "Paste"),
        CommandEntry::new("plain", "Plain Command"),
    ];
    // `scope:` keeps only commands whose id carries that single-token scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: ", &[]),
        vec![0, 1]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: ", &[]),
        vec![2, 3]
    );
    // The term after the colon is still ranked inside the scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: open", &[]),
        vec![3]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: save", &[]),
        vec![1]
    );
    // A prefix that matches nothing falls back to ordinary substring matching
    // on the whole query, so `todo:` is not silently swallowed.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "zz: ", &[]),
        Vec::<usize>::new()
    );
    // A prefix with an unsupported shape falls back to ordinary matching too.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "fi: new", &[]),
        Vec::<usize>::new()
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file:new", &[]),
        vec![0]
    );
    // Hints and subsequences still apply inside a scope.
    let scoped = [
        CommandEntry::new("git.open", "Open Graph").with_hint("Ctrl+G"),
        CommandEntry::new("other.thing", "Open Other").with_hint("G"),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&scoped, "git: G", &[]),
        vec![0]
    );
}

#[test]
fn command_palette_filter_empty_query_prefers_recent_commands() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    let recent = vec!["c".to_owned(), "a".to_owned()];
    // Recently used commands lead, the rest keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &recent),
        vec![2, 0, 1]
    );
    // Unknown and duplicate history ids are ignored.
    let noisy = vec![
        "gone".to_owned(),
        "b".to_owned(),
        "b".to_owned(),
        "c".to_owned(),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &noisy),
        vec![1, 2, 0]
    );
    // Typed queries keep pure fuzzy scoring, untouched by history.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &recent),
        vec![2]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "e", &recent),
        vec![0, 2, 1]
    );
}

#[test]
fn command_palette_typing_narrows_and_rows_commit() {
    let tree = View::CommandPalette(
        crate::view::CommandPaletteView::new([
            crate::view::CommandEntry::new("file.save", "Save Project").with_hint("⌘S"),
            crate::view::CommandEntry::new("file.open", "Open Project…"),
            crate::view::CommandEntry::new("render.export", "Export Render"),
        ])
        .action_id("palette.run"),
    )
    .frame(Some(480), Some(360))
    .build()
    .expect("palette builds")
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
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("palette draws");
    let bounds = renderer
        .palette_bounds
        .first()
        .cloned()
        .expect("palette registers bounds");
    let query_y = f64::from(bounds.y + 20.0);
    let first_row_y = f64::from(bounds.y + crate::widgets::PALETTE_QUERY_ROW_HEIGHT + 16.0);

    // The query row takes keyboard focus; typing narrows the ranked list.
    assert_eq!(
        renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), query_y),
        crate::widgets::PalettePointerOutcome::Focused(bounds.id),
        "the query row must own the click"
    );
    assert!(renderer.palette_append_text(&mut states, "ope"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("a highlighted command exists")
            .1,
        "file.open",
        "the top-ranked match is highlighted first"
    );

    // Down moves through the remaining filtered rows: a broad query keeps
    // three matches, and the highlighted row advances in ranked order.
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "o"));
    assert!(renderer.palette_move_selection(&mut states, 1));
    let (_, moved_to) = renderer
        .commit_palette(&mut states)
        .expect("the moved row commits");
    assert!(
        moved_to == "render.export" || moved_to == "file.save",
        "the second ranked row commits, got {moved_to}"
    );

    // Clicking a result row commits it directly.
    match renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), first_row_y) {
        crate::widgets::PalettePointerOutcome::Activated(id, command_id) => {
            assert_eq!(command_id, "file.open");
            assert_eq!(id, bounds.id);
        }
        other => panic!("a row click must activate the command, got {other:?}"),
    }

    // Escape clears the query and restores the full list.
    assert!(renderer.clear_palette_query(&mut states));
    renderer.palette_append_text(&mut states, "zzz");
    assert!(
        renderer.commit_palette(&mut states).is_none(),
        "an unmatched query has nothing to commit"
    );
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "save"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("save matches again")
            .1,
        "file.save"
    );
}

#[test]
fn command_palette_uses_declared_placeholder_not_hardcoded_string() {
    use crate::widgets::palette_query_display_text;
    assert_eq!(
        palette_query_display_text("", "", Some("Find a command…")),
        "Find a command…",
        "empty query must show the declared placeholder (REQ-412)"
    );
    assert_eq!(
        palette_query_display_text("", "", None),
        "Search commands…",
        "palettes with no declared placeholder keep the default"
    );
    assert_eq!(
        palette_query_display_text("ope", "", Some("Find a command…")),
        "ope",
        "typed query must replace the placeholder"
    );
    assert_eq!(
        palette_query_display_text("", "あ", Some("Find a command…")),
        "あ",
        "IME preedit must replace the placeholder"
    );
}

#[test]
fn command_palette_key_badge_hint_is_not_duplicated_in_footer() {
    use crate::view::CommandEntry;
    use crate::widgets::{palette_hint_is_key_badge, palette_preview_text};

    // Key badges (drawn inline at the row right edge) must not also become a
    // footer preview — that is the ⌘B duplicate bug (REQ-413).
    assert!(palette_hint_is_key_badge("⌘B"));
    assert!(palette_hint_is_key_badge("⌘L"));
    assert!(palette_hint_is_key_badge("Ctrl+K"));
    assert!(!palette_hint_is_key_badge(
        "Save the active project to disk"
    ));

    let commands = [
        CommandEntry::new("c1", "Blur").with_hint("⌘B"),
        CommandEntry::new("c2", "Color").with_hint("⌘L"),
        CommandEntry::new("c3", "Save").with_hint("Save the active project to disk"),
    ];
    assert_eq!(
        palette_preview_text(&commands, &[0, 1, 2], 0),
        None,
        "⌘B must not be painted a second time in the footer (REQ-413)"
    );
    assert_eq!(palette_preview_text(&commands, &[0, 1, 2], 1), None);
    assert_eq!(
        palette_preview_text(&commands, &[0, 1, 2], 2),
        Some("Save the active project to disk".to_owned()),
        "descriptive hints still use the footer preview"
    );
}

#[test]
fn color_picker_sv_handle_stays_inside_field() {
    use crate::widgets::clamp_picker_cursor_position;
    // Field at (10, 20), 100x60, handle radius 5.
    let (x, y) = clamp_picker_cursor_position(10.0, 20.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert!(
        x >= 15.0 && y >= 25.0,
        "handle center must inset by its radius at the top-left edge: ({x},{y}) (REQ-417)"
    );
    // Fully saturated / bright color sits on the top-right corner (#ff8a2a).
    let (x, y) = clamp_picker_cursor_position(110.0, 20.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert!(
        x <= 105.0 && y >= 25.0,
        "top-right handle must stay inside the field: ({x},{y}) (REQ-417)"
    );
    // A mid-field color is unchanged.
    let (x, y) = clamp_picker_cursor_position(60.0, 50.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert_eq!((x, y), (60.0, 50.0));
}

#[test]
fn text_area_viewport_snaps_to_whole_lines() {
    use crate::widgets::render::text::snap_text_viewport_to_lines;
    // A 80px-tall TextArea with 18px lines fits 4 whole lines; a slightly
    // smaller viewport fits 3 lines with no partial (half-cut) line.
    assert_eq!(snap_text_viewport_to_lines(80.0, 18.0), 72.0);
    assert_eq!(snap_text_viewport_to_lines(60.0, 18.0), 54.0);
    // Exactly whole lines stay unchanged; too-short keeps one full line.
    assert_eq!(snap_text_viewport_to_lines(72.0, 18.0), 72.0);
    assert_eq!(snap_text_viewport_to_lines(10.0, 18.0), 18.0);
}

#[test]
fn japanese_kinsoku_glues_prohibited_line_starts() {
    use crate::widgets::render::kinsoku::{KINSOKU_NO_LINE_START, kinsoku_bind};
    use std::borrow::Cow;

    // The exact characters from REQ-416 are prohibited line starts.
    for c in ['、', '。', '」', '）', '！', '？'] {
        assert!(
            KINSOKU_NO_LINE_START.contains(c),
            "{c} must be kinsoku-protected"
        );
    }
    // A prohibited char is preceded by a zero-width joiner, so UAX #14 cannot
    // break before it.
    let bound = kinsoku_bind("句読点、。」が行頭に来ない");
    assert!(matches!(bound, Cow::Owned(_)));
    let bound = bound.as_ref();
    for c in ['、', '。', '」'] {
        let idx = bound.find(c).expect("char present");
        let before = bound[..idx].chars().last().expect("has predecessor");
        assert_eq!(
            before, '\u{2060}',
            "{c} must be glued to its predecessor (REQ-416)"
        );
    }
    // An already-glued char is not double-inserted.
    let glued = "\u{2060}、";
    let bound = kinsoku_bind(glued);
    assert_eq!(bound.as_ref().matches('\u{2060}').count(), 1);
    // Text without prohibited chars is left untouched (borrowed, no copy).
    let plain = "日本語の折り返しテスト";
    assert!(matches!(kinsoku_bind(plain), Cow::Borrowed(_)));
}

#[test]
fn curve_preset_pills_fit_widest_label() {
    use crate::widgets::curve_preset_pill_width;
    // 5 pills in a 320px plot with 8px gaps; widest label "Ease In-Out" ~48px.
    let w = curve_preset_pill_width(320.0, 5, 48.0, 8.0, 8.0);
    assert!(
        w >= 56.0,
        "pill must fit widest label + padding: {w} (REQ-422)"
    );
    assert!(
        5.0 * w + 4.0 * 8.0 <= 320.0 + 0.5,
        "pills must fit the plot: {w}"
    );
    // A very narrow plot still grows the pill enough to avoid clipping.
    let w = curve_preset_pill_width(180.0, 5, 48.0, 8.0, 8.0);
    assert!(
        w >= 56.0,
        "pill never clips the label even when crowded: {w}"
    );
}
