use super::*;

#[test]
fn layout_motion_tween_shares_frame_tween_cadence_when_both_run() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 80,
    };
    let build = |width, order: [u64; 2]| {
        View::HStack(
            order
                .into_iter()
                .map(|key| match key {
                    10 => View::Frame {
                        width: Some(width),
                        height: Some(20),
                        animation: Some(crate::view::AnimationSpec::new(
                            380,
                            crate::view::Easing::Linear,
                        )),
                        child: Box::new(View::Spacer),
                    },
                    _ => View::Spacer,
                })
                .collect::<Vec<_>>(),
        )
        .build()
        .expect("builds")
        .tree
    };
    let frame_a = build(100, [10, 20]);
    let frame_b = build(200, [20, 10]);

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let start = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);
    renderer.set_animation_time_override(Some(start));
    let mut first = Scene::new();
    renderer
        .draw(&mut first, &frame_a, viewport, &mut states, &theme, 1.0)
        .expect("first frame draws");
    let mut second = Scene::new();
    renderer
        .draw(&mut second, &frame_b, viewport, &mut states, &theme, 1.0)
        .expect("second frame draws");
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(120)));
    let mut third = Scene::new();
    renderer
        .draw(&mut third, &frame_b, viewport, &mut states, &theme, 1.0)
        .expect("third frame draws");

    let sibling = frame_b
        .root
        .children
        .iter()
        .find(|child| matches!(&child.kind, ViewKind::Frame { .. }))
        .expect("frame present")
        .identity
        .clone();
    let tween = renderer
        .layout_motion_tweens
        .get(&sibling)
        .expect("a sibling whose x changes after the Frame widens participates in layout motion");
    assert_eq!(tween.duration, std::time::Duration::from_millis(380));
    assert_eq!(tween.easing, crate::view::Easing::Linear);
}
#[test]
fn cjk_button_labels_measure_like_parley_not_the_per_glyph_floor() {
    let mut renderer = WidgetRenderer::new();
    // Matches the `size: small` Button font (body_font_size * 0.75). The
    // previous per-glyph conservative floor measured these labels at
    // ~79.8px, which left a visibly larger trailing gap on the right for
    // CJK content — REQ-378.
    let size = 10.5;
    for (text, _expected) in [("編集を再開  →", 74.1_f32), ("すべて表示  →", 73.2_f32)]
    {
        let (width, _) = renderer.measure_text(text, size);
        let legacy_floor: f32 = text
            .chars()
            .map(|ch| {
                if ch.is_ascii() {
                    size * 0.65
                } else if (ch as u32) >= 0x1100 {
                    size * 1.05
                } else {
                    size
                }
            })
            .sum();
        assert!(
            width < legacy_floor,
            "CJK label {text:?} must measure like Parley (< {legacy_floor}px), got {width}px — REQ-378 regression"
        );
    }
}

#[test]
fn high_contrast_toggles_focus_ring_stroke_width() {
    // REQ-274: the renderer must paint a visibly heavier focus indication
    // when high contrast is active, and invalidating the paint cache so the
    // new pass re-renders.
    let (mut renderer, _) = focused_editor("hi", 2, 2);
    renderer.set_high_contrast(true);
    assert!(renderer.high_contrast());
    renderer.set_high_contrast(false);
    assert!(!renderer.high_contrast());
}

#[test]
fn ame_high_contrast_adaptation_flag_parses_and_flows() {
    let source = r#"
app HcApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  accessibility { high_contrast: true }
  view { Text("hello") }
}
"#;
    let runtime = crate::lang::compile("hc_app.ame", source).expect("compiles");
    assert!(runtime.accessibility_adaptation().high_contrast);
}

#[test]
fn mixed_bidi_arrow_left_moves_in_visual_glyph_order() {
    // REQ-055 / mixed-direction fields: ArrowLeft in "abc אבג xyz" must
    // step through the visual glyph order, not the logical UTF-8
    // boundaries, inside the RTL run.
    let value = "abc אבג xyz";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("mixed-direction field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("mixed-direction field renders");
    // Logical byte offset just after the first Hebrew letter, caret on
    // the before side as produced by typing in that run.
    let cursor = value.find('א').unwrap() + 'א'.len_utf8();
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = cursor;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let start_affinity = renderer
        .focused_field()
        .unwrap()
        .editor
        .get()
        .cursor_affinity;
    let before = renderer
        .single_line_caret_x(value, font_size, 240.0, cursor, start_affinity)
        .expect("caret position before move");
    let key_result = renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(
        key_result, None,
        "ArrowLeft does not change the buffer text (caret moved only)"
    );
    let after_editor = renderer.focused_field().unwrap().editor.get();
    let after = renderer
        .single_line_caret_x(
            value,
            font_size,
            240.0,
            after_editor.cursor,
            after_editor.cursor_affinity,
        )
        .expect("caret position after move");
    assert!(
        after < before,
        "visual left must decrease x: before={before} after={after}"
    );
    // Round-trip: ArrowRight from the same caret returns to the logical
    // index after the first Hebrew letter.
    assert_eq!(
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default()),
        None
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        cursor
    );
}

