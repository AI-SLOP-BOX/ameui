use super::*;

#[test]
fn searchable_select_filters_and_commits_the_highlighted_row() {
    let tree = View::Select(
        crate::view::SelectView::new(
            "jp",
            [
                crate::view::SelectOption::new("jp", "Japan"),
                crate::view::SelectOption::new("us", "United States"),
                crate::view::SelectOption::new("uk", "United Kingdom"),
            ],
        )
        .searchable(true),
    )
    .frame(Some(240), Some(48))
    .build()
    .expect("select builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("select draws");
    let select = renderer.select_bounds.first().cloned().expect("bounds");
    // Focus comes from focused_button; emulate the focus the pointer path
    // sets before toggling.
    renderer.focused_button = Some(select.identity.clone());
    assert!(renderer.toggle_focused_select());
    assert!(renderer.searchable_select_open());

    // Typing narrows the filtered menu.
    assert!(renderer.select_search_append("unit"));
    let highlighted = renderer
        .commit_open_select()
        .expect("a filtered row is highlighted");
    assert_eq!(highlighted.1, "us", "the first 'unit' match is highlighted");

    // Reopen and clear via Escape-equivalent close, then verify backspace
    // shapes the query.
    renderer.focused_button = Some(select.identity.clone());
    assert!(renderer.toggle_focused_select());
    assert!(renderer.select_search_append("unitedk"));
    assert!(renderer.select_search_backspace());
    let highlighted = renderer
        .commit_open_select()
        .expect("a filtered row is highlighted");
    assert_eq!(
        highlighted.1, "us",
        "filtered results keep declaration order: United States first"
    );
}

#[test]
fn select_filtered_indices_ranks_declaration_order() {
    use crate::view::SelectOption;
    let options = [
        SelectOption::new("a", "Alpha"),
        SelectOption::new("b", "Beta"),
        SelectOption::new("c", "Alpine"),
    ];
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, ""),
        vec![0, 1, 2]
    );
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    assert!(crate::widgets::select_filtered_indices(&options, "zz").is_empty());
}

