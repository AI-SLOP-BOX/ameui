use super::*;

#[test]
fn text_area_block_selection_handles_different_line_lengths_and_combining_graphemes() {
    // 3 lines with different lengths, soft-wrapping potential, and combining graphemes (か\u{3099} = が, 👩‍💻 = ZWJ emoji)
    let line1 = "Short 1";
    let line2 = "Much longer line with Japanese combining か\u{3099} and emoji 👩‍💻 embedded";
    let line3 = "Line 3 middle";
    let value = format!("{line1}\n{line2}\n{line3}");

    let (mut renderer, id) = focused_area(&value, 0, 0);
    // Ensure field has enough dimensions
    renderer.text_field_bounds[0].width = 300.0;
    renderer.text_field_bounds[0].height = 200.0;

    // Begin block selection at top left (row 0)
    assert!(renderer.begin_block_selection(15.0, 15.0));
    assert!(
        renderer.text_field_bounds[0]
            .editor
            .get()
            .block_selection
            .is_some()
    );

    // Update block selection down across all 3 lines to x=80.0, y=60.0
    assert!(renderer.update_block_selection(80.0, 60.0));
    let editor = renderer.text_field_bounds[0].editor.get();
    let ranges = editor
        .block_selection
        .as_ref()
        .expect("block selection active");
    assert!(
        ranges.len() >= 3,
        "block selection spans at least 3 visual/logical rows"
    );

    // All ranges must be on valid UTF-8 and char boundaries
    for range in ranges {
        assert!(value.is_char_boundary(range.start));
        assert!(value.is_char_boundary(range.end));
        assert!(range.start <= range.end);
        assert!(range.end <= value.len());
    }

    // Verify selected_text returns rectangular lines separated by newline
    let selected = renderer.selected_text();
    assert!(
        selected.is_some(),
        "selected_text should return content for block selection"
    );
    let selected_str = selected.unwrap();
    let sel_lines: Vec<&str> = selected_str.split('\n').collect();
    assert_eq!(sel_lines.len(), ranges.len());

    // Test copy and delete selection
    let deleted = renderer.delete_selection();
    assert!(
        deleted.is_some(),
        "delete_selection should delete block selection"
    );
    let (deleted_id, new_value) = deleted.unwrap();
    assert_eq!(deleted_id, id);
    assert!(new_value.len() < value.len());
    // Characters left must still be valid UTF-8
    assert!(std::str::from_utf8(new_value.as_bytes()).is_ok());

    // Test inserting text into a new block selection
    let (mut renderer2, id2) = focused_area(&value, 0, 0);
    renderer2.text_field_bounds[0].width = 300.0;
    renderer2.text_field_bounds[0].height = 200.0;
    assert!(renderer2.begin_block_selection(15.0, 15.0));
    assert!(renderer2.update_block_selection(50.0, 50.0));
    let inserted = renderer2.insert_text("PREFIX_");
    assert!(inserted.is_some());
    let (ins_id, ins_value) = inserted.unwrap();
    assert_eq!(ins_id, id2);
    assert!(ins_value.contains("PREFIX_"));
}

#[test]
fn text_area_vertical_navigation_moves_between_soft_wrapped_rows() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 10, 10);
    renderer.text_field_bounds[0].width = 100.0;
    let field = renderer.text_field_bounds[0].clone();
    renderer.edit_key("Named(ArrowUp)", KeyModifiers::default());
    assert!(field.editor.get().cursor < 10);
    assert!(field.editor.get().preferred_x.is_some());
}

