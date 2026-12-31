//! Verification tests for issues #104 through #117 (part 3).

use super::*;
use crate::view::{ContextMenuItem, ScrollbarVisibility};

#[test]
fn transformed_text_field_cursor_and_password_reveal_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let editor = context.state(TextEditorState::default());
    let path = crate::view::NodePath::default().child_key(crate::view::StableKey::from(601_u64));
    let transform = vello::kurbo::Affine::translate((240.0, 120.0));
    renderer.text_field_bounds.push(TextFieldBounds {
        id: crate::view::ViewId(601),
        identity: path.clone(),
        value: "abcdefghij".to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: true,
        allow_reveal: true,
        font_size: 14.0,
        editor: editor.clone(),
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Clicking near the left padding (local x = 24.0 -> world x = 264.0) must
    // place the cursor near the beginning, not at the end ("abcdefghij".len()).
    assert!(renderer.set_focus_at(264.0, 136.0));
    let cursor = editor.get().cursor;
    assert!(
        cursor > 0 && cursor < 6,
        "cursor should land in the first half of text, got {cursor}"
    );

    assert!(!renderer.toggle_password_reveal_at(190.0, 16.0));
    assert!(renderer.toggle_password_reveal_at(240.0 + 185.0, 136.0));
    assert!(editor.get().password_revealed);
}

#[test]
fn transformed_drag_value_double_click_focuses_text_field() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let editor = context.state(TextEditorState::default());
    let field_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(602_u64));
    let slider_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(603_u64));
    let transform = vello::kurbo::Affine::translate((300.0, 160.0));

    renderer.text_field_bounds.push(TextFieldBounds {
        id: crate::view::ViewId(602),
        identity: field_path.clone(),
        value: "42.5".to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: false,
        allow_reveal: false,
        font_size: 14.0,
        editor: editor.clone(),
        x: 0.0,
        y: 0.0,
        width: 60.0,
        height: 28.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.slider_bounds.push(SliderBounds {
        id: crate::view::ViewId(603),
        identity: slider_path,
        value: 42.5,
        min: 0.0,
        max: 100.0,
        disabled: false,
        scrub: None,
        x: 68.0,
        y: 0.0,
        width: 120.0,
        height: 28.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    assert!(renderer.focus_drag_value_input(300.0 + 90.0, 160.0 + 14.0));
    assert_eq!(renderer.focused_text_field_identity(), Some(&field_path));
    assert_eq!(editor.get().anchor, 0);
    assert_eq!(editor.get().cursor, 4);
}

#[test]
fn transformed_timeline_scrub_pan_and_zoom_use_paint_transform() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let path = crate::view::NodePath::default();
    let transform = vello::kurbo::Affine::translate((220.0, 140.0));
    renderer.timeline_bounds.push(TimelineBounds {
        id: crate::view::ViewId(701),
        identity: path.clone(),
        playhead: 0.0,
        duration: 10.0,
        zoom: None,
        offset: None,
        header_indent: 0.0,
        axis: crate::view::TimelineTimeAxis::Seconds,
        markers: Vec::new(),
        loop_region: None,
        loop_gesture_band: false,
        selection: None,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 60.0,
        ruler_height: 24.0,
        disabled: false,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Click in ruler at local (100, 10) -> world (320, 150)
    let press = renderer
        .begin_timeline_drag(&mut states, 320.0, 150.0)
        .expect("ruler scrub starts on translated timeline");
    let TimelinePressOutcome::Drag {
        scrub_time: Some(t0),
        ..
    } = press
    else {
        panic!("expected scrub outcome, got {press:?}");
    };
    assert!(
        (t0 - (100.0 / 60.0)).abs() < 1e-6,
        "unexpected initial scrub time {t0}"
    );

    // Drag to local (150, 10) -> world (370, 150)
    let update = renderer
        .update_timeline_drag(&mut states, 370.0, 150.0)
        .expect("scrub update");
    assert!((update.scrub_time.unwrap() - 2.5).abs() < 1e-6);
    renderer.end_timeline_drag(&mut states);

    // Zoom with modifier at local (100, 30) -> world (320, 170)
    let (consumed, nav) = renderer.scroll_timeline_at(&mut states, 320.0, 170.0, 0.0, -200.0, true);
    assert!(consumed);
    assert!(nav.is_some());
}

#[test]
fn transformed_selection_item_hit_test_and_center_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let id = crate::view::ViewId(702);
    let path = crate::view::NodePath::default();
    let transform = vello::kurbo::Affine::translate((300.0, 180.0));
    renderer.selection_bounds.push(SelectionBounds {
        id,
        identity: path,
        group: "items".to_string(),
        key: "alpha".to_string(),
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Un-transformed local coordinate must miss
    assert!(
        renderer
            .selection_action_at(
                60.0,
                16.0,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::Linux,
            )
            .is_none()
    );

    // Transformed world coordinate must hit
    let hit = renderer.selection_action_at(
        360.0,
        196.0,
        KeyModifiers::default(),
        crate::platform::DesktopPlatform::Linux,
    );
    assert!(hit.is_some(), "expected transformed selection item to hit");
    assert_eq!(renderer.interactive_center(id), Some((360.0, 196.0)));
}

#[test]
fn transformed_card_hover_action_context_menu_and_cursor_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((280.0, 190.0));
    let card_id = crate::view::ViewId(801);
    let hover_id = crate::view::ViewId(802);
    let menu_id = crate::view::ViewId(803);
    let path = crate::view::NodePath::default();

    renderer.card_bounds.push(CardBounds {
        id: card_id,
        identity: path.clone(),
        radius: 8.0,
        hover_duration_ms: 140,
        hover_easing: crate::view::Easing::EaseOut,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.hover_action_bounds.push(HoverActionBounds {
        id: hover_id,
        identity: path.clone(),
        enter_action_id: Some("enter".to_owned()),
        exit_action_id: Some("exit".to_owned()),
        exit_delay_ms: 0,
        hover_group_id: None,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: menu_id,
        identity: path.clone(),
        items: vec![ContextMenuItem::new("a", "Alpha")],
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.cursor_bounds.push(CursorBounds {
        name: crate::app::CANVAS_POINTER_LOCK_MARKER.to_owned(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        tooltip: None,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Local coordinate must miss
    assert!(!renderer.pointer_lock_marker_at(20.0, 20.0));
    assert!(!renderer.open_context_menu_at(20.0, 20.0));
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.hovered_card.is_none());
    assert!(renderer.active_hover_actions.is_empty());

    // World coordinate must hit
    assert!(renderer.pointer_lock_marker_at(300.0, 210.0));
    assert!(renderer.open_context_menu_at(300.0, 210.0));
    renderer.close_context_menu();
    renderer.update_hover(300.0, 210.0);
    assert_eq!(renderer.hovered_card, Some(path.clone()));
    assert!(renderer.active_hover_actions.contains_key(&path));
}

#[test]
fn transformed_scroll_offset_button_center_and_overlay_hover_action_guard() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let transform = vello::kurbo::Affine::translate((240.0, 150.0));

    // scroll_offset_at must inverse-map paint_transform.
    let motion = context.state(ScrollMotion {
        offset: 42.0,
        ..ScrollMotion::default()
    });
    renderer.scroll_bounds.push(ScrollBounds {
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(901_u64)),
        motion,
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 80.0,
        max_offset: 200.0,
        horizontal: false,
        scrollbar: ScrollbarVisibility::Auto,
        clips: Vec::new(),
        paint_transform: transform,
    });
    assert_eq!(renderer.scroll_offset_at(40.0, 40.0), None);
    assert_eq!(renderer.scroll_offset_at(280.0, 190.0), Some((42.0, 200.0)));

    // interactive_center must apply paint_transform for buttons.
    let btn_id = crate::view::ViewId(902);
    renderer.button_bounds.push(ButtonBounds {
        id: btn_id,
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(902_u64)),
        hovered: context.state(false),
        pressed: context.state(false),
        disabled: false,
        tooltip: None,
        selection_group: None,
        selection_key: None,
        action_id: Some("act".to_owned()),
        action_value: None,
        tone: ButtonTone::Secondary,
        selected: false,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    assert_eq!(renderer.interactive_center(btn_id), Some((290.0, 170.0)));

    // dynamic_canvas_tooltip hover check must respect canvas_paint_transforms.
    renderer.canvas_by_id.insert("c903".to_owned(), 0);
    renderer.canvas_bounds.push((
        "c903".to_owned(),
        crate::app::CanvasBounds {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 60.0,
            clip_x: 0.0,
            clip_y: 0.0,
            clip_width: 100.0,
            clip_height: 60.0,
            scale_factor: 1.0,
        },
    ));
    renderer.canvas_paint_transforms.push(transform);
    renderer.set_dynamic_canvas_tooltip("c903", Some("Node Tip".to_owned()), 290.0, 180.0);
    renderer.update_hover(290.0, 180.0);
    assert!(
        renderer.machines.hover.tooltip_deadline().is_some(),
        "transformed canvas dynamic tooltip should schedule hover deadline"
    );

    // HoverAction blocked by a modal overlay must not fire enter_action_id.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(904_u64));
    let hover_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(905_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(904),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.hover_action_bounds.push(HoverActionBounds {
        id: crate::view::ViewId(905),
        identity: hover_path.clone(),
        enter_action_id: Some("should_not_fire".to_owned()),
        exit_action_id: None,
        exit_delay_ms: 0,
        hover_group_id: None,
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.update_hover(20.0, 20.0);
    assert!(!renderer.active_hover_actions.contains_key(&hover_path));
    assert!(renderer.pending_hover_actions.is_empty());
}

#[test]
fn transformed_command_palette_and_card_overlay_guard() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((240.0, 140.0));
    let palette_id = crate::view::ViewId(910);
    let palette_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(910_u64));

    renderer.palette_bounds.push(CommandPaletteBounds {
        id: palette_id,
        identity: palette_path,
        commands: vec![crate::view::CommandEntry::new("cmd.run", "Run")],
        autofocus: false,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 160.0,
        clips: Vec::new(),
        ime_cursor_rect: None,
        paint_transform: transform,
    });

    // Un-transformed local coordinate must miss.
    assert!(matches!(
        renderer.palette_pointer_down(&mut states, 40.0, 56.0),
        PalettePointerOutcome::None
    ));
    // World coordinate on first command row (query row height + padding) must activate.
    assert_eq!(
        renderer.palette_pointer_down(&mut states, 280.0, 140.0 + 56.0),
        PalettePointerOutcome::Activated(palette_id, "cmd.run".to_owned())
    );

    // Card behind a modal overlay must not become hovered_card.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(911_u64));
    let card_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(912_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(911),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.card_bounds.push(CardBounds {
        id: crate::view::ViewId(912),
        identity: card_path,
        radius: 8.0,
        hover_duration_ms: 140,
        hover_easing: crate::view::Easing::EaseOut,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 60.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.hovered_card.is_none());
}

#[test]
fn transformed_palette_geometry_and_overlay_tooltip_pointer_lock_guards() {
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((180.0, 110.0));
    let palette_id = crate::view::ViewId(920);
    let palette_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(920_u64));

    renderer.palette_bounds.push(CommandPaletteBounds {
        id: palette_id,
        identity: palette_path.clone(),
        commands: vec![crate::view::CommandEntry::new("cmd.open", "Open")],
        autofocus: false,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 120.0,
        clips: Vec::new(),
        ime_cursor_rect: Some((20.0, 8.0, 1.0, 16.0)),
        paint_transform: transform,
    });
    renderer.active_palette = Some(palette_path);

    // palette_query_center must apply paint_transform.
    assert_eq!(
        renderer.palette_query_center(palette_id),
        Some((
            180.0 + 100.0,
            110.0 + f64::from(PALETTE_QUERY_ROW_HEIGHT * 0.5)
        ))
    );
    // palette_ime_cursor_geometry must apply paint_transform.
    assert_eq!(
        renderer.palette_ime_cursor_geometry(),
        Some((200.0, 118.0, 1.0, 16.0))
    );

    // Modal overlay must block both cursor tooltip hover and pointer_lock_marker_at.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(921_u64));
    let tip_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(922_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(921),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.cursor_bounds.push(CursorBounds {
        name: crate::app::CANVAS_POINTER_LOCK_MARKER.to_owned(),
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 40.0,
        tooltip: Some(TooltipMarker {
            id: crate::view::ViewId(922),
            identity: tip_path,
            delay_ms: Some(0),
        }),
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert!(!renderer.pointer_lock_marker_at(20.0, 20.0));
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.machines.hover.tooltip_deadline().is_none());
}

#[test]
fn transformed_clips_are_inverse_mapped_for_slider_split_and_password_reveal() {
    let transform = vello::kurbo::Affine::translate((240.0, 120.0));
    let clip = ClipBounds {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 40.0,
        paint_transform: transform,
    };
    let slider = SliderBounds {
        id: crate::view::ViewId(701),
        identity: crate::view::NodePath::default(),
        value: 0.0,
        min: 0.0,
        max: 100.0,
        disabled: false,
        scrub: None,
        x: 0.0,
        y: 0.0,
        width: 260.0,
        height: 20.0,
        clips: vec![clip],
        paint_transform: transform,
    };
    // World (250,125) maps to local (10,5), inside both node and clip.
    assert!(contains_slider(&slider, 250.0, 125.0));
    // World (460,125) maps to local (220,5), outside the transformed clip.
    assert!(!contains_slider(&slider, 460.0, 125.0));

    let split = SplitPaneBounds {
        id: crate::view::ViewId(702),
        identity: crate::view::NodePath::default(),
        axis: crate::view::StackAxis::Horizontal,
        ratio: 0.5,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 40.0,
        clips: vec![clip],
        paint_transform: transform,
    };
    // Divider sits at local x=100; world point (340,140) inverse-maps onto it.
    assert!(split_divider_contains(
        &split,
        340.0,
        140.0,
        crate::rtl_layout::TextDirection::Ltr
    ));

    let context = StateContext::default();
    let editor = context.state(TextEditorState::default());
    let mut renderer = WidgetRenderer::new();
    renderer.text_field_bounds.push(TextFieldBounds {
        id: crate::view::ViewId(703),
        identity: crate::view::NodePath::default(),
        value: "secret".to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: true,
        allow_reveal: true,
        font_size: 14.0,
        editor,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 32.0,
        clips: vec![clip],
        paint_transform: transform,
    });
    assert!(renderer.toggle_password_reveal_at(240.0 + 185.0, 120.0 + 16.0));
}

#[test]
fn named_cursor_at_respects_the_paint_transform() {
    let transform = vello::kurbo::Affine::translate((300.0, 200.0));
    let bounds = [CursorBounds {
        name: "pointer".to_owned(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        tooltip: None,
        clips: Vec::new(),
        paint_transform: transform,
    }];
    assert_eq!(
        named_cursor_at(&bounds, 20.0, 20.0),
        None,
        "local coordinates must not match a transformed cursor region"
    );
    assert_eq!(
        named_cursor_at(&bounds, 300.0, 200.0),
        Some("pointer".to_owned())
    );
    assert_eq!(
        named_cursor_at(&bounds, 320.0, 220.0),
        Some("pointer".to_owned())
    );
    assert_eq!(
        named_cursor_at(&bounds, 400.0, 240.0),
        None,
        "point past the transformed region must miss"
    );
}
