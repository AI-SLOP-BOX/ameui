//! Verification tests for issues #104 through #117.

use super::*;
use crate::app::{App, CanvasSlotDispatch, NativeMenuItem};
use crate::event::{AmeEvent, KeyModifiers};
use crate::platform::dialog_channel::{
    DialogOutcome, FileDialogHandle, decode_dialog_result_message, encode_dialog_result_message,
};
use crate::view::{
    CommandEntry, CommandPaletteView, ContextMenuItem, ScrollbarVisibility, TimelineMarker,
    TimelineView, View, ViewKind,
};
use vello::Scene;

#[test]
fn issue_104_106_117_app_trait_hooks_and_events_compile_and_roundtrip() {
    struct HookApp {
        ticks: u32,
        mapped: bool,
        releases: u32,
        repeats: u32,
        mod_changes: u32,
        draw_errors: Vec<String>,
    }
    impl App for HookApp {
        fn view(&mut self) -> View {
            View::Spacer
        }
        fn tick_interval(&self) -> Option<std::time::Duration> {
            Some(std::time::Duration::from_millis(33))
        }
        fn on_tick(&mut self) {
            self.ticks += 1;
        }
        fn on_window_mapped(&mut self) {
            self.mapped = true;
        }
        fn on_canvas_draw_error(&mut self, _canvas_id: &str, error: &str) {
            self.draw_errors.push(error.to_owned());
        }
        fn on_shortcut_release(&mut self, _key: &str, _modifiers: KeyModifiers) -> bool {
            self.releases += 1;
            true
        }
        fn on_shortcut_repeat(&mut self, _key: &str, _modifiers: KeyModifiers) -> bool {
            self.repeats += 1;
            true
        }
        fn on_modifiers_changed(&mut self, _modifiers: KeyModifiers) -> bool {
            self.mod_changes += 1;
            true
        }
    }

    let mut app = HookApp {
        ticks: 0,
        mapped: false,
        releases: 0,
        repeats: 0,
        mod_changes: 0,
        draw_errors: Vec::new(),
    };
    assert!(app.tick_interval().is_some());
    app.on_tick();
    app.on_window_mapped();
    app.on_canvas_draw_error("main", "atlas full");
    assert!(app.on_shortcut_release("Space", KeyModifiers::default()));
    assert!(app.on_shortcut_repeat("ArrowRight", KeyModifiers::default()));
    assert!(app.on_modifiers_changed(KeyModifiers {
        alt: true,
        ..Default::default()
    }));
    assert_eq!(app.ticks, 1);
    assert!(app.mapped);
    assert_eq!(app.releases, 1);
    assert_eq!(app.repeats, 1);
    assert_eq!(app.mod_changes, 1);
    assert_eq!(app.draw_errors, vec!["atlas full"]);

    let ev = AmeEvent::SurfaceStalled {
        reason: "timeout".to_owned(),
        count: 3,
    };
    let json = serde_json::to_string(&ev).expect("serialize");
    assert!(json.contains("surface_stalled"));
}

#[test]
fn issue_107_108_110_platform_handle_native_menu_and_dialog_channel() {
    let handle = crate::app::PlatformWindowHandle::X11Window(0x1234);
    assert_eq!(handle.as_u64(), 0x1234);

    let item = NativeMenuItem::new("save", "Save")
        .enabled(true)
        .checked(true)
        .shortcut("Primary+S")
        .expect("valid shortcut");
    assert_eq!(item.checked, Some(true));
    assert!(item.shortcut.is_some());
    let sep = NativeMenuItem::separator();
    assert!(sep.separator);
    let sub = NativeMenuItem::submenu("Recent", vec![NativeMenuItem::new("r1", "a.ame")]);
    assert_eq!(sub.submenu.len(), 1);

    let q: FileDialogHandle<DialogOutcome> = FileDialogHandle::new();
    q.push(DialogOutcome::Picked(std::path::PathBuf::from("/tmp/a.ame")));
    q.push(DialogOutcome::Cancelled);
    assert_eq!(
        q.try_take(),
        Some(DialogOutcome::Picked(std::path::PathBuf::from("/tmp/a.ame")))
    );
    assert_eq!(q.try_take(), Some(DialogOutcome::Cancelled));
    assert!(q.is_empty());

    let msg = encode_dialog_result_message(
        "open_proj",
        &DialogOutcome::Picked(std::path::PathBuf::from("/tmp/p.ame")),
    )
    .expect("encode");
    let (id, outcome) = decode_dialog_result_message(&msg).expect("decode");
    assert_eq!(id, "open_proj");
    assert_eq!(
        outcome,
        DialogOutcome::Picked(std::path::PathBuf::from("/tmp/p.ame"))
    );
}

