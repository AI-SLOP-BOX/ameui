use super::*;
use crate::view::{AccessibilityRole, ButtonView, View};

/// REQ-497 pin: a `secure: true` field's live value is plaintext in the
/// lowered tree, but the diagnostic export boundary (`amec tree`) and the
/// semantic tree must never carry it. Removing `redact_sensitive_values`
/// makes the first assertion below fail.
#[test]
fn secure_field_value_is_redacted_for_diagnostics() {
    const SOURCE: &str = r#"
app SecureMaskBase {
  window { title: "Secure" size: 400, 240 min_size: 240, 140 }
  bind pw: String = "TopSecret123"
  view {
TextField(pw, "Password", secure: true)
  }
}
"#;
    let runtime = crate::lang::compile("secure_export.ame", SOURCE).expect("compiles");
    let mut tree = runtime.view_tree().expect("view tree builds");
    let before = serde_json::to_string(&tree).expect("serializes");
    assert!(
        before.contains("TopSecret123"),
        "the live editor keeps the plaintext value"
    );

    redact_sensitive_values(&mut tree);
    let after = serde_json::to_string(&tree).expect("serializes");
    assert!(
        !after.contains("TopSecret123"),
        "redacted tree must not leak the plaintext password"
    );
    assert!(
        after.contains("•••••••••••"),
        "password value must be replaced with one bullet per grapheme"
    );

    let semantic = semantic_tree(&tree, 1.0).to_string();
    assert!(
        !semantic.contains("TopSecret123"),
        "semantic tree must not leak the plaintext password"
    );
}

fn tree() -> ViewTree {
    View::VStack(vec![
        View::Button(ButtonView::new("Export")),
        View::Button(ButtonView::new("Disabled").disabled(true)),
        View::Text("note".to_owned()).frame(Some(30), Some(12)),
    ])
    .build()
    .expect("tree builds")
    .tree
}

#[test]
fn roles_labels_and_enabled_follow_tree_order() {
    let nodes = semantic_tree(&tree(), 1.0);
    let nodes = nodes.as_array().expect("array");
    let roles = nodes
        .iter()
        .map(|node| node["role"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(roles, vec!["button", "button", "text"]);
    assert_eq!(nodes[0]["label"], "Export");
    assert_eq!(nodes[0]["enabled"], true);
    assert_eq!(nodes[1]["enabled"], false);
    assert_eq!(nodes[2]["label"], "note");
}

#[test]
fn declared_frame_geometry_is_scaled_to_physical_pixels() {
    let built = View::Button(ButtonView::new("Export"))
        .frame(Some(140), Some(44))
        .build()
        .expect("tree builds");
    let nodes = semantic_tree(&built.tree, 2.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["bounds"], json!([0.0, 0.0, 280.0, 88.0]));
}

#[test]
fn accessibility_metadata_overrides_kind_role_and_name() {
    let built = View::accessible(
        View::Button(ButtonView::new("Raw label")),
        AccessibilityRole::Status,
        "Spoken name",
    )
    .build()
    .expect("tree builds");
    let nodes = semantic_tree(&built.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["role"], "status");
    assert_eq!(nodes[0]["label"], "Spoken name");
}

#[test]
fn measured_bounds_win_over_declared_geometry_and_scale_applies() {
    let built = View::Button(ButtonView::new("Export"))
        .frame(Some(10), Some(10))
        .build()
        .expect("tree builds");
    let id = built.tree.root.children[0].id;
    let nodes = semantic_tree_with_bounds(&built.tree, 3.0, &|node| {
        (node == id).then_some([5.0, 7.0, 20.0, 9.0])
    });
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["bounds"], json!([15.0, 21.0, 60.0, 27.0]));
}

#[test]
fn positioned_offsets_are_relative_to_the_parent_origin() {
    let built = View::Offset {
        x: 40,
        y: 20,
        child: Box::new(
            View::Positioned {
                top: Some(7),
                right: None,
                bottom: None,
                left: Some(5),
                child: Box::new(View::Button(ButtonView::new("P"))),
            }
            .frame(Some(100), Some(50)),
        ),
    }
    .build()
    .expect("tree builds");
    let nodes = semantic_tree(&built.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["label"], "P");
    assert_eq!(nodes[0]["bounds"], json!([45.0, 27.0, 100.0, 50.0]));
}

#[test]
fn invalid_scale_degrades_to_identity() {
    let nodes = semantic_tree(&tree(), f32::NAN);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[2]["bounds"], json!([0.0, 0.0, 30.0, 12.0]));
}