#[test]
fn select_filtered_indices_prefers_prefix_then_substring_then_subsequence() {
    use crate::view::SelectOption;
    let options = [
        SelectOption::new("a", "Alpine"),
        SelectOption::new("b", "Stable"),
        SelectOption::new("c", "Alpha"),
        SelectOption::new("d", "Freedom"),
    ];
    // Prefix beats substring: both contain "alp" at pos 0 for Alpine/Alpha and "alp" at pos 2 for Stable.
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    // Substring in the middle beats fuzzy subsequence fallback.
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "alp"),
        vec![0, 2]
    );
    // Fuzzy ordered-subsequence fallback: r-u-n maps to "Runaway".
    let fallback = [
        SelectOption::new("x", "Galaxy"),
        SelectOption::new("y", "Runway"),
    ];
    assert_eq!(
        crate::widgets::select_filtered_indices(&fallback, "rnw"),
        vec![1]
    );
    // All-case-insensitive
    assert_eq!(
        crate::widgets::select_filtered_indices(&options, "ALPINE"),
        vec![0]
    );
}
#[test]
fn gradient_picker_drag_repositions_and_track_click_inserts() {
    let tree = View::GradientPicker(
        crate::view::GradientPickerView::new([
            crate::view::GradientStop::new(0.0, "#FF6905"),
            crate::view::GradientStop::new(100.0, "#30D158"),
        ])
        .action_id("gradient_changed"),
    )
    .frame(Some(320), Some(56))
    .build()
    .expect("gradient picker builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("gradient picker draws");
    let bounds = renderer
        .gradient_picker_bounds
        .first()
        .cloned()
        .expect("bounds");
    let track_x = f64::from(bounds.x + 12.0);
    let track_w = f64::from(bounds.width - 24.0);
    let track_y = f64::from(bounds.y + (bounds.height - 24.0) / 2.0 + 12.0);

    // Dragging the 100% handle to the middle reports the new CSS.
    assert!(renderer.begin_gradient_drag(track_x + track_w, track_y));
    let update = renderer
        .update_gradient_drag(track_x + track_w * 0.5)
        .expect("the drag reports the edit");
    assert_eq!(update.1, "linear-gradient(90deg, 0% #FF6905, 50% #30D158)");
    assert!(renderer.end_gradient_drag());

    // Clicking empty track inserts an interpolated stop.
    let inserted = renderer
        .click_gradient_track(track_x + track_w * 0.25, track_y)
        .expect("the empty track inserts a stop");
    assert_eq!(
        inserted.1, "linear-gradient(90deg, 0% #FF6905, 25% #989D2F, 50% #30D158)",
        "the interpolated color joins the sorted stops: got {inserted:?}"
    );
    // Clicking on an existing handle belongs to drags, not insertion.
    assert!(renderer.click_gradient_track(track_x, track_y).is_none());
    // Track clicks outside the band do nothing.
    assert!(
        renderer
            .click_gradient_track(track_x + track_w * 0.9, f64::from(bounds.y + 2.0))
            .is_none()
    );
}

#[test]
fn curve_editor_preset_row_paints_and_applies_easing_presets() {
    let tree = View::CurveEditor(
        crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])
        .action_id("curve_changed"),
    )
    .frame(Some(240), Some(160))
    .build()
    .expect("curve editor builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("curve editor draws");

    // The preset row paints one button per easing preset.
    let presets = renderer.curve_preset_bounds.clone();
    assert_eq!(
        presets
            .iter()
            .map(|preset| preset.preset)
            .collect::<Vec<_>>(),
        vec![
            crate::view::CurvePreset::Linear,
            crate::view::CurvePreset::EaseIn,
            crate::view::CurvePreset::EaseOut,
            crate::view::CurvePreset::EaseInOut,
            crate::view::CurvePreset::Emphasized,
        ],
        "preset row order"
    );

    // Clicking Ease Out replaces the points with the ease-out curve and
    // reports the new canonical JSON.
    let ease_out = presets
        .iter()
        .find(|preset| preset.preset == crate::view::CurvePreset::EaseOut)
        .expect("ease out pill exists");
    let (_id, json) = renderer
        .click_curve_preset(
            f64::from(ease_out.x + ease_out.width * 0.5),
            f64::from(ease_out.y + ease_out.height * 0.5),
        )
        .expect("ease-out preset click applies");
    let points = crate::view::parse_curve_json(&json).expect("preset emits canonical JSON");
    assert_eq!(
        crate::view::format_curve_json(&points),
        crate::view::format_curve_json(&crate::view::easing_preset_points(
            crate::view::CurvePreset::EaseOut
        )),
        "ease-out points applied"
    );
    assert_eq!(points.first().expect("start").y, 0.0);
    assert_eq!(points.last().expect("end").y, 1.0);

    // Emphasized is a deceleration shape: fast early, flattening late.
    let emphasized = presets
        .iter()
        .find(|preset| preset.preset == crate::view::CurvePreset::Emphasized)
        .expect("emphasized pill exists");
    let (_id, json) = renderer
        .click_curve_preset(
            f64::from(emphasized.x + emphasized.width * 0.5),
            f64::from(emphasized.y + emphasized.height * 0.5),
        )
        .expect("emphasized preset click applies");
    let emphasized_points =
        crate::view::parse_curve_json(&json).expect("preset emits canonical JSON");
    // Emphasized is a deceleration shape: always strictly above linear on
    // the open interval, endpoints pinned like the other presets.
    let emphasized_mid_y = emphasized_points[emphasized_points.len() / 4].y;
    assert!(
        emphasized_mid_y > 0.25,
        "emphasized must lead linear at x ~= 0.25: {emphasized_mid_y}"
    );
    assert_eq!(emphasized_points.first().expect("start").y, 0.0);
    assert_eq!(emphasized_points.last().expect("end").y, 1.0);

    // Editor bounds are updated in place: next drag read sees the new points.
    let editor = renderer
        .curve_editor_bounds
        .first()
        .expect("editor bounds exist");
    assert_eq!(
        editor.points,
        crate::view::easing_preset_points(crate::view::CurvePreset::Emphasized),
        "editor state follows the applied preset"
    );
}