#[test]
fn issue_109_116_dynamic_context_menu_and_command_palette_dsl_and_runtime() {
    let src = r#"
app DynamicMenus {
  window { title: "Menus" size: 640, 480 min_size: 320, 240 }
  record Entry { id: String; label: String; }
  bind has_clip: Bool = true;
  bind is_locked: Bool = true;
  bind recent: List<Entry> = [
    { id: "r1", label: "First" },
    { id: "r2", label: "Second" }
  ];
  action paste;
  action toggle_lock;
  action open_recent;
  action run_cmd;

  view {
    VStack(spacing: 8) {
      Text("Panel").context_menu() {
        If(has_clip) {
          Item("Paste", action: paste, disabled: is_locked)
        }
        Separator()
        Item("Lock", action: toggle_lock, checked: is_locked)
        Submenu("Recent") {
          ForEach(recent, rec) {
            Item("{rec.label}", action: open_recent)
          }
        }
      }
      CommandPalette(action: run_cmd, placeholder: "Search...") {
        Command("cmd.a", "Enabled Cmd", hint: "Cmd+E", category: "Edit")
        Command("cmd.b", "Disabled Cmd", disabled: is_locked, category: "Edit")
        If(has_clip) {
          Command("cmd.paste", "Paste Item")
        }
        ForEach(recent, rec) {
          Command("cmd.{rec.id}", "Open {rec.label}")
        }
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("dynamic_menus.ame", src).expect("compile");
    let tree = runtime.view_tree().expect("view tree");

    let mut found_ctx = false;
    let mut found_pal = false;
    fn walk(node: &crate::view::ViewNode, found_ctx: &mut bool, found_pal: &mut bool) {
        match &node.kind {
            ViewKind::ContextMenu { items } => {
                *found_ctx = true;
                assert!(items.iter().any(|i| i.label == "Paste" && i.disabled));
                assert!(items.iter().any(|i| i.separator));
                assert!(items.iter().any(|i| i.label == "Lock" && i.checked));
                let sub = items.iter().find(|i| i.label == "Recent").expect("submenu");
                assert_eq!(sub.submenu.len(), 2);
            }
            ViewKind::CommandPalette { commands, .. } => {
                *found_pal = true;
                assert_eq!(commands.len(), 5);
                assert_eq!(commands[0].category.as_deref(), Some("Edit"));
                assert!(commands[1].disabled);
                assert!(commands.iter().any(|c| c.id == "cmd.paste"));
                assert!(commands.iter().any(|c| c.id == "cmd.r1"));
            }
            _ => {}
        }
        for child in &node.children {
            walk(child, found_ctx, found_pal);
        }
    }
    walk(&tree.root, &mut found_ctx, &mut found_pal);
    assert!(found_ctx && found_pal);

    // Disabled CommandEntry cannot be committed.
    let mut renderer = WidgetRenderer::new();
    let state_ctx = crate::state::StateContext::default();
    let mut states = state_ctx.view_state_store();
    let pal_view = View::CommandPalette(
        CommandPaletteView::new([CommandEntry::new("disabled.cmd", "Nope").with_disabled(true)])
            .action_id("run_cmd"),
    );
    let pal_built = pal_view.build().expect("build");
    let pal_tree = &pal_built.tree;
    let mut scene = Scene::new();
    let theme = Theme::light();
    let viewport = Viewport {
        width: 400,
        height: 300,
    };
    renderer
        .draw(&mut scene, pal_tree, viewport, &mut states, &theme, 1.0)
        .expect("draw");
    renderer.active_palette = Some(pal_tree.root.identity.clone());
    assert_eq!(renderer.commit_palette(&mut states), None);
}

#[test]
fn issue_111_canvas_revision_and_invalidate() {
    struct RevDispatch {
        rev: u64,
        draws: usize,
    }
    impl CanvasSlotDispatch for RevDispatch {
        fn draw(&mut self, _id: &str, _scene: &mut Scene, _bounds: crate::app::CanvasBounds) {
            self.draws += 1;
        }
        fn scene_revision(&self, _id: &str) -> Option<u64> {
            Some(self.rev)
        }
    }

    let mut renderer = WidgetRenderer::new();
    let state_ctx = crate::state::StateContext::default();
    let mut states = state_ctx.view_state_store();
    let theme = Theme::light();
    let assets = crate::asset::AssetStore::default();
    let built_canvas = View::Canvas("main".to_owned()).build().expect("tree");
    let tree = &built_canvas.tree;
    let viewport = Viewport {
        width: 400,
        height: 300,
    };

    let mut dispatch = RevDispatch { rev: 1, draws: 0 };
    renderer
        .draw_with_assets_and_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &assets,
            &state_ctx,
            &mut dispatch,
        )
        .expect("draw 1");
    assert_eq!(dispatch.draws, 1);

    // Same revision -> cached scene reused (draws stays 1)
    renderer
        .draw_with_assets_and_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            true,
            &assets,
            &state_ctx,
            &mut dispatch,
        )
        .expect("draw 2");
    assert_eq!(dispatch.draws, 1);

    // Bump revision -> redraws
    dispatch.rev = 2;
    renderer
        .draw_with_assets_and_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            true,
            &assets,
            &state_ctx,
            &mut dispatch,
        )
        .expect("draw 3");
    assert_eq!(dispatch.draws, 2);

    // Explicit invalidate_canvas -> redraws even at same revision
    renderer.invalidate_canvas("main");
    renderer
        .draw_with_assets_and_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            true,
            &assets,
            &state_ctx,
            &mut dispatch,
        )
        .expect("draw 4");
    assert_eq!(dispatch.draws, 3);
}