/// A declarative paint-effect wrapper is exported as a named group ahead
/// of its child, so assistive tech can discover both the effect and the
/// content it decorates.
#[test]
fn paint_effect_is_exported_as_a_named_group() {
    let built = View::paint_effect(
        crate::view::PaintEffectSpec::LiquidGlass {
            color: "#3366ff".to_owned(),
            gradient: None,
            radius: 12.0,
            blur_radius: 3,
            swell: 0.0,
            light_dir: None,
        },
        View::Text("Glass panel".to_owned()),
    )
    .build()
    .expect("tree builds");
    let nodes = semantic_tree(&built.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["role"], "group");
    assert_eq!(nodes[0]["label"], "Liquid glass");
    assert_eq!(nodes[1]["label"], "Glass panel");
}

/// Declarative media wrappers export as named nodes ahead of their child,
/// so assistive tech can discover both the media and its content.
#[test]
fn declarative_media_are_exported_as_named_nodes() {
    let lottie = View::lottie(
        crate::view::LottieSpec::new(r#"{"fr":30,"ip":0,"op":2,"w":10,"h":10,"layers":[]}"#),
        View::Text("Animation".to_owned()),
    )
    .build()
    .expect("tree builds");
    let nodes = semantic_tree(&lottie.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["role"], "group");
    assert_eq!(nodes[0]["label"], "Lottie animation");
    assert_eq!(nodes[1]["label"], "Animation");

    let meter = View::level_meter(
        crate::view::LevelMeterSpec::new(3),
        View::Text("Meter".to_owned()),
    )
    .build()
    .expect("tree builds");
    let nodes = semantic_tree(&meter.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["role"], "meter");
    assert_eq!(nodes[0]["label"], "Level meter (3 channels)");
    assert_eq!(nodes[1]["label"], "Meter");
}

#[test]
fn knob_split_pane_pie_menu_and_color_picker_match_accesskit_roles() {
    let knob = View::Knob(crate::view::KnobView::new(25.0, 0.0, 100.0).step(5.0).name("Gain"))
        .build()
        .expect("knob builds");
    let nodes = semantic_tree(&knob.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["role"], "slider");
    assert_eq!(nodes[0]["label"], "Gain");
    assert_eq!(
        nodes[0]["actions"],
        json!(["focus", "increment", "decrement"])
    );

    let split = crate::view::SplitPane(
        crate::view::StackAxis::Horizontal,
        0.5,
        View::Text("left".to_owned()),
        View::Text("right".to_owned()),
    )
    .build()
    .expect("split pane builds");
    let nodes = semantic_tree(&split.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["role"], "splitter");
    assert_eq!(nodes[0]["label"], "Split pane");
    assert_eq!(
        nodes[0]["actions"],
        json!(["focus", "increment", "decrement"])
    );

    let pie = View::PieMenu(crate::view::PieMenuView::new(["Cut", "Copy"]))
        .build()
        .expect("pie menu builds");
    let nodes = semantic_tree(&pie.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(nodes[0]["role"], "menu");
    assert_eq!(nodes[0]["label"], "Pie menu: Cut");

    let picker = View::ColorPicker(crate::view::ColorPickerView::new("#336699"))
        .build()
        .expect("color picker builds");
    let nodes = semantic_tree(&picker.tree, 1.0);
    let nodes = nodes.as_array().expect("array");
    assert_eq!(
        nodes[0]["actions"],
        json!(["focus", "increment", "decrement"]),
        "screen-reader step actions are exposed even without an action_id"
    );
}

#[test]
fn reading_order_reorders_semantic_siblings_like_the_accesskit_tree() {
    let first = View::Caption("Charlie".to_owned());
    let alpha = View::accessible(
        View::Caption("Alpha".to_owned()),
        AccessibilityRole::Status,
        "Alpha",
    )
    .with_reading_order(2);
    let bravo = View::accessible(
        View::Caption("Bravo".to_owned()),
        AccessibilityRole::Status,
        "Bravo",
    )
    .with_reading_order(1);
    let last = View::Caption("Delta".to_owned());
    let built = View::VStack(vec![first, alpha, bravo, last])
        .build()
        .expect("tree builds");
    let nodes = semantic_tree(&built.tree, 1.0);
    let labels: Vec<&str> = nodes
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|node| node["label"].as_str())
        .collect();
    assert_eq!(labels, vec!["Bravo", "Alpha", "Charlie", "Delta"]);
}
