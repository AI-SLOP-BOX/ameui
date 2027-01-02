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
    type KindPredicate = fn(&ViewKind) -> bool;
    let cases: &[(&str, KindPredicate)] = &[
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
        (".minimize()", |kind| {
            matches!(kind, ViewKind::Minimize { .. })
        }),
        (".rolling_number(value: 1999)", |kind| {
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
fn tactile_motion_modifiers_lower_with_their_parameters() {
    let tree = lower_probe(
        ".press_scale(0.94).ripple(duration_ms: 520).drag_inertia(stiffness: 200, damping: 18, max_offset: 120)",
    );
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::PressScale { min_scale } if (*min_scale - 0.94).abs() < 1e-6
    )));
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Ripple { duration_ms: 520 }
    )));
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::DragInertia {
            stiffness,
            damping,
            max_offset
        } if (*stiffness - 200.0).abs() < 1e-6
            && (*damping - 18.0).abs() < 1e-6
            && (*max_offset - 120.0).abs() < 1e-6
    )));
}

#[test]
fn spring_back_is_a_drag_inertia_alias() {
    let tree = lower_probe(".spring_back()");
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::DragInertia { .. }
    )));
}

#[test]
fn pointer_lighting_enabled_flag_survives_lowering() {
    let tree = lower_probe(".pointer_lighting(false)");
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::PointerLighting { enabled: false }
    )));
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
    let tooltip = crate::widget_markers::decode::<crate::widget_markers::TooltipMarkerSpec>(
        &capability.detail,
    )
    .expect("typed tooltip marker");
    assert_eq!(tooltip.text, "Help text");
    assert_eq!(
        capability.role,
        Some(crate::view::AccessibilityRole::Status)
    );
    let tooltip = tree.node(capability.id).expect("tooltip node");
    let bag_tooltip = tooltip
        .modifiers
        .as_deref()
        .and_then(|m| m.tooltip.as_ref())
        .expect("typed tooltip modifier on ViewKind::Tooltip node");
    assert_eq!(bag_tooltip.text, "Help text");
    assert_eq!(bag_tooltip.shortcut.as_deref(), Some("Ctrl+H"));
    assert_eq!(bag_tooltip.delay_ms, Some(250));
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
    assert!(
        !tree.root.children.is_empty(),
        "demo produced an empty tree"
    );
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

#[test]
fn tooltip_templates_expand_translations_and_bindings() {
    let source = r#"
app TipTemplateProbe {
  window { title: "Tip" size: 640, 480 min_size: 400, 300 }
  bind ui_locale: String = "ja"
  bind hint_key: String = "Ctrl+K"
  translations(locale: ui_locale, fallback: "en") {
    locale "en" { greeting: "Hello Tooltip"; }
    locale "ja" { greeting: "こんにちはツールチップ"; }
  }
  action noop_x;
  view {
    VStack(spacing: 8) {
      Button("{t.greeting}", action: noop_x).tooltip("{t.greeting}")
      Text("{t.greeting}").tooltip("{t.greeting}", shortcut: "{hint_key}")
    }
  }
}
"#;
    let runtime = crate::lang::compile("tip_template_probe.ame", source)
        .unwrap_or_else(|error| panic!("source compiles: {error}\n{source}"));
    let tree = runtime.view_tree().expect("lowers to a view tree");

    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Button {
            tooltip: Some(value),
            ..
        } if value == "こんにちはツールチップ"
    )));
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Tooltip {
            text,
            shortcut: Some(sc),
            ..
        } if text == "こんにちはツールチップ" && sc == "Ctrl+K"
    )));
}

#[test]
fn press_scale_default_argument_consumes_closing_parenthesis() {
    let tree = lower_probe(".press_scale()");
    let expected = crate::tactile::DEFAULT_PRESS_SCALE;
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::PressScale { min_scale } if (*min_scale - expected).abs() < 1e-6
    )));
}