#[test]
fn issue_112_113_115_ranged_markers_scrollbar_visibility_and_dynamic_context_menu() {
    let src = r##"
app TimelineRanges {
  window { title: "TL" size: 640, 240 min_size: 320, 160 }
  record Marker { time: Float; end: Float; label: String; color: String; }
  bind playhead: Float = 1.0;
  bind markers: List<Marker> = [
    { time: 2.0, end: 6.0, label: "Chorus", color: "#38BDF8" }
  ];
  action scrub;
  view {
    TimelineView(playhead, duration: 16.0, height: 120, markers: markers, on_scrub: scrub)
  }
}
"##;
    let runtime = crate::lang::compile("tl_ranges.ame", src).expect("compile");
    let tree = runtime.view_tree().expect("view tree");
    let mut found_marker = false;
    if let ViewKind::Timeline { markers, .. } = &tree.root.kind {
            assert_eq!(markers.len(), 1);
            assert_eq!(markers[0].time, 2.0);
            assert_eq!(markers[0].end, Some(6.0));
            assert_eq!(markers[0].color.as_deref(), Some("#38BDF8"));
        found_marker = true;
    }
    assert!(found_marker);

    // Rust TimelineMarker::range + end-edge resize
    let tl = TimelineView::new(1.0, 16.0, 120)
        .markers([TimelineMarker::range(2.0, 6.0, "Verse").with_color("#10B981")]);
    let tl_built = View::from(tl).build().expect("tl tree");
    let tl_tree = &tl_built.tree;
    let mut renderer = WidgetRenderer::new();
    let state_ctx = crate::state::StateContext::default();
    let mut states = state_ctx.view_state_store();
    let viewport = Viewport {
        width: 640,
        height: 240,
    };
    renderer
        .draw(&mut Scene::new(), tl_tree, viewport, &mut states, &Theme::dark(), 1.0)
        .expect("draw tl");
    let tb = &renderer.timeline_bounds[0];
    let end_x = f64::from(tb.x + tb.header_indent) + (6.0 - 0.0) * 60.0;
    let end_y = f64::from(tb.y + 10.0);
    let press = renderer.begin_timeline_drag(&mut states, end_x, end_y);
    assert!(matches!(press, Some(TimelinePressOutcome::Drag { .. })));
    let drag = renderer
        .update_timeline_drag(&mut states, end_x + 60.0, end_y)
        .expect("drag update");
    assert!(drag.marker_range_change.is_some());

    // #113: ScrollbarVisibility modes
    let (op_never, _, _) = crate::widgets::render::scroll::scrollbar_paint_spec_with(
        None,
        false,
        ScrollbarVisibility::Never,
    );
    assert_eq!(op_never, 0.0);
    let (op_always, _, _) = crate::widgets::render::scroll::scrollbar_paint_spec_with(
        None,
        false,
        ScrollbarVisibility::Always,
    );
    assert!(op_always > 0.4);
    let (op_auto_idle, _, _) = crate::widgets::render::scroll::scrollbar_paint_spec_with(
        None,
        false,
        ScrollbarVisibility::Auto,
    );
    assert!(op_auto_idle > 0.2);

    // #115: Dynamic context menu open & activate
    assert!(renderer.open_dynamic_context_menu_at(
        crate::view::ViewId(42),
        100.0,
        100.0,
        vec![
            ContextMenuItem::separator(),
            ContextMenuItem::new("track.freeze", "Freeze Track").checked(true),
        ],
    ));
    let (consumed, act) = renderer.activate_context_menu_at(120.0, 106.0 + 32.0 + 8.0);
    assert!(consumed);
    assert_eq!(
        act,
        Some((crate::view::ViewId(42), "track.freeze".to_owned()))
    );
}