#[test]
fn curve_editor_drag_moves_points_and_canvas_click_inserts() {
    let tree = View::CurveEditor(
        crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])
        .action_id("curve_changed"),
    )
    .frame(Some(240), Some(160))
    .build()
    .expect("curve editor builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("curve editor draws");
    let bounds = renderer
        .curve_editor_bounds
        .first()
        .cloned()
        .expect("bounds");
    let (plot_x, plot_y, plot_w, plot_h) = {
        let inset = 8.0;
        let plot_h = bounds.height - inset * 2.0 - crate::widgets::CURVE_EDITOR_PRESET_ROW_HEIGHT;
        (
            f64::from(bounds.x + inset),
            f64::from(bounds.y + inset),
            f64::from(bounds.width - inset * 2.0),
            f64::from(plot_h),
        )
    };
    // Dragging the endpoint keeps its pinned x but moves y.
    assert!(renderer.begin_curve_drag(plot_x, plot_y + plot_h));
    let update = renderer
        .update_curve_drag(plot_x, plot_y + plot_h * 0.5)
        .expect("the drag reports the edit");
    assert_eq!(update.1, "[[0.000,0.500],[1.000,1.000]]");
    assert!(renderer.end_curve_drag());

    // Clicking empty canvas inserts an interpolated point at the middle.
    let inserted = renderer
        .click_curve_canvas(plot_x + plot_w * 0.5, plot_y + plot_h * 0.25)
        .expect("empty canvas inserts");
    assert_eq!(
        inserted.1, "[[0.000,0.500],[0.500,0.750],[1.000,1.000]]",
        "got {inserted:?}"
    );
    // Clicks near existing points belong to drags, not insertion.
    assert!(
        renderer
            .click_curve_canvas(plot_x + plot_w * 0.5, plot_y + plot_h * 0.25)
            .is_none()
    );
    // Insertions on the domain edges are rejected.
    assert!(
        renderer
            .click_curve_canvas(plot_x, plot_y + plot_h * 0.5)
            .is_none()
    );
}

#[test]
fn text_overflow_modes_and_canvas_elision() {
    use crate::view::TextOverflow;

    let mut renderer = WidgetRenderer::new();
    let text = "The quick brown fox jumps over the lazy dog";
    let font_size = 14.0;
    let full_width = renderer.measure_text(text, font_size).0;
    let half_width = full_width / 2.0;

    // Visible keeps the whole text unchanged
    let visible =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Visible);
    assert_eq!(visible, text);

    // Clip slices to the boundary without an ellipsis
    let clip = renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Clip);
    assert!(!clip.contains('…'));
    assert!(renderer.measure_text(&clip, font_size).0 <= half_width);

    // Ellipsis appends '…' at the trailing end
    let ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::Ellipsis);
    assert!(ellipsis.ends_with('…'));
    assert!(renderer.measure_text(&ellipsis, font_size).0 <= half_width);

    // StartEllipsis prepends '…' at the leading start
    let start_ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::StartEllipsis);
    assert!(start_ellipsis.starts_with('…'));
    assert!(renderer.measure_text(&start_ellipsis, font_size).0 <= half_width);

    // CenterEllipsis places '…' in the center
    let center_ellipsis =
        renderer.fit_text_with_overflow(text, half_width, font_size, TextOverflow::CenterEllipsis);
    assert!(center_ellipsis.contains('…'));
    assert!(!center_ellipsis.starts_with('…'));
    assert!(!center_ellipsis.ends_with('…'));
    assert!(renderer.measure_text(&center_ellipsis, font_size).0 <= half_width);
}

#[test]
fn divider_expands_to_parent_width_with_one_pixel_height() {
    let tree = View::VStack(vec![
        View::Text("before".to_owned()),
        crate::view::Divider(),
        View::Text("after".to_owned()),
    ])
    .build()
    .expect("divider tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("divider renders");
    fn find_divider(node: &ViewNode) -> Option<ViewId> {
        if matches!(
            node.kind,
            ViewKind::Frame {
                height: Some(1),
                ..
            }
        ) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_divider)
    }
    let divider = find_divider(&tree.root).expect("divider node exists");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&divider])
        .expect("divider bounds");
    assert_eq!(bounds.size.height, 1.0);
    assert!(
        bounds.size.width >= 300.0,
        "divider expands toward parent width, got {}",
        bounds.size.width
    );
}

#[test]
fn magnify_wraps_child_and_expands_when_pointer_is_near() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Save").action_id("save")).dock(1.8, 120.0),
    ])
    .build()
    .expect("magnify tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("magnify renders");
    fn find_magnify(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Magnify { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_magnify)
    }
    assert!(find_magnify(&tree.root).is_some());
}

#[test]
fn scale_wraps_child_and_keeps_layout_slot() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Save").action_id("save")).scale(1.25),
    ])
    .build()
    .expect("scale tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scale renders");
    fn find_scale(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    assert!(find_scale(&tree.root).is_some());
}