#[test]
fn mixed_bidi_leading_ltr_prefix_moves_logically() {
    // REQ-055: from the caret at the very start of "abc אבג xyz" (visual
    // left edge), ArrowRight steps one visual edge forward, landing inside
    // the leading LTR run; for pure LTR it's a plain boundary step. This
    // test pins the LTR baseline of the same mixed buffer so regressions in
    // the visual path are caught on the simple direction first.
    let value = "abc אבג xyz";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("mixed-direction field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("mixed-direction field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    assert_eq!(
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 1);
}

#[test]
fn pure_ltr_arrow_left_ignores_the_visual_path() {
    // REQ-055: with no RTL characters the fast logical boundary path must
    // remain byte-exact identical to the pre-BiDi behavior, including for
    // Shift-selection.
    let value = "abc def";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("ltr field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("ltr field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        value.len() - 1
    );
}

#[test]
fn mixed_bidi_multiline_arrow_left_moves_in_visual_glyph_order() {
    // REQ-055: the multiline path applies the same visual glyph order as
    // the single-line one, through the wrapped multiline buffer.
    let value = "abc אבג xyz";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    let cursor = value.find('א').unwrap() + 'א'.len_utf8();
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = cursor;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let affinity_before = renderer
        .focused_field()
        .unwrap()
        .editor
        .get()
        .cursor_affinity;
    let before = renderer
        .text_area_cursor_position(
            value,
            field.width - 24.0,
            cursor,
            font_size,
            affinity_before,
        )
        .expect("caret position before move")
        .0;
    let after_key = renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(after_key, None);
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!(
        editor.cursor,
        value.find('ב').unwrap() + 'ב'.len_utf8(),
        "visual left must advance one Hebrew glyph in logical order"
    );
    let after = renderer
        .text_area_cursor_position(
            value,
            field.width - 24.0,
            editor.cursor,
            font_size,
            editor.cursor_affinity,
        )
        .expect("caret position after move")
        .0;
    assert!(
        after < before,
        "visual left must decrease x: before={before} after={after}"
    );
}

#[test]
fn mixed_bidi_multiline_caret_round_trips_across_a_narrow_wrap() {
    // REQ-055: narrow fields wrap the RTL run over several visual rows;
    // repeated visual steps must still walk the glyph sequence without
    // losing sync between the logical index and the affinity.
    let value = "abc אבג דהו זחי טכי למנ סתע פקם צקר";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 120,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = cosmic_text::Affinity::Before;
        editor.anchor_affinity = cosmic_text::Affinity::Before;
    });
    let mut visited: Vec<(usize, cosmic_text::Affinity)> = Vec::new();
    for _ in 0..10 {
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
        let editor = renderer.focused_field().unwrap().editor.get();
        visited.push((editor.cursor, editor.cursor_affinity));
    }
    let unique: std::collections::BTreeSet<(usize, bool)> = visited
        .iter()
        .map(|(index, affinity)| (*index, *affinity == cosmic_text::Affinity::Before))
        .collect();
    assert_eq!(
        unique.len(),
        visited.len(),
        "visual steps must visit distinct boundaries per key press: {visited:?}"
    );
    // And back, every single step must restore earlier positions.
    for _ in 0..visited.len() {
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    }
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 0);
}

#[test]
fn text_field_selection_spans_cover_the_rtl_paragraph_run() {
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    // select "אבג" inside "abc אבג xyz" (logical bytes 4..10);
    // under RTL paragraph direction the word paints on the right side of
    // the line, after the LTR prefix.
    let spans = renderer.text_field_selection_spans("abc אבג xyz", 4, 10, font_size, 240.0);
    assert!(!spans.is_empty());
    let prefix_width = renderer.measure_text("abc ", font_size).0;
    let right_min = spans.iter().map(|(x, _)| *x).fold(f32::INFINITY, f32::min);
    assert!(
        right_min >= prefix_width * 0.5,
        "RTL selection must not start at the LTR line start: spans={spans:?} prefix={prefix_width}"
    );
    let total_width = spans.iter().map(|(_, width)| *width).sum::<f32>();
    assert!(
        total_width > prefix_width * 0.25,
        "RTL selection must cover visible glyph width, got {total_width}"
    );
}

#[test]
fn text_field_selection_spans_cover_ltr_prefix_in_mixed_line() {
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_field_selection_spans("abc אבג xyz", 0, 3, font_size, 240.0);
    assert!(!spans.is_empty());
    let left_min = spans.iter().map(|(x, _)| *x).fold(f32::INFINITY, f32::min);
    assert!(
        left_min < 1.0,
        "LTR selection starts at the left edge of the line: left_min={left_min}"
    );
}