#[test]
fn menu_foreach_index_binding_and_scrollbar_never_hit_test() {
    let src = r#"
app MenuIdx {
  window { title: "MenuIdx" size: 400, 300 min_size: 320, 240 }
  record Entry { label: String; }
  bind items: List<Entry> = [{ label: "Alpha" }, { label: "Beta" }];
  action run;
  action run_cmd;
  view {
    VStack(spacing: 8) {
      CommandPalette(action: run_cmd) {
        ForEach(items, item, index: idx) {
          Command("cmd.{idx}", "{idx}: {item.label}", category: "Cat")
        }
      }
      Text("Body").context_menu() {
        ForEach(items, item, index: idx) {
          Item("{idx}-{item.label}", action: run)
        }
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("menu_idx.ame", src).expect("compile");
    let tree = runtime.view_tree().expect("view tree");
    let json = serde_json::to_string(&tree).expect("json");
    assert!(json.contains("0: Alpha") && json.contains("1: Beta"));
    assert!(json.contains("0-Alpha") && json.contains("1-Beta"));

    let mut renderer = WidgetRenderer::new();
    let mut states = crate::state::StateContext::default().view_state_store();
    let motion = states
        .state_for(&crate::view::NodePath::default(), ScrollMotion::default())
        .expect("motion");
    renderer.scroll_bounds = vec![ScrollBounds {
        identity: crate::view::NodePath::default(),
        motion,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
        max_offset: 300.0,
        horizontal: false,
        scrollbar: ScrollbarVisibility::Never,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    }];
    assert!(!renderer.scrollbar_hovered_at(195.0, 20.0));
    assert!(!renderer.begin_scrollbar_drag(&mut states, 195.0, 20.0));
}

#[test]
fn timeline_on_marker_range_change_dispatches_action_event() {
    let src = r#"
app TimelineRangeEvt {
  window { title: "TL" size: 480, 240 min_size: 320, 180 }
  bind playhead: Float = 0.0;
  action on_range;
  view {
    TimelineView(
      playhead,
      duration: 10.0,
      on_marker_range_change: on_range
    )
  }
}
"#;
    let runtime = crate::lang::compile("tl_range.ame", src).expect("compile");
    let tree = runtime.view_tree().expect("view tree");
    let timeline_id = tree
        .root
        .children
        .iter()
        .find(|n| matches!(n.kind, crate::view::ViewKind::Timeline { .. }))
        .map(|n| n.id)
        .unwrap_or(tree.root.id);
    let event = crate::event::timeline_action_invoked(
        &tree,
        timeline_id,
        crate::event::TimelineInput::MarkerRangeChange {
            index: 1,
            start: 2.0,
            end: 5.5,
        },
    )
    .expect("marker range action event");
    match event {
        crate::event::AmeEvent::ActionInvoked {
            action_id,
            value: Some(crate::event::ActionValue::Text(json)),
            ..
        } => {
            assert_eq!(action_id, "on_range");
            assert!(json.contains("\"index\":1"));
            assert!(json.contains("\"start\":2.0"));
            assert!(json.contains("\"end\":5.5"));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[test]
fn aot_emits_command_entry_modifiers_and_scrollview_scrollbar() {
    let src = r#"
app AotParity {
  window { title: "AotParity" size: 400, 300 min_size: 320, 240 }
  action run_cmd;
  view {
    VStack(spacing: 8) {
      CommandPalette(action: run_cmd) {
        Command("cmd.a", "Run", hint: "Cmd+R", disabled: true, category: "File")
      }
      ScrollView(120, scrollbar: never) {
        Text("Item")
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("aot_parity.ame", src).expect("compile");
    let emitted = crate::lang::emit_static_view_rust(&runtime)
        .expect("emit aot");
    assert!(emitted.contains(".with_hint(\"Cmd+R\")"));
    assert!(emitted.contains(".with_disabled(true)"));
    assert!(emitted.contains(".with_category(\"File\")"));
    assert!(emitted.contains("ScrollbarVisibility::Never"));
}

#[test]
fn dynamic_context_menu_prefix_jump_works_without_bounds() {
    let mut renderer = WidgetRenderer::new();
    assert!(renderer.open_dynamic_context_menu_at(
        crate::view::ViewId(99),
        10.0,
        10.0,
        vec![
            ContextMenuItem::new("a", "Alpha"),
            ContextMenuItem::separator(),
            ContextMenuItem::new("f", "Freeze"),
        ],
    ));
    assert!(renderer.jump_context_menu_by_prefix("f"));
    assert_eq!(
        renderer.activate_context_menu_selection(),
        Some((crate::view::ViewId(99), "f".to_owned()))
    );
}

#[test]
fn context_menu_submenu_updates_menu_height_immediately() {
    let mut renderer = WidgetRenderer::new();
    assert!(renderer.open_dynamic_context_menu_at(
        crate::view::ViewId(7),
        20.0,
        20.0,
        vec![
            ContextMenuItem::submenu(
                "More",
                vec![
                    ContextMenuItem::new("s1", "Sub 1"),
                    ContextMenuItem::new("s2", "Sub 2"),
                    ContextMenuItem::new("s3", "Sub 3"),
                    ContextMenuItem::new("s4", "Sub 4"),
                ],
            ),
        ],
    ));
    let (consumed, act) = renderer.activate_context_menu_at(40.0, 32.0);
    assert!(consumed && act.is_none());
    let (consumed2, act2) = renderer.activate_context_menu_at(40.0, 26.0 + 3.0 * 32.0 + 8.0);
    assert!(consumed2);
    assert_eq!(act2, Some((crate::view::ViewId(7), "s4".to_owned())));
}