#[test]
fn drawing_text_area_keeps_the_caret_visible_in_long_content() {
    let value = (0..30)
        .map(|index| format!("備考 {index}: この行は縦方向のスクロール確認用です"))
        .collect::<Vec<_>>()
        .join("\n");
    let tree = View::TextArea(crate::view::TextAreaView::new(&value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let editor = states
        .state_for(&tree.root.identity, TextEditorState::default())
        .expect("editor state initializes");
    editor.update(|state| {
        state.cursor = value.len();
        state.anchor = value.len();
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long TextArea draws");
    assert!(editor.get().vertical_scroll > 0.0);
}

#[test]
fn long_text_field_scrolls_to_caret_and_maps_clicks_through_offset() {
    let value = "0123456789".repeat(60);
    let tree = View::TextField(TextFieldView::new(&value, "Search"))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 200,
    };
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long value frame draws");

    let field = renderer.text_field_bounds[0].clone();
    let editor = field.editor.get();
    let content_width = field.width - 24.0;
    // The paint path now places the caret with cosmic-text layout (REQ-055);
    // assert scroll visibility against the same position source.
    let font_size = field.font_size;
    let affinity = editor.cursor_affinity;
    let caret_x = renderer
        .single_line_caret_x(value.as_str(), font_size, 240.0, value.len(), affinity)
        .expect("caret position at the end of the line");
    assert!(editor.horizontal_scroll > 0.0);
    assert!(caret_x - editor.horizontal_scroll >= 0.0);
    assert!(
        caret_x - editor.horizontal_scroll <= content_width + 1.0,
        "caret={caret_x}, scroll={}, content={content_width}, field_width={}",
        editor.horizontal_scroll,
        field.width,
    );
    let ime_x = renderer.ime_cursor_location().unwrap().0;
    assert!(ime_x <= f64::from(field.x + field.width - 12.0));
    assert!(renderer.select_to(f64::from(field.x + 12.0)));
    let clicked_cursor = field.editor.get().cursor;
    assert!(clicked_cursor > 0 && clicked_cursor < value.len());
    // A single-line input renders with `Wrap::None`, so the IME caret stays
    // inside the first line box instead of moving down through wrapped rows.
    let line_height = field.font_size * 1.35;
    let ime_y = renderer.ime_cursor_location().unwrap().1;
    let expected_single_line_y = f64::from(field.y + ((field.height - line_height) * 0.5).max(4.0));
    assert!(
        (ime_y - expected_single_line_y).abs() < 1.0,
        "single-line input must not wrap (ime_y={ime_y}, expected={expected_single_line_y})"
    );
}

#[test]
fn shift_arrow_selects_by_grapheme_and_plain_arrow_collapses_selection() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 5);
    assert_eq!(
        renderer.edit_key(
            "Named(ArrowLeft)",
            KeyModifiers {
                shift: true,
                ..Default::default()
            }
        ),
        None
    );
    let selected = renderer.text_field_bounds[0].editor.get();
    assert_eq!(selected.cursor, 1);
    assert_eq!(selected.anchor, 5);
    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    let collapsed = renderer.text_field_bounds[0].editor.get();
    assert_eq!(collapsed.cursor, 1);
    assert_eq!(collapsed.anchor, 1);
    assert_eq!(renderer.insert_text("語"), Some((id, "a語🙂b".to_owned())));
}

#[test]
fn asset_render_cache_enforces_entry_and_byte_budgets() {
    let mut renderer = WidgetRenderer::new();
    let tiny = ImageData {
        data: Blob::new(Arc::new(vec![0; 4])),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 1,
        height: 1,
    };
    for revision in 0..25 {
        renderer.cache_asset_image(
            AssetRenderKey {
                asset: AssetKey::new(format!("asset-{revision}"), 0).unwrap(),
                width: 1,
                height: 1,
                fit: crate::view::ImageFit::Contain,
            },
            tiny.clone(),
        );
    }
    assert_eq!(renderer.asset_images.len(), 24);
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);

    let large = AssetRenderKey {
        asset: AssetKey::new("large", 0).unwrap(),
        width: 4096,
        height: 4096,
        fit: crate::view::ImageFit::Contain,
    };
    renderer.cache_asset_image(large.clone(), tiny.clone());
    let after_budget = AssetRenderKey {
        asset: AssetKey::new("after-budget", 0).unwrap(),
        width: 1,
        height: 1,
        fit: crate::view::ImageFit::Contain,
    };
    renderer.cache_asset_image(after_budget.clone(), tiny);
    assert!(!renderer.asset_images.contains_key(&large));
    assert!(renderer.asset_images.contains_key(&after_budget));
    assert!(renderer.asset_image_bytes <= 64 * 1024 * 1024);
}

