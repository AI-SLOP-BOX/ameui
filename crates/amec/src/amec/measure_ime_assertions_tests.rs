use super::*;
use ame_ui::view::{DragValueScrub, NodePath, ViewId, ViewKind, ViewNode, ViewTree};

fn make_node(id: u64, kind: ViewKind, children: Vec<ViewNode>) -> ViewNode {
    ViewNode {
        id: ViewId(id),
        identity: NodePath {
            segments: Vec::new(),
        },
        dependencies: Vec::new(),
        kind,
        accessibility: None,
        modifiers: None,
        children,
    }
}

fn text_field_kind(
    read_only: bool,
    disabled: bool,
    password: bool,
    scrub: Option<DragValueScrub>,
) -> ViewKind {
    ViewKind::TextField {
        value: String::new(),
        placeholder: String::new(),
        invalid: false,
        disabled,
        password,
        allow_reveal: false,
        change_action_id: None,
        submit_action_id: None,
        debounce_ms: None,
        read_only,
        select_stem: false,
        select_all_on_focus: false,
        scrub,
        leading_icon: None,
        autofocus: false,
        borderless: false,
    }
}

#[test]
fn find_canvas_matches_exact_wildcard_and_nested_nodes() {
    let root = make_node(
        1,
        ViewKind::Canvas {
            canvas_id: "bg".to_owned(),
        },
        vec![make_node(
            2,
            ViewKind::Canvas {
                canvas_id: "editor".to_owned(),
            },
            Vec::new(),
        )],
    );
    assert_eq!(find_canvas(&root, "bg"), Some(ViewId(1)));
    assert_eq!(find_canvas(&root, "editor"), Some(ViewId(2)));
    assert_eq!(find_canvas(&root, "*"), Some(ViewId(1)));
    assert_eq!(find_canvas(&root, "missing"), None);
}

#[test]
fn is_ime_editable_text_node_filters_readonly_disabled_password_and_scrub() {
    let editable_field = make_node(1, text_field_kind(false, false, false, None), Vec::new());
    let ro_field = make_node(2, text_field_kind(true, false, false, None), Vec::new());
    let disabled_field = make_node(3, text_field_kind(false, true, false, None), Vec::new());
    let password_field = make_node(4, text_field_kind(false, false, true, None), Vec::new());
    let scrub_field = make_node(
        5,
        text_field_kind(
            false,
            false,
            false,
            Some(DragValueScrub::new(0.0, 100.0, 1.0)),
        ),
        Vec::new(),
    );
    let editable_area = make_node(
        6,
        ViewKind::TextArea {
            value: String::new(),
            placeholder: String::new(),
            height: 80,
            change_action_id: None,
            submit_action_id: None,
            read_only: false,
        },
        Vec::new(),
    );
    let ro_area = make_node(
        7,
        ViewKind::TextArea {
            value: String::new(),
            placeholder: String::new(),
            height: 80,
            change_action_id: None,
            submit_action_id: None,
            read_only: true,
        },
        Vec::new(),
    );
    let tree = ViewTree {
        version: 1,
        root: make_node(
            0,
            ViewKind::Canvas {
                canvas_id: "root".to_owned(),
            },
            vec![
                editable_field,
                ro_field,
                disabled_field,
                password_field,
                scrub_field,
                editable_area,
                ro_area,
            ],
        ),
    };
    assert!(is_ime_editable_text_node(&tree, ViewId(1)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(2)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(3)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(4)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(5)));
    assert!(is_ime_editable_text_node(&tree, ViewId(6)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(7)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(0)));
    assert!(!is_ime_editable_text_node(&tree, ViewId(999)));
}

