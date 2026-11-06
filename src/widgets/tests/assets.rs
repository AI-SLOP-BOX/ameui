use super::*;

#[test]
fn selectable_text_stays_out_of_retained_scene_cache() {
    let selectable = View::SelectableText("Copyable label".to_owned())
        .build()
        .expect("selectable text tree builds")
        .tree;
    let static_text = View::Text("Static label".to_owned())
        .build()
        .expect("static text tree builds")
        .tree;
    let virtual_ranges = HashMap::new();

    let selectable_paths = collect_cacheable_scene_paths(&selectable.root, &virtual_ranges);
    let static_paths = collect_cacheable_scene_paths(&static_text.root, &virtual_ranges);

    // Cached pixels do not rebuild the selection bounds or focus metadata, so
    // selectable text must be repainted even though its visible text is static.
    assert!(
        !selectable_paths.contains(&selectable.root.identity),
        "SelectableText must stay out of retained scene cache"
    );
    assert!(
        static_paths.contains(&static_text.root.identity),
        "plain static Text should remain cacheable"
    );
}

#[test]
fn text_measurement_uses_shaped_width_for_proportional_ascii_glyphs() {
    let mut renderer = WidgetRenderer::new();
    let narrow = renderer.measure_text("iiiiiiiiii", 18.0).0;
    let wide = renderer.measure_text("WWWWWWWWWW", 18.0).0;
    assert!(
        narrow < wide,
        "proportional glyph metrics must distinguish narrow and wide text: narrow={narrow}, wide={wide}"
    );
}

