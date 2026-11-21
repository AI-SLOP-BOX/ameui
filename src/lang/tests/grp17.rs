use super::*;

/// REQ-482 pin: `TimelineView` must be accepted as a first-class `.ame`
/// builtin and lower to a `ViewKind::Timeline` node. Before the parser alias
/// exists this fails at compile time with `unknown widget or component
/// 'TimelineView'`.
#[test]
fn timeline_view_keyword_lowers_to_timeline_view_kind() {
    let source = r#"
app TimelineViewPin {
  window { title: "T" size: 640, 220 min_size: 400, 180 }
  record Marker { time: Float; label: String; }
  bind playhead: Float = 1.5;
  bind markers: List<Marker> = [
    { time: 2.0, label: "A" },
    { time: 5.0, label: "B" }
  ];
  action seek;
  view {
    TimelineView(playhead, duration: 10.0, bpm: 120, time_signature: [4, 4], markers: markers, action: seek)
  }
}
"#;
    let runtime = compile("timeline_view_pin.ame", source).expect("TimelineView DSL compiles");
    let tree = runtime.view_tree().expect("lowers to a view tree");

    fn collect_timelines<'a>(
        node: &'a crate::view::ViewNode,
        out: &mut Vec<&'a crate::view::ViewNode>,
    ) {
        if matches!(node.kind, ViewKind::Timeline { .. }) {
            out.push(node);
        }
        for child in &node.children {
            collect_timelines(child, out);
        }
    }
    let mut timelines = Vec::new();
    collect_timelines(&tree.root, &mut timelines);
    let timeline = *timelines
        .first()
        .expect("TimelineView lowered to a timeline ViewKind node");

    match &timeline.kind {
        ViewKind::Timeline {
            playhead,
            duration,
            axis,
            markers,
            action_id,
            ..
        } => {
            assert!((*playhead - 1.5).abs() < 1e-6, "playhead binding lowered");
            assert!((*duration - 10.0).abs() < 1e-6, "duration lowered");
            assert!(
                matches!(
                    axis,
                    crate::view::TimelineTimeAxis::Beats {
                        bpm,
                        numerator: 4,
                        denominator: 4,
                    } if (*bpm - 120.0).abs() < 1e-6
                ),
                "BPM/time-signature axis lowered, got {axis:?}"
            );
            assert_eq!(markers.len(), 2, "marker list lowered");
            assert_eq!(markers[0].label, "A");
            assert_eq!(action_id.as_deref(), Some("seek"), "scrub action lowered");
        }
        other => panic!("expected a timeline ViewKind node, got {other:?}"),
    }
}

/// REQ-482 completion pin: dragging a `TimelineView` ruler updates the bound
/// playhead and dispatches the implicit binding action in the `.ame` runtime.
#[test]
fn timeline_view_ruler_scrub_updates_binding_and_fires_action() {
    let source = r#"
app TimelineViewScrub {
  window { title: "T" size: 640, 200 min_size: 400, 160 }
  bind playhead: Float = 1.0;
  view {
    TimelineView(playhead, duration: 10.0)
  }
}
"#;
    let runtime = compile("timeline_view_scrub.ame", source).expect("TimelineView DSL compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 200,
        },
    )
    .expect("harness builds");

    fn find_timeline(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, ViewKind::Timeline { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_timeline)
    }
    let timeline_id = find_timeline(&harness.tree().root).expect("timeline node");
    let bounds = {
        let painted = harness.painted_nodes().expect("painted nodes");
        painted
            .iter()
            .find(|node| node.id == timeline_id)
            .map(|node| node.bounds)
            .expect("painted timeline node")
    };
    let [x, y, w, _] = bounds;
    let from = (f64::from(x) + f64::from(w) * 0.20, f64::from(y) + 8.0);
    let to = (f64::from(x) + f64::from(w) * 0.60, f64::from(y) + 8.0);
    while harness.app_mut().take_pending_event().is_some() {}

    let consumed = harness.drag_timeline(from, to).expect("scrub dispatches");
    assert!(consumed, "timeline ruler owned the scrub gesture");

    let playhead = harness
        .app()
        .state("playhead")
        .and_then(|value| match value {
            Value::Float(value) => Some(*value),
            _ => None,
        })
        .expect("playhead binding is still a Float");
    assert!(
        (4.0..8.0).contains(&playhead),
        "scrub updated the playhead binding to {playhead}"
    );
    let event = harness
        .app_mut()
        .take_pending_event()
        .expect("scrub dispatched a binding action");
    assert_eq!(event.name, "__ame_binding_update_playhead");
}