#[test]
fn feel_modifiers_lower_with_their_parameters() {
    let snap = lower_probe(".snap_to_children(threshold: 24, alignment: \"center\")");
    assert!(contains(&snap.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::SnapToChildren {
                threshold,
                alignment: crate::feel_modifiers::SnapAlignment::Center,
            }
        } if (*threshold - 24.0).abs() < 1e-6
    )));

    let magnetic = lower_probe(".snap_to_others(threshold: 6)");
    assert!(contains(&magnetic.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::SnapToOthers { threshold }
        } if (*threshold - 6.0).abs() < 1e-6
    )));

    let marquee = lower_probe(".marquee()");
    assert!(contains(&marquee.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::Marquee { enabled: true }
        }
    )));

    let nudge = lower_probe(".nudge(step: 2, fine_step: 0.25, shift_multiplier: 5)");
    assert!(contains(&nudge.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::Nudge {
                step,
                fine_step,
                shift_multiplier,
            }
        } if (*step - 2.0).abs() < 1e-9
            && (*fine_step - 0.25).abs() < 1e-9
            && (*shift_multiplier - 5.0).abs() < 1e-9
    )));

    let driven =
        lower_probe(".scroll_driven(start: 0, end: 120, property: translate_y, from: 0, to: -24)");
    assert!(contains(&driven.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::ScrollDriven {
                start,
                end,
                property: crate::feel_modifiers::DrivenProperty::TranslateY,
                from,
                to,
            }
        } if (*start - 0.0).abs() < 1e-6
            && (*end - 120.0).abs() < 1e-6
            && (*from - 0.0).abs() < 1e-6
            && (*to + 24.0).abs() < 1e-6
    )));

    let caret = lower_probe(".caret_motion_duration(0)");
    assert!(contains(&caret.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::CaretMotionDuration { duration_ms: 0 }
        }
    )));
}

#[test]
fn stagger_modifiers_lower_with_their_parameters() {
    let stagger = lower_probe(".stagger(interval_ms: 80, duration_ms: 300, easing: ease_in, rise: 18)");
    assert!(contains(&stagger.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::Stagger {
                interval_ms: 80,
                duration_ms: 300,
                easing: crate::feel_modifiers::StaggerEase::EaseIn,
                rise_px,
            }
        } if (*rise_px - 18.0).abs() < 1e-4
    )));

    let text = lower_probe(".text_stagger(interval_ms: 40, duration_ms: 160, slide: 6)");
    assert!(contains(&text.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::TextStagger {
                interval_ms: 40,
                duration_ms: 160,
                slide_px,
            }
        } if (*slide_px - 6.0).abs() < 1e-4
    )));

    let bad = crate::lang::compile("bad.ame", r#"view { Text("x").stagger(easing: bounce) }"#);
    assert!(bad.is_err(), "unknown ease must be rejected");
}

#[test]
fn disabled_snap_and_marquee_are_transparent() {
    let snap = lower_probe(".snap_to_children(false)");
    assert!(!contains(&snap.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel { .. }
    )));
    let marquee = lower_probe(".marquee(false)");
    assert!(!contains(&marquee.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel { .. }
    )));
}

#[test]
fn scroll_fling_modifier_lowers_decay_and_max_velocity() {
    let tree = lower_probe(".scroll_fling(decay_seconds: 0.6, max_velocity: 3200)");
    assert!(contains(&tree.root, &|kind: &ViewKind| matches!(
        kind,
        ViewKind::Feel {
            spec: crate::feel_modifiers::FeelModifier::ScrollFling {
                decay_seconds,
                max_velocity,
            }
        } if (*decay_seconds - 0.6).abs() < 1e-4 && (*max_velocity - 3200.0).abs() < 1e-3
    )));
    let bad = crate::lang::compile(
        "bad.ame",
        "app Bad { window { title: \"bad\" size: 100, 100 min_size: 100, 100 } view { Card { Text(\"x\") }.scroll_fling(decay_seconds: 9.0) } }",
    );
    assert!(bad.is_err(), "out-of-range decay must be rejected");
}