#[test]
fn clipped_text_buffers_use_end_ellipsis_for_the_visible_height() {
    let tree = View::Text("Workspace Console".to_owned())
        .frame(Some(82), Some(20))
        .build()
        .expect("text tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 240,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("clipped text draws");

    let buffer = renderer
        .text_buffers
        .iter()
        .find(|((text, _), _)| text.contains("Workspace Console"))
        .map(|(_, buffer)| buffer)
        .expect("text buffer is cached");
    assert!(matches!(
        buffer.ellipsize(),
        cosmic_text::Ellipsize::End(cosmic_text::EllipsizeHeightLimit::Height(height))
            if (height - 20.0).abs() < f32::EPSILON
    ));
}

#[test]
fn ime_caret_geometry_follows_a_transformed_text_input() {
    let tree = View::TextField(crate::view::TextFieldView::new("Draft", ""))
        .frame(Some(240), Some(44))
        .build()
        .expect("text field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text field draws");
    let field = renderer
        .text_field_bounds
        .first()
        .expect("text field bounds are recorded");
    field.editor.update(|state| state.cursor = "Draft".len());
    renderer.focused_text_field = Some(tree.root.children[0].identity.clone());
    let before = renderer
        .ime_cursor_geometry()
        .expect("focused text field has IME geometry");

    renderer.text_field_bounds[0].ime_transform = Affine::translate((18.0, 27.0));
    let after = renderer
        .ime_cursor_geometry()
        .expect("transformed focused field keeps IME geometry");

    assert!((after.0 - before.0 - 18.0).abs() < 0.01);
    assert!((after.1 - before.1 - 27.0).abs() < 0.01);
    assert!((after.2 - before.2).abs() < 0.01);
}

#[test]
fn inactive_markdown_buffers_are_removed_when_the_view_tree_changes() {
    let viewport = crate::app::Viewport {
        width: 360,
        height: 180,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let theme = Theme::dark();
    let markdown = View::monospace_text("obsolete code span")
        .build()
        .expect("markdown tree builds")
        .tree;

    renderer
        .draw(
            &mut Scene::new(),
            &markdown,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("markdown tree draws");
    assert!(
        renderer
            .text_buffers
            .keys()
            .any(|(text, _)| text.starts_with("markdown:"))
    );

    let plain = View::Text("current content".to_owned())
        .build()
        .expect("replacement tree builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &plain,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("replacement tree draws");

    assert!(
        renderer
            .text_buffers
            .keys()
            .all(|(text, _)| !text.starts_with("markdown:"))
    );
}

#[test]
fn markdown_link_bounds_are_hit_testable_and_use_pointer_cursor() {
    let tree = View::Markdown(vec![
        crate::view::TextSpan {
            text: "Read ".to_owned(),
            style: crate::view::TextSpanStyle::Plain,
            target: None,
            letter_spacing: None,
            font_family: None,
            font_scale_per_mille: None,
        },
        crate::view::TextSpan {
            text: "the guide".to_owned(),
            style: crate::view::TextSpanStyle::Link,
            target: Some("https://example.com/guide".to_owned()),
            letter_spacing: None,
            font_family: None,
            font_scale_per_mille: None,
        },
    ])
    .build()
    .expect("Markdown tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("Markdown tree draws");

    let link = renderer
        .markdown_link_bounds
        .first()
        .expect("the rendered link contributes a hit region");
    let point = (
        f64::from(link.x + link.width / 2.0),
        f64::from(link.y + link.height / 2.0),
    );
    let (id, target) = renderer
        .markdown_link_at(point.0, point.1)
        .expect("point inside the link resolves its target");
    assert_eq!(id, link.id);
    assert_eq!(target, "https://example.com/guide");
    assert_eq!(
        renderer.cursor_icon_at(point.0, point.1),
        winit::window::CursorIcon::Pointer
    );
    assert!(renderer.markdown_link_at(-10.0, -10.0).is_none());
}

#[test]
fn text_measurement_cache_distinguishes_fractional_font_sizes() {
    let mut renderer = WidgetRenderer::new();
    let smaller = renderer.measure_text("Ame", 14.1);
    let larger = renderer.measure_text("Ame", 14.4);
    assert!(
        larger.0 > smaller.0,
        "widths should follow the requested font sizes: {smaller:?} vs {larger:?}"
    );
    assert!(
        larger.1 > smaller.1,
        "heights should follow the requested font sizes: {smaller:?} vs {larger:?}"
    );
    assert_eq!(renderer.text_measurements.len(), 2);
}

#[test]
fn text_input_uses_the_theme_input_size_for_layout_and_editing() {
    let tree = View::TextField(crate::view::TextFieldView::new("Draft", "Project name"))
        .build()
        .expect("text input tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 360,
        height: 180,
    };

    let mut compact_theme = Theme::light();
    compact_theme.typography.input_size = 12;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &compact_theme,
            1.0,
        )
        .expect("compact themed input draws");
    assert!(
        renderer.text_buffers.keys().any(|(text, size)| {
            text == "Draft" && *size == compact_theme.typography.input_size
        })
    );
    let field = renderer
        .text_field_bounds
        .first()
        .expect("text field interaction bounds exist");
    field.editor.update(|state| state.cursor = "Draft".len());
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let compact_ime = renderer
        .ime_cursor_geometry()
        .expect("IME geometry exists for the focused field");

    let mut large_theme = Theme::light();
    large_theme.typography.input_size = 40;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &large_theme,
            1.0,
        )
        .expect("large themed input draws");
    assert!(
        renderer
            .text_buffers
            .keys()
            .any(|(text, size)| { text == "Draft" && *size == large_theme.typography.input_size })
    );
    let large_ime = renderer
        .ime_cursor_geometry()
        .expect("IME geometry updates with the input typography token");
    assert!(large_ime.0 > compact_ime.0);
    assert!(large_ime.2 > compact_ime.2);
    assert!(
        renderer
            .layout_nodes
            .get(&tree.root.id)
            .and_then(|node| renderer.layout_tree.layout(*node).ok())
            .is_some_and(|layout| layout.size.height >= 78.0)
    );
}

#[test]
fn text_baseline_cache_evicts_least_recently_used_entry() {
    let mut renderer = WidgetRenderer::new();
    for index in 0..1024 {
        renderer.cache_text_baseline((format!("label-{index}"), 16), index as f32);
    }
    renderer.touch_text_baseline("label-0", 16);
    renderer.cache_text_baseline(("label-new".to_owned(), 16), 0.0);

    assert!(
        renderer
            .text_baselines
            .get("label-0")
            .unwrap()
            .contains_key(&16)
    );
    assert!(!renderer.text_baselines.contains_key("label-1"));
    let entry_count = renderer
        .text_baselines
        .values()
        .map(HashMap::len)
        .sum::<usize>();
    assert_eq!(entry_count, 1024);
    assert_eq!(renderer.text_baseline_entry_count, entry_count);
    assert_eq!(
        renderer.text_baseline_cache_bytes,
        renderer
            .text_baselines
            .iter()
            .map(|(text, font_sizes)| font_sizes.len() * text_baseline_entry_bytes(text))
            .sum::<usize>()
    );
}

#[test]
fn text_baseline_cache_enforces_byte_budget_under_churn() {
    let mut renderer = WidgetRenderer::new();
    for index in 0..500 {
        renderer.cache_text_baseline((format!("{}-{index}", "x".repeat(4096)), 16), 12.0);
    }

    let retained_bytes = renderer
        .text_baselines
        .iter()
        .map(|(text, font_sizes)| font_sizes.len() * text_baseline_entry_bytes(text))
        .sum::<usize>();
    assert!(retained_bytes <= TEXT_BASELINE_CACHE_BYTE_BUDGET);
    assert!(
        renderer
            .text_baselines
            .values()
            .map(HashMap::len)
            .sum::<usize>()
            < 500
    );
    let recency_entry_count = renderer
        .text_baseline_recency
        .values()
        .map(HashMap::len)
        .sum::<usize>();
    assert_eq!(
        renderer
            .text_baselines
            .values()
            .map(HashMap::len)
            .sum::<usize>(),
        recency_entry_count
    );
    assert_eq!(renderer.text_baseline_entry_count, recency_entry_count);
    assert!(
        renderer
            .text_baseline_recency
            .iter()
            .all(|(text, font_sizes)| {
                renderer.text_baselines.get(text).is_some_and(|cached| {
                    font_sizes
                        .keys()
                        .all(|font_size| cached.contains_key(font_size))
                })
            })
    );
    assert_eq!(renderer.text_baseline_cache_bytes, retained_bytes);
}

#[test]
fn text_baseline_cache_keeps_font_sizes_independent_for_borrowed_text() {
    let mut renderer = WidgetRenderer::new();
    renderer.cache_text_baseline(("same label".to_owned(), 14), 10.0);
    renderer.cache_text_baseline(("same label".to_owned(), 22), 16.0);

    assert_eq!(
        renderer.text_baselines.get("same label").unwrap().get(&14),
        Some(&10.0)
    );
    assert_eq!(
        renderer.text_baselines.get("same label").unwrap().get(&22),
        Some(&16.0)
    );
    assert_eq!(
        renderer
            .text_baseline_recency
            .get("same label")
            .unwrap()
            .len(),
        2
    );
    renderer.touch_text_baseline("same label", 14);
}

#[test]
fn text_baseline_cache_skips_oversized_keys() {
    let mut renderer = WidgetRenderer::new();
    let oversized = "x".repeat(TEXT_BASELINE_CACHE_MAX_KEY_TEXT_BYTES + 1);
    renderer.cache_text_baseline((oversized, 16), 12.0);

    assert!(renderer.text_baselines.is_empty());
    assert!(renderer.text_baseline_recency.is_empty());
    assert_eq!(renderer.text_baseline_entry_count, 0);
    assert_eq!(renderer.text_baseline_cache_bytes, 0);
}

#[test]
fn changing_font_or_writing_direction_clears_text_cache_recency() {
    let mut renderer = WidgetRenderer::new();
    renderer
        .text_buffer_recency
        .insert(("stale font text".to_owned(), 16), 1);
    renderer.text_image_recency.insert(
        TextImageKey {
            text: "stale font image".to_owned(),
            font_size: 16,
            width: 64,
            height: 24,
            color: [255, 255, 255, 255],
            wrap: 0,
            alignment: 0,
            scroll_line: 0,
            scroll_vertical: 0,
            scroll_horizontal: 0,
        },
        1,
    );

    renderer.set_font_family(Some("AmeTestFont"));

    assert!(renderer.text_buffer_recency.is_empty());
    assert!(renderer.text_image_recency.is_empty());

    renderer
        .text_buffer_recency
        .insert(("stale direction text".to_owned(), 16), 2);
    renderer.text_image_recency.insert(
        TextImageKey {
            text: "stale direction image".to_owned(),
            font_size: 16,
            width: 64,
            height: 24,
            color: [255, 255, 255, 255],
            wrap: 0,
            alignment: 0,
            scroll_line: 0,
            scroll_vertical: 0,
            scroll_horizontal: 0,
        },
        2,
    );

    renderer.set_layout_direction(crate::app::LayoutDirection::RightToLeft);

    assert!(renderer.text_buffer_recency.is_empty());
    assert!(renderer.text_image_recency.is_empty());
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
fn assets_beyond_decode_concurrency_limit_are_eventually_scheduled() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="9" fill="#31786f"/></svg>"##;
    let data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap();
    let keys = (0..7)
        .map(|index| AssetKey::new(format!("queued-{index}"), 1).unwrap())
        .collect::<Vec<_>>();
    let mut assets = AssetStore::default();
    for key in &keys {
        assets.insert(key.clone(), Ok(data.clone()));
    }
    let tree = View::VStack(
        keys.iter()
            .map(|key| {
                crate::view::AssetImageWithFit(
                    key.id.clone(),
                    1,
                    64,
                    64,
                    crate::view::ImageFit::Contain,
                )
            })
            .collect(),
    )
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = Viewport {
        width: 240,
        height: 560,
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        scene.reset();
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
        if keys
            .iter()
            .all(|key| renderer.asset_render_status(key) == AssetRenderStatus::Ready)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "asset decodes did not drain: {:?}",
            keys.iter()
                .map(|key| (key.id.as_str(), renderer.asset_render_status(key)))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(renderer.asset_images.len(), keys.len());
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
fn text_measurement_cache_stays_within_its_byte_budget_under_unique_text_churn() {
    const CACHE_BUDGET: usize = 8 * 1024 * 1024;
    let mut renderer = WidgetRenderer::new();
    for index in 0..600 {
        let text = format!("row-{index}-{}", "x".repeat(16_000));
        renderer.cache_text_measurement((text, 14, 0), (100.0, 20.0));
        assert!(renderer.text_measurement_cache_bytes <= CACHE_BUDGET);
    }

    assert!(renderer.text_measurements.len() < 600);
    assert_eq!(
        renderer.text_measurement_order.len(),
        renderer.text_measurements.len()
    );
    let newest = format!("row-599-{}", "x".repeat(16_000));
    assert!(renderer.text_measurements.contains_key(&(newest, 14, 0)));
}

#[test]
fn text_measurement_cache_looks_up_borrowed_text_and_reuses_the_existing_key() {
    let mut renderer = WidgetRenderer::new();
    let font_size = 14.0_f32.to_bits();
    renderer.cache_text_measurement(
        ("frequently used label".to_owned(), font_size, 0),
        (140.0, 20.0),
    );

    assert_eq!(
        renderer
            .text_measurements
            .get("frequently used label", font_size, 0),
        Some(&(140.0, 20.0))
    );
    renderer.cache_text_measurement(
        ("frequently used label".to_owned(), font_size, 0),
        (141.0, 20.0),
    );
    assert_eq!(renderer.text_measurements.len(), 1);
    assert_eq!(renderer.text_measurement_order.len(), 1);
    assert_eq!(
        renderer
            .text_measurements
            .get("frequently used label", font_size, 0),
        Some(&(141.0, 20.0))
    );
}

#[test]
fn text_measurement_cache_budget_counts_one_shared_text_allocation() {
    let text = "a repeated label";
    assert_eq!(
        text_measurement_entry_bytes_for_len(text.len()),
        text.len()
            + std::mem::size_of::<(Arc<str>, (f32, f32))>()
            + std::mem::size_of::<(Arc<str>, u32, u32)>()
    );
}

#[test]
fn renderer_rejects_empty_or_invalid_embedded_font_data() {
    let mut renderer = WidgetRenderer::new();
    assert!(renderer.load_font_data(&[]).unwrap_err().contains("empty"));
    assert!(
        renderer
            .load_font_data(b"not a font")
            .unwrap_err()
            .contains("no readable font faces")
    );
    let loaded = renderer
        .load_font_data(include_bytes!(
            "../../../tests/fixtures/fonts/FiraMono-Medium.ttf"
        ))
        .expect("embedded Open Font License face registers");
    assert_eq!(loaded, 1);
    assert!(renderer.font_system.db().faces().any(|face| {
        face.families
            .iter()
            .any(|(family, _)| family == "Fira Mono")
    }));
}

#[test]
fn clipboard_image_struct_stores_dimensions_and_rgba_bytes() {
    let img = crate::clipboard::ClipboardImage::new(2, 2, vec![255; 16]);
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
    assert_eq!(img.rgba.len(), 16);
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
        id: None,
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

#[test]
fn asset_decode_backlog_is_bounded_and_deferred_assets_are_eventually_scheduled() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="9" fill="#31786f"/></svg>"##;
    let data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..])).unwrap();
    let direct_decode = decode_asset_data(&data, 48, 48, crate::view::ImageFit::Contain);
    assert!(
        direct_decode.is_ok(),
        "direct SVG decode failed: {direct_decode:?}"
    );
    let keys = (0..MAX_PENDING_ASSET_DECODES + 12)
        .map(|index| AssetKey::new(format!("bounded-queue-{index}"), 1).unwrap())
        .collect::<Vec<_>>();
    let mut assets = AssetStore::default();
    for key in &keys {
        assets.insert(key.clone(), Ok(data.clone()));
    }
    let tree = View::VStack(
        keys.iter()
            .map(|key| {
                crate::view::AssetImageWithFit(
                    key.id.clone(),
                    1,
                    48,
                    48,
                    crate::view::ImageFit::Contain,
                )
            })
            .collect(),
    )
    .build()
    .unwrap()
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = Viewport {
        width: 320,
        height: 6_000,
    };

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
    assert!(renderer.pending_asset_decodes.len() <= MAX_PENDING_ASSET_DECODES);
    assert!(renderer.queued_asset_decodes.len() <= MAX_PENDING_ASSET_DECODES);

    let mut observed_ready = HashSet::new();
    let record_ready = |renderer: &WidgetRenderer, observed: &mut HashSet<AssetKey>| {
        observed.extend(
            keys.iter()
                .filter(|key| renderer.asset_render_status(key) == AssetRenderStatus::Ready)
                .cloned(),
        );
    };
    record_ready(&renderer, &mut observed_ready);
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while observed_ready.len() < keys.len() {
        assert!(
            Instant::now() < deadline,
            "deferred asset decodes stalled: completed={}, in_flight={}, queued={}, pending={}",
            observed_ready.len(),
            renderer.asset_decode_in_flight.len(),
            renderer.queued_asset_decodes.len(),
            renderer.pending_asset_decodes.len(),
        );
        scene.reset();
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
        assert!(renderer.pending_asset_decodes.len() <= MAX_PENDING_ASSET_DECODES);
        record_ready(&renderer, &mut observed_ready);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(renderer.asset_images.len() <= 24);
}

#[test]
fn pending_asset_decode_queue_obeys_count_and_byte_budgets() {
    let data = AssetData::new(
        AssetMime::Png,
        Arc::<[u8]>::from(vec![0; crate::asset::MAX_ASSET_BYTES]),
    )
    .unwrap();
    let mut renderer = WidgetRenderer::new();
    for index in 0..MAX_PENDING_ASSET_DECODE_BYTES / data.bytes.len() {
        let key = AssetRenderKey {
            asset: AssetKey::new(format!("large-queued-{index}"), 1).unwrap(),
            width: 32,
            height: 32,
            fit: crate::view::ImageFit::Contain,
        };
        assert!(renderer.enqueue_pending_asset_decode(key, data.clone()));
    }
    assert_eq!(
        renderer.pending_asset_decode_bytes,
        MAX_PENDING_ASSET_DECODE_BYTES
    );
    assert_eq!(renderer.pending_asset_decodes.len(), 8);

    let over_budget = AssetRenderKey {
        asset: AssetKey::new("large-queued-over-budget", 1).unwrap(),
        width: 32,
        height: 32,
        fit: crate::view::ImageFit::Contain,
    };
    assert!(!renderer.enqueue_pending_asset_decode(over_budget, data));
    assert!(renderer.pending_asset_decode_bytes <= MAX_PENDING_ASSET_DECODE_BYTES);
}