/// REQ-483 pin: `DiffView` must be a first-class `.ame` builtin that lowers
/// to `ViewKind::Diff` with computed rows and a changed-word highlight.
/// Before the parser alias exists this fails with
/// `unknown widget or component 'DiffView'`.
#[test]
fn diff_view_keyword_lowers_to_diff_kind_unified() {
    let source = r#"
app DiffViewPin {
  window { title: "T" size: 640, 220 min_size: 400, 180 }
  bind old_s: String = "fn main() {\n    let count = 0;\n}\n";
  bind new_s: String = "fn main() {\n    let count = 1;\n}\n";
  view {
    DiffView(old_s, new_s, mode: unified)
  }
}
"#;
    let runtime = compile("diff_view_pin.ame", source).expect("DiffView DSL compiles");
    let tree = runtime.view_tree().expect("lowers to a view tree");

    fn collect_diffs<'a>(
        node: &'a crate::view::ViewNode,
        out: &mut Vec<&'a crate::view::ViewNode>,
    ) {
        if matches!(node.kind, ViewKind::Diff { .. }) {
            out.push(node);
        }
        for child in &node.children {
            collect_diffs(child, out);
        }
    }
    let mut diffs = Vec::new();
    collect_diffs(&tree.root, &mut diffs);
    let diff = *diffs
        .first()
        .expect("DiffView lowered to a diff ViewKind node");

    match &diff.kind {
        ViewKind::Diff { rows, mode } => {
            assert_eq!(
                *mode,
                crate::view::DiffMode::Unified,
                "unified mode lowered"
            );
            assert_eq!(rows.len(), 4, "line diff rows computed, got {rows:?}");
            assert!(matches!(
                &rows[1],
                crate::view::DiffRow::Delete { old_number: 2, line }
                    if line.text == "    let count = 0;"
            ));
            match &rows[2] {
                crate::view::DiffRow::Insert {
                    new_number: 2,
                    line,
                } => {
                    assert_eq!(line.text, "    let count = 1;");
                    assert!(
                        !line.highlights.is_empty(),
                        "changed words are highlighted, got {line:?}"
                    );
                }
                other => panic!("expected an insert row, got {other:?}"),
            }
        }
        other => panic!("expected a diff ViewKind node, got {other:?}"),
    }
}

