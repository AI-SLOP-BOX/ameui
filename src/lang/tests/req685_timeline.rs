use super::*;
use crate::app::Viewport;
use crate::testing::UiTestHarness;

const SOURCE: &str = r#"
app TimelineActions {
    window { title: "Timeline actions" size: 640, 220 min_size: 400, 160 }
    record Marker { time: Float; label: String; }
    bind playhead: Float = 0.0;
    bind marks: List<Marker> = [{ time: 2.0, label: "Cue" }];
    bind loop_start: Float = 3.0;
    bind loop_end: Float = 4.0;
    bind selection_start: Float = 6.0;
    bind selection_end: Float = 7.0;
    action scrubbed;
    action navigated;
    action added;
    action moved;
    action deleted;
    action looped;
    action selected;
    view {
        Timeline(playhead, duration: 10.0, zoom: 60.0, markers: marks,
            loop_start: loop_start, loop_end: loop_end,
            selection_start: selection_start, selection_end: selection_end,
            on_scrub: scrubbed, on_navigate: navigated, on_marker_add: added,
            on_marker_move: moved, on_marker_delete: deleted,
            on_loop_change: looped, on_selection_change: selected)
    }
}
"#;

fn event(ui: &mut UiTestHarness<AmeRuntime>, name: &str) -> ActionValue {
    let events: Vec<_> = std::iter::from_fn(|| ui.app_mut().take_pending_event()).collect();
    assert!(!events.is_empty(), "expected {name}");
    assert!(events.iter().all(|event| event.name == name), "{events:?}");
    events.into_iter().next().unwrap().value.unwrap()
}

fn json(value: ActionValue) -> serde_json::Value {
    let ActionValue::Text(value) = value else {
        panic!("expected a structured Timeline payload");
    };
    serde_json::from_str(&value).unwrap()
}

#[test]
fn req685_timeline_delivers_all_seven_named_actions() {
    let app = compile("timeline_actions.ame", SOURCE).unwrap();
    let mut ui = UiTestHarness::new(
        app,
        Viewport {
            width: 640,
            height: 220,
        },
    )
    .unwrap();
    let id = ui.tree().root.id;
    let [x, y, ..] = ui
        .painted_nodes()
        .unwrap()
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .bounds;
    let x = f64::from(x);
    let y = f64::from(y) + 8.0;

    ui.click(x + 60.0, y).unwrap();
    assert_eq!(event(&mut ui, "scrubbed"), ActionValue::Number(1.0));

    ui.click(x + 120.0, y).unwrap();
    ui.click(x + 120.0, y).unwrap();
    assert_eq!(event(&mut ui, "deleted"), ActionValue::Number(0.0));

    ui.click(x + 60.0, y).unwrap();
    event(&mut ui, "scrubbed");
    ui.click(x + 60.0, y).unwrap();
    assert_eq!(event(&mut ui, "added"), ActionValue::Number(1.0));

    ui.drag_timeline((x + 120.0, y), (x + 150.0, y)).unwrap();
    assert_eq!(
        json(event(&mut ui, "moved")),
        serde_json::json!({"index": 0, "time": 2.5})
    );

    ui.drag_timeline((x + 180.0, y), (x - 600.0, y)).unwrap();
    assert_eq!(
        json(event(&mut ui, "looped")),
        serde_json::json!({"start": 0.0, "end": 4.0})
    );

    ui.drag_timeline((x + 360.0, y), (x + 300.0, y)).unwrap();
    assert_eq!(
        json(event(&mut ui, "selected")),
        serde_json::json!({"start": 5.0, "end": 7.0})
    );

    assert!(
        ui.scroll_timeline_at(x + 90.0, y, 0.0, -100.0, true)
            .unwrap()
    );
    assert_eq!(
        json(event(&mut ui, "navigated"))["zoom"],
        serde_json::json!(75.0)
    );
}

#[test]
fn req685_timeline_rejects_missing_and_repeated_action_options() {
    let unknown = SOURCE.replace("on_marker_add: added", "on_marker_add: missing");
    assert!(
        compile("timeline_actions.ame", &unknown)
            .unwrap_err()
            .message
            .contains("unknown action `missing`")
    );
    let repeated = SOURCE.replace(
        "on_scrub: scrubbed",
        "on_scrub: scrubbed, on_scrub: scrubbed",
    );
    assert!(
        compile("timeline_actions.ame", &repeated)
            .unwrap_err()
            .message
            .contains("option `on_scrub` is repeated")
    );
}
