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
