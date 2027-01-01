//! PINs (#3172, #3184, #3182): declarative feel modifiers wired through the
//! live renderer/harness paths.

use super::*;

use std::time::Duration;

use ame_ui::app::App;
use ame_ui::event::KeyModifiers;
use ame_ui::feel_modifiers::DrivenProperty;
use ame_ui::testing::UiTestHarness;
use ame_ui::view::{TextFieldView, View};

struct SnapChildrenApp;

impl App for SnapChildrenApp {
    fn view(&mut self) -> View {
        View::ScrollView {
            height: 120,
            follow_bottom: false,
            scroll_to: None,
            children: vec![
                View::VStack(vec![View::Text("a".into())]).frame(Some(200), Some(100)),
                View::VStack(vec![View::Text("b".into())]).frame(Some(200), Some(100)),
                View::VStack(vec![View::Text("c".into())]).frame(Some(200), Some(100)),
                View::VStack(vec![View::Text("d".into())]).frame(Some(200), Some(100)),
            ],
        }
        .snap_to_children(20.0)
    }
}

/// PIN (#3172): `.snap_to_children(20)` derives snap points from the painted
/// child boundaries; settling at 92px snaps onto the 100px child boundary.
#[test]
fn snap_to_children_modifier_snaps_scroll_to_child_boundary() {
    let mut harness = UiTestHarness::new(
        SnapChildrenApp,
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    let requested = harness
        .set_primary_scroll_y(92.0)
        .expect("offset request dispatches")
        .expect("a vertical scroll view exists");
    assert!(requested.2 >= 200.0, "fixture must scroll past 100px");
    harness
        .overscroll_primary_scroll_y(-10.0)
        .expect("overscroll dispatches");
    harness
        .release_primary_scroll_overscroll()
        .expect("release dispatches");
    harness
        .advance_scroll_physics(Duration::from_millis(260))
        .expect("physics advances");
    let (offset, overscroll) = harness.primary_scroll_y_state().expect("scroll state");
    assert_eq!(
        offset, 100.0,
        "92px lands on the nearest 100px child boundary"
    );
    assert_eq!(overscroll, 0.0);

    // Beyond the threshold the offset is untouched.
    harness
        .set_primary_scroll_y(150.0)
        .expect("offset request dispatches");
    harness
        .overscroll_primary_scroll_y(-10.0)
        .expect("overscroll dispatches");
    harness
        .release_primary_scroll_overscroll()
        .expect("release dispatches");
    harness
        .advance_scroll_physics(Duration::from_millis(260))
        .expect("physics advances");
    assert_eq!(
        harness.primary_scroll_y_state().expect("scroll state").0,
        150.0,
        "far from every boundary must not snap"
    );
}

struct ScrollDrivenApp;

impl App for ScrollDrivenApp {
    fn view(&mut self) -> View {
        View::ScrollView {
            height: 120,
            follow_bottom: false,
            scroll_to: None,
            children: vec![
                View::VStack(vec![View::Text("header".into())])
                    .frame(Some(200), Some(200))
                    .scroll_driven(0.0, 100.0, DrivenProperty::Opacity, 1.0, 0.0),
                View::VStack(vec![View::Text("tail".into())]).frame(Some(200), Some(200)),
            ],
        }
    }
}

/// PIN (#3184): the painted property follows the live scroll offset.
#[test]
fn scroll_driven_modifier_tracks_scroll_offset() {
    let mut harness = UiTestHarness::new(
        ScrollDrivenApp,
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    let at_rest = harness
        .renderer()
        .last_driven_scroll_value()
        .expect("scroll_driven ran");
    assert!(
        (at_rest - 1.0).abs() < 1e-4,
        "rest opacity is 1.0: {at_rest}"
    );

    harness
        .set_primary_scroll_y(50.0)
        .expect("offset request dispatches");
    let halfway = harness
        .renderer()
        .last_driven_scroll_value()
        .expect("scroll_driven ran");
    assert!(
        (halfway - 0.5).abs() < 1e-3,
        "50/100 progress with smoothstep yields 0.5: {halfway}"
    );

    harness
        .set_primary_scroll_y(100.0)
        .expect("offset request dispatches");
    let scrolled = harness
        .renderer()
        .last_driven_scroll_value()
        .expect("scroll_driven ran");
    assert!(
        (scrolled).abs() < 1e-4,
        "end offset drives to 0.0: {scrolled}"
    );
}

struct CaretDurationApp;

impl App for CaretDurationApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::TextField(TextFieldView::new(
            "abcdefghij",
            "caret",
        ))])
        .frame(Some(240), Some(120))
        .caret_motion_duration(0)
    }
}

/// PIN (#3182): `.caret_motion_duration(0)` disables the glide at runtime.
#[test]
fn caret_motion_duration_modifier_controls_glide() {
    let mut harness = UiTestHarness::new(
        CaretDurationApp,
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .expect("harness builds");
    let field = harness.find_text_field("caret").expect("field exists");
    harness
        .press_text_key_in_field("caret", "Named(Home)", KeyModifiers::default())
        .expect("Home dispatches");
    harness
        .advance_time_by(Duration::from_millis(200))
        .expect("clock advances");
    let old = harness.painted_caret_x(field).expect("painted caret x");

    harness
        .press_text_key_in_field("caret", "Named(End)", KeyModifiers::default())
        .expect("End dispatches");
    let after = harness.painted_caret_x(field).expect("painted caret x");
    assert!(
        after > old + 1.0,
        "zero duration jumps straight to the destination: {old} -> {after}"
    );
}
