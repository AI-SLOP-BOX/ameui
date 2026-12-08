use crate::view::{ViewKind, ViewNode, ViewTree};

fn contains(node: &ViewNode, predicate: &dyn Fn(&ViewKind) -> bool) -> bool {
    predicate(&node.kind) || node.children.iter().any(|child| contains(child, predicate))
}

fn count(tree: &ViewTree, predicate: &dyn Fn(&ViewKind) -> bool) -> usize {
    fn walk(node: &ViewNode, predicate: &dyn Fn(&ViewKind) -> bool, acc: &mut usize) {
        if predicate(&node.kind) {
            *acc += 1;
        }
        for child in &node.children {
            walk(child, predicate, acc);
        }
    }
    let mut total = 0;
    walk(&tree.root, predicate, &mut total);
    total
}

fn lower_probe(modifier: &str) -> ViewTree {
    let source = format!(
        r#"
app MotionLowerProbe {{
  window {{ title: "probe" size: 320, 200 min_size: 200, 160 }}
  theme dark;
  view {{
Card {{ Text("probe") }}
.frame(width: 160, height: 48)
{modifier}
  }}
}}
"#
    );
    let runtime = crate::lang::compile("motion_probe.ame", &source)
        .unwrap_or_else(|error| panic!("source compiles: {error}\n{source}"));
    runtime.view_tree().expect("lowers to a view tree")
}

#[test]
fn each_motion_modifier_lowers_to_a_non_empty_view_tree() {
    let cases: &[(&str, fn(&ViewKind) -> bool)] = &[
        (".tilt()", |kind| matches!(kind, ViewKind::Tilt { .. })),
        (".orbit()", |kind| matches!(kind, ViewKind::Orbit { .. })),
        (".motion_blur()", |kind| {
            matches!(kind, ViewKind::MotionBlur { .. })
        }),
        (".page_curl()", |kind| {
            matches!(kind, ViewKind::PageCurl { .. })
        }),
        (".chain()", |kind| matches!(kind, ViewKind::Chain { .. })),
        (".collide()", |kind| {
            matches!(kind, ViewKind::Collision { .. })
        }),
        (".flock()", |kind| matches!(kind, ViewKind::Flocking { .. })),
        (".height_reveal()", |kind| {
            matches!(kind, ViewKind::HeightReveal { .. })
        }),
        (".minimize()", |kind| matches!(kind, ViewKind::Minimize { .. })),
        // NOTE: the parser currently leaves the closing `)` of
        // `.rolling_number(value: N)` unconsumed, so only the no-arg form
        // is expressible from `.ame` today (pinned here, parser is owned
        // by another agent).
        (".rolling_number()", |kind| {
            matches!(kind, ViewKind::RollingNumber { .. })
        }),
        (".chart_line()", |kind| {
            matches!(kind, ViewKind::ChartLine { .. })
        }),
        (".progress_morph()", |kind| {
            matches!(kind, ViewKind::ProgressMorph { .. })
        }),
        (".pointer_lighting()", |kind| {
            matches!(kind, ViewKind::PointerLighting { .. })
        }),
    ];
    assert_eq!(cases.len(), 13, "the catalog declares thirteen modifiers");
    for (modifier, expected) in cases {
        let tree = lower_probe(modifier);
        assert!(!tree.root.children.is_empty(), "{modifier}: empty tree");
        assert!(
            contains(&tree.root, &expected),
            "{modifier}: lowering dropped the expected ViewKind"
        );
    }
}

#[test]
fn pointer_lighting_enabled_flag_survives_lowering() {
    let tree = lower_probe(".pointer_lighting(false)");
    assert!(contains(
        &tree.root,
        &|kind: &ViewKind| matches!(kind, ViewKind::PointerLighting { enabled: false })
    ));
}

#[test]
fn tooltip_lowers_to_a_real_kind_inside_the_parity_marker() {
    let source = r#"
app TooltipLowerProbe {
  window { title: "probe" size: 400, 300 min_size: 240, 160 }
  view {
Text("probe").tooltip("Help text", shortcut: "Ctrl+H", delay: 250)
  }
}
"#;
    let runtime = crate::lang::compile("tooltip_probe.ame", source)
        .unwrap_or_else(|error| panic!("source compiles: {error}\n{source}"));
    let tree = runtime.view_tree().expect("lowers to a view tree");

    // The REQ-560 marker/parity surface is unchanged.
    let capability = crate::dsl_runtime_parity::query(
        &tree,
        crate::dsl_runtime_parity::DeclarationKind::Tooltip,
    )
    .expect("tooltip marker survives");
    let tooltip = crate::widget_markers::decode::<crate::widget_markers::TooltipMarkerSpec>(&capability.detail)
        .expect("typed tooltip marker");
    assert_eq!(tooltip.text, "Help text");
    assert_eq!(
        capability.role,
        Some(crate::view::AccessibilityRole::Status)
    );
    let marker = tree.node(capability.id).expect("marker node");
    assert!(matches!(
        marker.kind,
        ViewKind::Cursor { ref name } if name == crate::dsl_runtime_parity::TOOLTIP_MARKER
    ));

    // The audit fix: options live on a real, pinnable wrapper node,
    // immediately inside the marker, not only in an a11y string.
    let tooltip = marker.children.first().expect("marker wraps a tooltip");
    match &tooltip.kind {
        ViewKind::Tooltip {
            text,
            shortcut,
            delay_ms,
        } => {
            assert_eq!(text, "Help text");
            assert_eq!(shortcut.as_deref(), Some("Ctrl+H"));
            assert_eq!(*delay_ms, Some(250));
        }
        other => panic!("expected ViewKind::Tooltip, got {other:?}"),
    }
    assert!(
        tooltip
            .children
            .iter()
            .any(|child| matches!(&child.kind, ViewKind::Text(value) if value == "probe")),
        "wrapped child survived lowering"
    );
}

#[test]
fn motion_catalog_demo_lowers_every_declared_modifier() {
    let source = include_str!("../../../../examples/motion_catalog.ame");
    let runtime = crate::lang::compile("motion_catalog.ame", source).expect("demo compiles");
    let tree = runtime.view_tree().expect("demo lowers");
    assert!(!tree.root.children.is_empty(), "demo produced an empty tree");
    let expected: &[fn(&ViewKind) -> bool] = &[
        |kind| matches!(kind, ViewKind::Tilt { .. }),
        |kind| matches!(kind, ViewKind::MotionBlur { .. }),
        |kind| matches!(kind, ViewKind::PageCurl { .. }),
        |kind| matches!(kind, ViewKind::Chain { .. }),
        |kind| matches!(kind, ViewKind::Collision { .. }),
        |kind| matches!(kind, ViewKind::Flocking { .. }),
        |kind| matches!(kind, ViewKind::HeightReveal { .. }),
        |kind| matches!(kind, ViewKind::Minimize { .. }),
        |kind| matches!(kind, ViewKind::RollingNumber { .. }),
        |kind| matches!(kind, ViewKind::ChartLine { .. }),
        |kind| matches!(kind, ViewKind::ProgressMorph { .. }),
        |kind| matches!(kind, ViewKind::PointerLighting { .. }),
        |kind| matches!(kind, ViewKind::Orbit { .. }),
    ];
    for predicate in expected {
        assert_eq!(
            count(&tree, &predicate),
            1,
            "demo must contain exactly one node per modifier"
        );
    }
}