#[test]
fn duplicate_references_emit_one_request_and_bad_payloads_are_recoverable() {
    let tree = View::VStack(vec![
        crate::view::AssetImageWithFit("shared", 9, 40, 30, crate::view::ImageFit::Cover),
        crate::view::AssetImageWithFit("shared", 9, 80, 60, crate::view::ImageFit::Contain),
    ])
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            Viewport {
                width: 240,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();
    assert_eq!(
        renderer.take_asset_requests(),
        vec![AssetKey::new("shared", 9).unwrap()]
    );

    let bad_raster = AssetData::new(AssetMime::Png, Arc::<[u8]>::from(&b"not png"[..])).unwrap();
    assert!(decode_asset_data(&bad_raster, 40, 30, crate::view::ImageFit::Contain).is_err());
    let bad_svg = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&b"<svg"[..])).unwrap();
    assert!(decode_asset_data(&bad_svg, 40, 30, crate::view::ImageFit::Contain).is_err());
}

#[test]
fn completing_one_asset_reuses_other_asset_leaf_scenes() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="9" fill="#31786f"/></svg>"##;
    let image_data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap();
    let first_key = AssetKey::new("first", 1).unwrap();
    let second_key = AssetKey::new("second", 1).unwrap();
    let mut assets = AssetStore::default();
    assets.insert(first_key.clone(), Ok(image_data.clone()));
    assets.insert(second_key.clone(), Ok(image_data));
    let tree = View::VStack(vec![
        crate::view::AssetImageWithFit("first", 1, 64, 64, crate::view::ImageFit::Contain),
        crate::view::AssetImageWithFit("second", 1, 64, 64, crate::view::ImageFit::Contain),
    ])
    .build()
    .unwrap()
    .tree;
    let first_path = tree.root.children[0].identity.clone();
    let second_path = tree.root.children[1].identity.clone();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 240,
        height: 180,
    };
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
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
                1.0,
                true,
                &assets,
                &context,
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(renderer.asset_decode_in_flight.is_empty());
    assert!(renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));

    let hits_before = renderer.retained_scene_hits;
    renderer.invalidate_asset(&first_key);
    assert!(!renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));
    scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            true,
            &assets,
            &context,
        )
        .unwrap();
    assert!(renderer.retained_scene_hits > hits_before);
    assert!(renderer.node_scene_cache.contains_key(&first_path));
    assert!(renderer.node_scene_cache.contains_key(&second_path));
}

#[test]
fn many_asset_leaves_all_decode_under_four_job_cap() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="9" fill="#31786f"/></svg>"##;
    let image_data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap();
    let mut assets = AssetStore::default();
    let mut leaves = Vec::new();
    for index in 0..10 {
        let name = format!("icon-{index}");
        assets.insert(AssetKey::new(&name, 1).unwrap(), Ok(image_data.clone()));
        leaves.push(crate::view::AssetImageWithFit(
            &name,
            1,
            32,
            32,
            crate::view::ImageFit::Contain,
        ));
    }
    let tree = View::VStack(leaves).build().unwrap().tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 400,
        height: 600,
    };
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &assets,
            &context,
        )
        .unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while renderer.asset_images.len() < 10 && Instant::now() < deadline {
        scene = Scene::new();
        renderer
            .draw_with_assets(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
                true,
                &assets,
                &context,
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        renderer.asset_images.len(),
        10,
        "all visible assets must eventually decode and cache"
    );
}

#[test]
fn custom_font_family_updates_text_attributes_and_clears_cache() {
    let mut renderer = WidgetRenderer::new();
    assert_eq!(renderer.font_family, None);
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name(DEFAULT_UI_FONT_FAMILY)
    );

    // Measuring text populates cache
    let size1 = renderer.measure_text("Hello Ame", 14.0);
    assert!(size1.0 > 0.0 && size1.1 > 0.0);
    assert!(!renderer.text_measurements.is_empty());

    // Setting a custom font updates font_attrs and clears measurement caches
    renderer.set_font_family(Some("CustomFontName"));
    assert_eq!(renderer.font_family.as_deref(), Some("CustomFontName"));
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name("CustomFontName")
    );
    assert!(renderer.text_measurements.is_empty());
    assert!(!renderer.scene_cache_valid);

    // Restoring None restores the platform default
    renderer.set_font_family(None::<String>);
    assert_eq!(renderer.font_family, None);
    assert_eq!(
        renderer.font_attrs().family,
        cosmic_text::Family::Name(DEFAULT_UI_FONT_FAMILY)
    );
}

#[test]
fn clipboard_image_struct_stores_dimensions_and_rgba_bytes() {
    let img = crate::clipboard::ClipboardImage::new(2, 2, vec![255; 16]);
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
    assert_eq!(img.rgba.len(), 16);
}