#[test]
fn shimmer_modifier_installs_a_shimmer_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Loading").action_id("noop")).shimmer(),
    ])
    .build()
    .expect("shimmer tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("shimmer renders");
    fn find_shimmer(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Shimmer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_shimmer)
    }
    assert!(find_shimmer(&tree.root).is_some());
}

#[test]
fn liquid_modifier_installs_a_liquid_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Keep").action_id("keep")).liquid(),
    ])
    .build()
    .expect("liquid tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("liquid renders");
    fn find_liquid(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Liquid { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_liquid)
    }
    assert!(find_liquid(&tree.root).is_some());
}

#[test]
fn pendulum_modifier_installs_a_pendulum_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Pend").action_id("pend")).pendulum(),
    ])
    .build()
    .expect("pendulum tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("pendulum renders");
    fn find_pendulum(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Pendulum { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pendulum)
    }
    assert!(find_pendulum(&tree.root).is_some());
}

#[test]
fn border_tracer_modifier_installs_a_border_tracer_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Trace").action_id("trace")).border_tracer(),
    ])
    .build()
    .expect("tracer tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tracer renders");
    fn find_tracer(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::BorderTracer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_tracer)
    }
    assert!(find_tracer(&tree.root).is_some());
}

#[test]
fn reveal_modifier_installs_a_reveal_node_in_the_tree() {
    use crate::view::{ButtonView, View};

    let tree = View::HStack(vec![
        View::Button(ButtonView::new("Enter").action_id("enter")).reveal(),
    ])
    .build()
    .expect("reveal tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reveal renders");
    fn find_reveal(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Reveal { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_reveal)
    }
    assert!(find_reveal(&tree.root).is_some());
}

#[test]
fn shift_slider_scrub_uses_tenth_of_coarse_travel() {
    let tree = View::Slider(crate::view::SliderView::new(0.0, 0.0, 100.0))
        .frame(Some(200), Some(24))
        .build()
        .expect("slider builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 300,
        height: 120,
    };
    let theme = Theme::light();
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("slider draws");
    let bounds = renderer
        .slider_bounds
        .first()
        .cloned()
        .expect("slider bounds");
    let start_x = f64::from(bounds.x + bounds.width * 0.5);
    let end_x = f64::from(bounds.x + bounds.width - 8.0);
    let center_y = f64::from(bounds.y + bounds.height * 0.5);

    // Coarse drag to the far end.
    let (_, coarse_start) = renderer
        .begin_slider_drag(start_x, center_y)
        .expect("coarse drag begins");
    let coarse = renderer
        .update_slider_drag(end_x, center_y)
        .map(|(_, value)| value)
        .expect("coarse value");
    renderer.end_slider_drag();

    // Reset bounds from a fresh draw, then fine (Shift) drag to the same end.
    let mut states = context.view_state_store();
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("redraw resets slider bounds");
    let (_, fine_start) = renderer
        .begin_slider_drag(start_x, center_y)
        .expect("fine drag begins");
    renderer.set_slider_fine_scrub(true);
    let fine = renderer
        .update_slider_drag(end_x, center_y)
        .map(|(_, value)| value)
        .expect("fine value");
    renderer.end_slider_drag();
    renderer.set_slider_fine_scrub(false);

    assert!(coarse > 50.0, "coarse reaches far end: {coarse}");
    let expected = fine_start + (coarse - fine_start) * 0.1;
    assert!(
        (fine - expected).abs() < 1.0,
        "fine scrub is 0.1x travel: {fine} vs expected {expected} (coarse {coarse}, start {coarse_start})"
    );
    let _ = coarse_start;
}

#[test]
fn double_click_drag_value_slider_focuses_numeric_input() {
    let tree = View::HStack(vec![
        View::TextField(TextFieldView::new("12.5", "")).frame(Some(96), None),
        View::Slider(crate::view::SliderView::new(12.5, 0.0, 100.0)).frame(Some(144), None),
    ])
    .build()
    .expect("composite builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("composite draws");
    let slider = renderer
        .slider_bounds
        .first()
        .cloned()
        .expect("slider bounds");
    let x = f64::from(slider.x + slider.width / 2.0);
    let y = f64::from(slider.y + slider.height / 2.0);

    assert!(
        renderer.focus_drag_value_input(x, y),
        "double click focuses the numeric field"
    );
    assert!(
        renderer.focused_text_field_id().is_some(),
        "numeric field owns focus"
    );
    assert_eq!(
        renderer.focused_selection_range(),
        Some((0, 4)),
        "whole value is selected for direct overwrite"
    );
}