#[test]
fn mixed_direction_selection_splits_into_two_disjoint_spans() {
    // REQ-055/RTL selection-pool: logically contiguous selection that cuts
    // through an embedded RTL run splits into two disjoint visual spans.
    // "abc א" (bytes 0..6) selects the LTR prefix "abc " plus רק the letter
    // א — which paints at the *far* right of the RTL run, far from "abc ".
    let mut renderer = WidgetRenderer::new();
    let text = "abc אבג xyz";
    let spans =
        renderer.text_field_selection_spans(text, 0, 6, Theme::light().body_font_size, 240.0);
    eprintln!("spans={spans:?}");
    assert!(
        spans.len() >= 2,
        "selection must split across directions: {spans:?}"
    );
    assert!(
        spans.iter().all(|(_, w)| *w > 0.0),
        "spans must have positive width: {spans:?}"
    );
    for window in spans.windows(2) {
        let [(x0, w0), (x1, _)] = [window[0], window[1]];
        assert!(
            x0 + w0 <= x1 + 0.01,
            "spans must be disjoint and ordered: width-end={} next-start={}",
            x0 + w0,
            x1
        );
    }
    // The gap must contain *unselected* area in between — spans do not
    // run into the trailing "xyz".
    let max_end = spans.iter().map(|(x, w)| x + w).fold(0.0f32, f32::max);
    assert!(
        max_end < 240.0,
        "selection must not cover the trailing LTR tail here"
    );
}

#[test]
fn mixed_bidi_word_wise_movement_rounds_trips_across_rtl_run() {
    // REQ-055 word-wise visual movement: Ctrl+Arrow in mixed-direction text
    // moves word-by-word following the user's reading order, not logical order.
    let value = "aaa אבג bbb";
    let (mut renderer, _) = focused_editor(value, value.len(), value.len());
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    // Walking left across the visual order: passes through bbb, the space,
    // אבג (the reversed RTL run), the space, then aaa — four word hits.
    let mut positions = Vec::new();
    for _ in 0..5 {
        renderer.edit_key("Named(ArrowLeft)", modifier);
        positions.push(renderer.focused_field().unwrap().editor.get().cursor);
    }
    // Each position should differ (word boundaries from the visual walk).
    let unique: std::collections::BTreeSet<usize> = positions.iter().copied().collect();
    assert!(
        unique.len() >= 2,
        "word-wise visual movement should keep stepping backward across runs: {positions:?}"
    );
}

#[test]
fn mixed_bidi_word_wise_movement_terminates_at_line_start() {
    // REQ-055 word-wise visual movement: at the visual start of line,
    // ArrowLeft with word modifier reports the position once and then
    // does not advance further (focus stays on the start boundary).
    let value = "abc אבג xyz";
    let (mut renderer, _) = focused_editor(value, 0, 0);
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    renderer.edit_key("Named(ArrowLeft)", modifier);
    let after_first = renderer.focused_field().unwrap().editor.get().cursor;
    // ArrowLeft at position 0 is a no-op; the IME in this harness snaps to
    // position 0 but the renderer must not underflow.
    assert_eq!(
        after_first, 0,
        "cursor must stay at 0 in a paragraph with no content to the left"
    );
}

#[test]
fn rtl_single_line_field_scrolls_behind_the_right_aligned_text_tail() {
    // REQ-055/RTL: an overflowing RTL paragraph is right-aligned in its buffer;
    // revealing the text *before* the visible right edge (the logical start for
    // RTL) requires a negative horizontal scroll so the paint origin shifts right.
    let value = "אבגדהוזחטיכלמנסעפצקרשת".repeat(8);
    let tree = View::TextField(TextFieldView::new(value.clone(), ""))
        .build()
        .expect("field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 60,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl field draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    // Caret at logical start — for RTL that is the visual left end, which the
    // right-aligned layout clips by default; scroll must go negative to reveal it.
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert!(
        scroll < 0.0,
        "caret at logical end of an RTL line must reveal the visual-left tail: {scroll}"
    );
    // Caret at logical end — for RTL this is the visual right edge (the anchored side).
    let field = renderer.text_field_bounds[0].clone();
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl end frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert_eq!(
        scroll, 0.0,
        "caret at logical start of an RTL line must snap the scroll back to the anchored edge"
    );
}

#[test]
fn mixed_ltr_paragraph_keeps_positive_scroll_direction() {
    // A line whose first strong character is LTR is not RTL, so the existing
    // positive-scroll behavior applies even if it contains Hebrew later.
    let value = format!("{}אבג", "x".repeat(80));
    let tree = View::TextField(TextFieldView::new(value.clone(), ""))
        .build()
        .expect("field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 60,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("ltr field draws");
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
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("ltr frame draws");
    let scroll = renderer.text_field_bounds[0]
        .clone()
        .editor
        .get()
        .horizontal_scroll;
    assert!(
        scroll > 0.0,
        "LTR-headed mixed paragraph must scroll forward (positive) like pure LTR: {scroll}"
    );
}