#[test]
fn shortcut_parsing_and_matching() {
    let sc = crate::event::Shortcut::parse("Ctrl+S").expect("parse shortcut");
    assert_eq!(sc.key, "s");
    assert!(sc.modifiers.control);
    assert!(!sc.modifiers.shift);
    assert!(sc.matches("s", crate::event::KeyModifiers::ctrl()));
    assert!(sc.matches("S", crate::event::KeyModifiers::ctrl()));
    assert!(!sc.matches("a", crate::event::KeyModifiers::ctrl()));
    assert!(!sc.matches("s", crate::event::KeyModifiers::default()));

    let sc_multi = crate::event::Shortcut::parse("Cmd+Shift+P").expect("parse multi");
    assert_eq!(sc_multi.key, "p");
    assert!(sc_multi.modifiers.super_key);
    assert!(sc_multi.modifiers.shift);

    let sc_primary = crate::event::Shortcut::parse("Primary+Z").expect("parse primary");
    assert!(sc_primary.modifiers.is_primary());
}

#[test]
fn modal_overlay_traps_tab_and_shift_tab_focus() {
    use crate::app::Viewport;
    use crate::view::View;

    let viewport = Viewport {
        width: 480,
        height: 320,
    };
    let build_tree = || {
        View::overlay_with_dismissal(
            View::VStack(vec![
                View::Button(crate::view::ButtonView::new("Outside One").action_id("outside_one")),
                View::Button(crate::view::ButtonView::new("Outside Two").action_id("outside_two")),
            ]),
            View::VStack(vec![
                View::Button(crate::view::ButtonView::new("Inside One").action_id("inside_one")),
                View::Button(crate::view::ButtonView::new("Inside Two").action_id("inside_two")),
            ]),
            "close-modal",
        )
        .build()
        .expect("overlay tree builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &build_tree(),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("overlay draws");

    fn identity_for(renderer: &WidgetRenderer, action_id: &str) -> crate::view::NodePath {
        renderer
            .button_bounds
            .iter()
            .find(|bounds| bounds.action_id.as_deref() == Some(action_id))
            .unwrap_or_else(|| panic!("button {action_id} not painted"))
            .identity
            .clone()
    }

    let inside_one = identity_for(&renderer, "inside_one");
    let inside_two = identity_for(&renderer, "inside_two");

    // The overlay painter drops background focus targets at paint time,
    // leaving only the modal's targets; Tab must cycle strictly within them.
    assert_eq!(
        renderer.focus_order.len(),
        2,
        "the overlay painter clears the background focus ring"
    );

    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));
    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_two));
    // Third Tab wraps inside the modal — the background buttons are unreachable.
    renderer.move_focus(false);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));
    // Shift+Tab wraps back inside the modal.
    renderer.move_focus(true);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_two));
    renderer.move_focus(true);
    assert_eq!(renderer.focused_button.as_ref(), Some(&inside_one));

    // With the modal gone, Tab reaches every button again.
    let outside_tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Outside One").action_id("outside_one")),
        View::Button(crate::view::ButtonView::new("Outside Two").action_id("outside_two")),
        View::Button(crate::view::ButtonView::new("Inside One").action_id("inside_one")),
        View::Button(crate::view::ButtonView::new("Inside Two").action_id("inside_two")),
    ])
    .build()
    .expect("outside tree builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &outside_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("plain tree draws");
    renderer.focused_button = None;
    renderer.move_focus(false);
    assert_eq!(
        renderer
            .focused_button
            .as_ref()
            .and_then(|identity| renderer
                .button_bounds
                .iter()
                .find(|bounds| &bounds.identity == identity)
                .map(|bounds| bounds.action_id.clone())),
        Some(Some("outside_one".to_owned())),
        "without a modal, Tab starts from the first button in order"
    );
}