/// REQ-483 completion pin: `mode: side_by_side` selects the split layout and
/// the diff node is actually painted with its resolved highlighted rows.
#[test]
fn diff_view_side_by_side_mode_is_painted() {
    let source = r#"
app DiffViewSideBySide {
  window { title: "T" size: 640, 220 min_size: 400, 180 }
  bind old_s: String = "alpha\nbeta\ngamma\n";
  bind new_s: String = "alpha\nBETA\ngamma\n";
  view {
    DiffView(old_s, new_s, mode: side_by_side)
  }
}
"#;
    let runtime = compile("diff_view_side_by_side.ame", source).expect("DiffView DSL compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 220,
        },
    )
    .expect("harness builds");

    fn find_diff(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, ViewKind::Diff { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_diff)
    }
    let diff_id = find_diff(&harness.tree().root).expect("diff node");
    let diff_node = {
        fn find<'a>(
            node: &'a crate::view::ViewNode,
            id: crate::view::ViewId,
        ) -> Option<&'a crate::view::ViewNode> {
            if node.id == id {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        find(&harness.tree().root, diff_id).expect("diff node in tree")
    };
    match &diff_node.kind {
        ViewKind::Diff { rows, mode } => {
            assert_eq!(
                *mode,
                crate::view::DiffMode::Split,
                "side-by-side lowers to split"
            );
            assert!(
                rows.iter().any(|row| matches!(
                    row,
                    crate::view::DiffRow::Insert { line, .. } if !line.highlights.is_empty()
                )),
                "changed-line highlights resolved, got {rows:?}"
            );
        }
        other => panic!("expected a diff ViewKind node, got {other:?}"),
    }
    let painted = harness.painted_nodes().expect("painted nodes");
    assert!(
        painted.iter().any(|node| node.id == diff_id),
        "diff node is painted with its rows"
    );
}

/// REQ-491 pin: a semicolon-separated `x,y;x,y;...` CurveEditor initializer
/// must be rejected at check/compile time with a diagnostic that names the
/// canonical `[[x, y], ...]` JSON format. The canonical form must still
/// compile and lower to a `ViewKind::CurveEditor` node.
#[test]
fn req491_curve_editor_rejects_semicolon_points_at_check() {
    const BAD_POINTS: &str = "0,0;0.3,0.9;0.7,0.1;1,1";
    const GOOD_POINTS: &str = "[[0,0],[0.3,0.9],[0.7,0.1],[1,1]]";
    let source = format!(
        r#"
app CurveFormatBase {{
  window {{ title: "CurveFormatBase" size: 480, 200 min_size: 320, 160 }}
  bind pts: String = "{BAD_POINTS}";
  action curve_changed;
  view {{
    CurveEditor(pts, action: curve_changed)
  }}
}}
"#
    );

    let diagnostic = compile("curve_semicolon.ame", &source)
        .expect_err("semicolon-separated curve points must fail check/compile");
    assert!(
        diagnostic.message.contains("[[x, y], ...]") && diagnostic.message.contains("JSON"),
        "diagnostic must name the expected curve JSON format, got: {}",
        diagnostic.message
    );

    // The canonical JSON form still compiles and lowers to a curve editor.
    let valid_source = source.replace(BAD_POINTS, GOOD_POINTS);
    let runtime =
        compile("curve_canonical.ame", &valid_source).expect("canonical curve JSON compiles");
    let tree = runtime.view_tree().expect("canonical curve JSON lowers");
    fn has_curve_editor(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, ViewKind::CurveEditor { .. })
            || node.children.iter().any(has_curve_editor)
    }
    assert!(
        has_curve_editor(&tree.root),
        "canonical form must produce a CurveEditor"
    );
}

#[test]
fn req427_material_wgsl_is_validated_at_check() {
    // REQ-427: an invalid WGSL string in a material declaration must be a
    // check-time diagnostic; a valid shader must compile.
    let bad = r#"
app BadShader {
  window { title: "B" size: 400, 200 min_size: 240, 160 }
  material Bad { kind: custom wgsl: "not a shader {"; }
  view { Text("x") }
}
"#;
    let err = compile("bad_wgsl.ame", bad).expect_err("invalid WGSL must fail check");
    assert!(
        format!("{err:?}").contains("WGSL"),
        "diagnostic must name WGSL: {err:?}"
    );

    let good = r#"
app GoodShader {
  window { title: "G" size: 400, 200 min_size: 240, 160 }
  material Good { kind: custom wgsl: "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }"; }
  view { Text("x").material(Good) }
}
"#;
    // Valid WGSL passes check; the Custom material's GPU paint path is a
    // separate residual (the view tree rejects unimplemented effects).
    let _runtime = compile("good_wgsl.ame", good).expect("valid WGSL passes check");
}