#[test]
fn preedit_diff_y_band_detects_accent_band_and_falls_back_on_invalid_scale() {
    let base = image::RgbaImage::from_pixel(20, 20, image::Rgba([240, 240, 240, 255]));
    assert_eq!(
        preedit_diff_y_band(&base, &base, [0.0, 0.0, 20.0, 20.0], 1.0),
        None
    );

    // Plain grayscale diff on row 4, plus accent blue underline on rows 10..=11.
    let mut during = base.clone();
    during.put_pixel(5, 4, image::Rgba([100, 100, 100, 255]));
    during.put_pixel(5, 10, image::Rgba([20, 80, 220, 255]));
    during.put_pixel(6, 11, image::Rgba([20, 80, 220, 255]));
    assert_eq!(
        preedit_diff_y_band(&during, &base, [0.0, 0.0, 10.0, 10.0], 2.0),
        Some((2, 5.0, 5.5))
    );
    // Invalid scale falls back to 1.0; out-of-bounds rect clamps cleanly.
    assert_eq!(
        preedit_diff_y_band(&during, &base, [-5.0, -5.0, 100.0, 100.0], 0.0),
        Some((2, 10.0, 11.0))
    );

    // Without accent pixels, falls back to all changed pixels.
    let mut gray_only = base.clone();
    gray_only.put_pixel(2, 6, image::Rgba([50, 50, 50, 255]));
    gray_only.put_pixel(3, 8, image::Rgba([50, 50, 50, 255]));
    assert_eq!(
        preedit_diff_y_band(&gray_only, &base, [0.0, 0.0, 20.0, 20.0], f64::NAN),
        Some((2, 6.0, 8.0))
    );
}

#[test]
fn ime_field_matchers_support_exact_and_contains_on_placeholder_and_a11y_name() {
    let mut node = make_node(
        1,
        ViewKind::TextField {
            value: "20%".to_owned(),
            placeholder: "設定を検索...".to_owned(),
            invalid: false,
            disabled: false,
            password: false,
            allow_reveal: false,
            change_action_id: Some("settings_search_changed".to_owned()),
            submit_action_id: None,
            debounce_ms: None,
            read_only: false,
            select_stem: false,
            select_all_on_focus: false,
            scrub: None,
            leading_icon: None,
            autofocus: false,
            borderless: false,
        },
        Vec::new(),
    );
    assert!(matches_ime_field(&node, "設定を検索..."));
    assert!(matches_ime_field(&node, "20%"));
    assert!(!matches_ime_field(&node, "検索"));
    assert!(matches_ime_field_contains(&node, "検索"));
    assert_eq!(ime_node_label(&node), Some("設定を検索..."));

    node.accessibility = Some(ame_ui::view::AccessibilityProperties {
        name: Some("Search settings".to_owned()),
        ..Default::default()
    });
    assert!(matches_ime_field(&node, "Search settings"));
    assert!(matches_ime_field_contains(&node, "Search"));
    assert_eq!(ime_node_label(&node), Some("Search settings"));
}
#[test]
fn host_action_bound_is_derived_from_view_tree_bindings() {
    let host = make_node(
        1,
        ViewKind::TextField {
            value: String::new(),
            placeholder: String::new(),
            invalid: false,
            disabled: false,
            password: false,
            allow_reveal: false,
            change_action_id: Some("query_changed".to_owned()),
            submit_action_id: None,
            debounce_ms: None,
            read_only: false,
            select_stem: false,
            select_all_on_focus: false,
            scrub: None,
            leading_icon: None,
            autofocus: false,
            borderless: false,
        },
        Vec::new(),
    );
    assert!(is_host_action_bound_node(&host));

    let mut bound = host.clone();
    if let ViewKind::TextField {
        change_action_id, ..
    } = &mut bound.kind
    {
        *change_action_id = Some("__ame_binding_update_query".to_owned());
    }
    assert!(!is_host_action_bound_node(&bound));

    if let ViewKind::TextField {
        change_action_id, ..
    } = &mut bound.kind
    {
        *change_action_id = None;
    }
    assert!(!is_host_action_bound_node(&bound));
}

#[test]
fn broken_writeback_fails_round_trip_when_not_host_action_bound() {
    assert!(!round_trip_verdict(
        false, true, true, false, false, false, false, false, false
    ));
    assert!(!round_trip_verdict(
        true, false, true, false, false, false, false, false, false
    ));
    assert!(round_trip_verdict(
        false, true, true, true, true, true, true, true, true
    ));
    assert!(round_trip_verdict(
        true, true, true, false, false, false, false, false, false
    ));
}

#[test]
fn non_growing_or_unfocusable_textarea_fails_scroll_ime_check() {
    assert_eq!(
        textarea_attempt_result(false, false),
        (false, Some("offscreen_or_unfocusable"))
    );
    assert_eq!(
        textarea_attempt_result(true, false),
        (false, Some("content_did_not_grow"))
    );
    assert_eq!(textarea_attempt_result(true, true), (true, None));

    assert!(!ime_probe_passed(
        true, true, true, true, true, true, true, true, false
    ));
    assert!(!ime_probe_passed(
        true, true, false, true, true, true, true, true, true
    ));
    assert!(ime_probe_passed(
        true, true, true, true, true, true, true, true, true
    ));
}