#[test]
fn overlay_modal_foreground_centers_inside_viewport_and_clears_title_bar() {
    let tree = View::overlay_with_dismissal(
        View::Text("Base content".to_owned()),
        View::Text("Modal dialog".to_owned()).frame(Some(200), Some(100)),
        "close-modal",
    )
    .build()
    .expect("overlay tree builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 800,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("overlay draws");

    // Check overlay dismiss bounds
    assert_eq!(renderer.overlay_dismiss_bounds.len(), 1);
    let dismiss = renderer.overlay_dismiss_bounds[0].clone();
    eprintln!(
        "DEBUG dismiss: y={} x={} w={} h={} content_y={} content_x={} content_w={} content_h={}",
        dismiss.y,
        dismiss.x,
        dismiss.width,
        dismiss.height,
        dismiss.content_y,
        dismiss.content_x,
        dismiss.content_width,
        dismiss.content_height
    );
    assert_eq!(dismiss.content_width, 200.0);
    assert_eq!(dismiss.content_height, 100.0);
    // Modal should be horizontally and vertically centered in the client area (height 600 - 28 = 572).
    // Expected center y: 28.0 + (572 - 100) / 2 = 28.0 + 236 = 264.0.
    assert!(
        dismiss.content_y >= 200.0 && dismiss.content_y <= 300.0,
        "modal should be vertically centered, got content_y = {}",
        dismiss.content_y
    );
    // Centered modal must clear macOS title bar (y >= 28.0).
    assert!(
        dismiss.content_y >= 28.0,
        "modal should clear title bar (content_y={})",
        dismiss.content_y
    );

    // Clicking inside the modal dialog does not trigger dismissal
    renderer.begin_overlay_dismiss(
        dismiss.content_x as f64 + 10.0,
        dismiss.content_y as f64 + 10.0,
    );
    assert_eq!(
        renderer.end_overlay_dismiss(
            dismiss.content_x as f64 + 10.0,
            dismiss.content_y as f64 + 10.0
        ),
        None
    );

    // Clicking outside the modal dialog (on the backdrop scrim) triggers dismissal
    renderer.begin_overlay_dismiss(50.0, 50.0);
    assert_eq!(renderer.end_overlay_dismiss(50.0, 50.0), Some(dismiss.id));
}

#[test]
fn positive_material_elevation_records_a_gpu_blurred_shadow() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        elevation: 16.0,
        ..Default::default()
    };
    let mut renderer = WidgetRenderer::new();
    renderer.paint_material_backdrop(&mut scene, &spec, 10.0, 20.0, 120.0, 64.0);

    assert!(
        scene
            .encoding()
            .draw_tags
            .contains(&vello::low_level::vello_encoding::DrawTag::BLUR_RECT),
        "elevation must record a GPU-blurred shadow"
    );
}

#[test]
fn bloom_material_records_a_colored_blurred_glow() {
    let mut scene = Scene::new();
    let spec = crate::view::MaterialSpec {
        kind: crate::view::MaterialKind::Bloom,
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
        1,
        "Bloom must add exactly one blurred glow behind its panel"
    );
}

#[test]
fn selection_machine_tracks_block_selection_drag_timeline() {
    let value = "Line one\nLine two\nLine three";
    let (mut renderer, _id) = focused_area(value, 0, 0);
    renderer.text_field_bounds[0].width = 300.0;
    renderer.text_field_bounds[0].height = 200.0;

    assert!(renderer.machines.selection.origin().is_none());

    // Pointer-down starts Pending with the anchor at the press point.
    assert!(renderer.begin_block_selection(15.0, 15.0));
    assert_eq!(renderer.machines.selection.origin(), Some([15.0, 15.0]));
    assert!(!renderer.machines.selection.is_active());

    // A sub-threshold move keeps the machine Pending.
    renderer.update_block_selection(16.0, 16.0);
    assert!(!renderer.machines.selection.is_active());

    // Crossing the threshold activates and fixes the origin.
    renderer.update_block_selection(80.0, 60.0);
    assert!(renderer.machines.selection.is_active());
    let active = renderer.machines.selection.active_selection().unwrap();
    assert_eq!(active.origin, [15.0, 15.0]);
    assert_eq!(active.direction, 1);

    // Subsequent moves extend the anchor while keeping the origin fixed.
    renderer.update_block_selection(90.0, 70.0);
    let active = renderer.machines.selection.active_selection().unwrap();
    assert_eq!(active.origin, [15.0, 15.0]);
    assert_eq!(active.anchor, [90.0, 70.0]);

    // Pointer release returns the machine to Idle; the rendered block
    // selection ranges survive the release (no visual behaviour change).
    assert!(renderer.end_block_selection(90.0, 70.0));
    assert!(renderer.machines.selection.origin().is_none());
    assert!(
        renderer.text_field_bounds[0]
            .editor
            .get()
            .block_selection
            .is_some()
    );
}
