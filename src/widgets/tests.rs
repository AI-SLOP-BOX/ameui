use super::*;
use crate::{
    app::StateContext,
    view::{StableKey, TableColumn, TextAreaView, TextFieldView, View},
};

#[path = "tests/interactions.rs"]
mod interactions;
#[path = "tests/layout.rs"]
mod layout;
#[path = "tests/motion_audit.rs"]
mod motion_audit;
#[path = "tests/navigation_transitions.rs"]
mod navigation_transitions;
#[path = "tests/rendering_controls.rs"]
mod rendering_controls;
#[path = "tests/token_and_property_transitions.rs"]
mod token_and_property_transitions;

fn primary_modifiers() -> KeyModifiers {
    // Matches the `DesktopPlatform::MacOs` used in the selection tests
    // (macOS primary = Command/Super). Platform-parametrized tests should
    // build modifiers directly instead of using this macOS shorthand.
    KeyModifiers {
        super_key: true,
        ..Default::default()
    }
}

fn focused_editor(value: &str, cursor: usize, anchor: usize) -> (WidgetRenderer, ViewId) {
    let tree = View::TextField(TextFieldView::new(value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let node = &tree.root;
    let identity = node.identity.clone();
    let id = node.id;
    let editor = StateContext::default().state(TextEditorState {
        cursor,
        anchor,
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(identity.clone());
    renderer.text_field_bounds.push(TextFieldBounds {
        id,
        identity,
        value: value.to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: false,
        allow_reveal: false,
        font_size: 16.0,
        editor,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 44.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    (renderer, id)
}

fn focused_area(value: &str, cursor: usize, anchor: usize) -> (WidgetRenderer, ViewId) {
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let node = &tree.root;
    let identity = node.identity.clone();
    let id = node.id;
    let editor = StateContext::default().state(TextEditorState {
        cursor,
        anchor,
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(identity.clone());
    renderer.text_field_bounds.push(TextFieldBounds {
        id,
        identity,
        value: value.to_owned(),
        multiline: true,
        editable: true,
        autofocus: false,
        password: false,
        allow_reveal: false,
        font_size: 16.0,
        editor,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 160.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    (renderer, id)
}

#[test]
fn revisioned_assets_decode_off_thread_and_prune_when_references_disappear() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="20"><rect width="32" height="20" fill="#31786f"/></svg>"##;
    let mut assets = AssetStore::default();
    assets.insert(
        AssetKey::new("test.asset", 1).unwrap(),
        Ok(AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap()),
    );
    let tree = View::ScrollView {
        height: 220,
        follow_bottom: false,
        scroll_to: None,
        children: vec![
            View::Button(crate::view::ButtonView::new("Stable sibling")),
            View::Text("Retained sibling scene".to_owned()),
            crate::view::AssetImageWithFit("test.asset", 1, 80, 60, crate::view::ImageFit::Contain),
            crate::view::AssetImageWithFit("test.asset", 1, 100, 60, crate::view::ImageFit::Cover),
            crate::view::AssetImageWithFit("test.asset", 1, 120, 60, crate::view::ImageFit::Fill),
        ],
    }
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = Viewport {
        width: 360,
        height: 240,
    };
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            2.0,
            false,
            &assets,
            &context,
        )
        .unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !renderer.asset_decode_in_flight.is_empty() && Instant::now() < deadline {
        scene = Scene::new();
        renderer
            .draw_with_assets(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                2.0,
                true,
                &assets,
                &context,
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        renderer.asset_decode_in_flight.is_empty(),
        "asset workers did not finish"
    );
    assert_eq!(renderer.asset_images.len(), 3);
    assert!(
        renderer
            .asset_images
            .keys()
            .all(|key| [160, 200, 240].contains(&key.width))
    );
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);
    assert_eq!(renderer.button_bounds.len(), 1);
    assert_eq!(renderer.focus_order.len(), 1);
    assert_eq!(renderer.scroll_bounds.len(), 1);
    assert!(renderer.active_clips.is_empty());
    assert!(renderer.retained_scene_hits > 0);

    let replacement_tree = View::VStack(vec![crate::view::AssetImageWithFit(
        "test.asset",
        2,
        80,
        60,
        crate::view::ImageFit::Contain,
    )])
    .build()
    .unwrap()
    .tree;
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &replacement_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert!(
        renderer.asset_images.is_empty(),
        "new revision must discard old render resources"
    );
    assert_eq!(
        renderer.take_asset_requests(),
        vec![AssetKey::new("test.asset", 2).unwrap()]
    );

    let empty_tree = View::Text("assets removed".to_owned())
        .build()
        .unwrap()
        .tree;
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &empty_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert!(renderer.asset_images.is_empty());
    assert_eq!(renderer.asset_image_bytes, 0);
}

struct CountingCanvasDispatch {
    draws: usize,
    dirty: bool,
    last_bounds: Option<crate::app::CanvasBounds>,
}

impl CountingCanvasDispatch {
    fn new(dirty: bool) -> Self {
        Self {
            draws: 0,
            dirty,
            last_bounds: None,
        }
    }
}

impl crate::app::CanvasSlotDispatch for CountingCanvasDispatch {
    fn draw(
        &mut self,
        _canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        self.draws += 1;
        self.last_bounds = Some(bounds);
        scene.fill(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            vello::peniko::Color::from_rgba8(200, 30, 30, 255),
            None,
            &vello::kurbo::Rect::new(0.0, 0.0, 40.0, 40.0),
        );
    }

    fn scene_dirty(&self, _canvas_id: &str) -> bool {
        self.dirty
    }
}

fn paint_canvas(
    renderer: &mut WidgetRenderer,
    dispatch: &mut CountingCanvasDispatch,
    viewport: Viewport,
) -> Scene {
    paint_canvas_at_scale(renderer, dispatch, viewport, 1.0)
}

fn paint_canvas_at_scale(
    renderer: &mut WidgetRenderer,
    dispatch: &mut CountingCanvasDispatch,
    viewport: Viewport,
    scale_factor: f32,
) -> Scene {
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            scale_factor,
            false,
            &AssetStore::default(),
            &context,
            dispatch,
        )
        .expect("canvas scene records");
    scene
}

fn harness_bg_color() -> [u8; 4] {
    let bg = crate::theme::Theme::light().background;
    let as_tuple = bg.to_rgba8().to_u8_array();
    [as_tuple[0], as_tuple[1], as_tuple[2], as_tuple[3]]
}

#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp01b.rs"]
mod grp01b;
#[path = "tests/grp02.rs"]
mod grp02;
#[path = "tests/grp03.rs"]
mod grp03;
#[path = "tests/grp04.rs"]
mod grp04;
#[path = "tests/grp04b.rs"]
mod grp04b;
#[path = "tests/grp05.rs"]
mod grp05;
#[path = "tests/grp06.rs"]
mod grp06;
#[path = "tests/grp06b.rs"]
mod grp06b;
#[path = "tests/grp07.rs"]
mod grp07;
#[path = "tests/grp07b.rs"]
mod grp07b;
#[path = "tests/grp08.rs"]
mod grp08;
#[path = "tests/grp09.rs"]
mod grp09;
#[path = "tests/grp10.rs"]
mod grp10;
#[path = "tests/grp11.rs"]
mod grp11;
#[path = "tests/grp12.rs"]
mod grp12;
#[path = "tests/grp12_part2.rs"]
mod grp12_part2;
#[path = "tests/select_stem.rs"]
mod select_stem;
#[path = "tests/zoom_lod.rs"]
mod zoom_lod;

#[path = "tests/feel_modifiers.rs"]
mod feel_modifiers;
#[path = "tests/magnetic_drag.rs"]
mod magnetic_drag;
#[path = "tests/row_reorder.rs"]
mod row_reorder;

#[path = "tests/grp_issues.rs"]
mod grp_issues;
#[path = "tests/grp_issues_b.rs"]
mod grp_issues_b;
#[path = "tests/grp_issues_b_part2.rs"]
mod grp_issues_b_part2;
#[path = "tests/grp_issues_c.rs"]
mod grp_issues_c;
#[path = "tests/grp_issues_c_part2.rs"]
mod grp_issues_c_part2;
#[path = "tests/grp_issues_c_part3.rs"]
mod grp_issues_c_part3;
#[path = "tests/grp_issues_part2.rs"]
mod grp_issues_part2;
#[path = "tests/rtl_direction_wiring.rs"]
mod rtl_direction_wiring;
#[path = "tests/text_edit_audit.rs"]
mod text_edit_audit;
