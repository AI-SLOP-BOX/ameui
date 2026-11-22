use super::*;

use std::time::Duration;

use ame_ui::view::{Button, StackAxis, View};

/// Two adjacent toolbar buttons plus one button parked at the right edge.
/// Every button carries a tooltip so the hover machine can target each of them.
struct SmartTooltipApp;

impl App for SmartTooltipApp {
    fn view(&mut self) -> View {
        let hint = |label: &str, text: &str| {
            View::Button(Button(label.to_owned()).tooltip(text.to_owned()))
        };
        View::VStack(vec![
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 8,
                children: vec![hint("Alpha", "alpha hint"), hint("Beta", "beta hint")],
            },
            hint("Edge", "edge hint")
                .frame(Some(80), Some(28))
                .offset(392, 0),
        ])
        .frame(Some(480), Some(120))
    }
}

fn center(bounds: [f32; 4]) -> (f64, f64) {
    (
        f64::from(bounds[0] + bounds[2] * 0.5),
        f64::from(bounds[1] + bounds[3] * 0.5),
    )
}

/// PIN (REQ-446): the first tooltip pays the 500 ms hover delay and opens a
/// shared warmup window; hovering an adjacent sibling during that window shows
/// its tooltip on the very same pointer move (no full delay). A control outside
/// the warmed group still has to wait.
#[test]
fn req446_adjacent_hover_reuses_tooltip_warmup() {
    let mut harness = UiTestHarness::new(
        SmartTooltipApp,
        Viewport {
            width: 480,
            height: 120,
        },
    )
    .expect("harness builds");

    let alpha = harness.find_button("Alpha").expect("Alpha exists");
    let beta = harness.find_button("Beta").expect("Beta exists");
    let edge = harness.find_button("Edge").expect("Edge exists");
    let alpha_bounds = harness.button_bounds(alpha).expect("Alpha bounds");
    let beta_bounds = harness.button_bounds(beta).expect("Beta bounds");
    let edge_bounds = harness.button_bounds(edge).expect("Edge bounds");
    assert!(
        beta_bounds[0] > alpha_bounds[0] + alpha_bounds[2],
        "fixture needs adjacent horizontal buttons: {alpha_bounds:?} vs {beta_bounds:?}"
    );
    assert!(
        edge_bounds[0] + edge_bounds[2] > 440.0,
        "fixture needs a right-edge button: {edge_bounds:?}"
    );

    // First hover: full delay, then the tooltip is visible and warms the group.
    harness
        .move_pointer(center(alpha_bounds).0, center(alpha_bounds).1)
        .expect("hover Alpha");
    assert_eq!(
        harness.tooltip_shown_target(),
        None,
        "the first tooltip must not be instant"
    );
    harness
        .advance_time_by(Duration::from_millis(500))
        .expect("hover delay elapses");
    assert_eq!(
        harness.tooltip_shown_target(),
        Some(alpha),
        "Alpha tooltip shown after the delay"
    );
    assert!(
        harness.tooltip_warmup_active(),
        "showing a tooltip opens the shared warmup window"
    );

    // Adjacent sibling hovered inside the window: shown immediately, on the
    // same move, with no 500 ms timer tick.
    harness
        .move_pointer(center(beta_bounds).0, center(beta_bounds).1)
        .expect("hover adjacent Beta");
    assert_eq!(
        harness.tooltip_shown_target(),
        Some(beta),
        "adjacent Beta must show with zero delay"
    );
    assert!(
        harness.painted_tooltip_rect().is_some(),
        "the instantly shown tooltip must have a resolved painted rect"
    );

    // A different group does not inherit the warmup: still a full delay.
    harness
        .move_pointer(center(edge_bounds).0, center(edge_bounds).1)
        .expect("hover Edge");
    assert_eq!(
        harness.tooltip_shown_target(),
        None,
        "non-adjacent Edge must still wait"
    );
    harness
        .advance_time_by(Duration::from_millis(499))
        .expect("short tick");
    assert_eq!(
        harness.tooltip_shown_target(),
        None,
        "Edge is not due one millisecond early"
    );
    harness
        .advance_time_by(Duration::from_millis(1))
        .expect("deadline tick");
    assert_eq!(
        harness.tooltip_shown_target(),
        Some(edge),
        "Edge tooltip shows at its own full delay"
    );
}

/// PIN (REQ-446): a tooltip anchored to a control at the right viewport edge
/// is shifted back inside the viewport; its resolved right edge never exceeds
/// the logical viewport width.
#[test]
fn req446_right_edge_tooltip_stays_inside_viewport() {
    let mut harness = UiTestHarness::new(
        SmartTooltipApp,
        Viewport {
            width: 480,
            height: 120,
        },
    )
    .expect("harness builds");

    let edge = harness.find_button("Edge").expect("Edge exists");
    let edge_bounds = harness.button_bounds(edge).expect("Edge bounds");
    assert!(
        edge_bounds[0] + edge_bounds[2] > 440.0,
        "fixture needs a right-edge button: {edge_bounds:?}"
    );
    harness
        .move_pointer(center(edge_bounds).0, center(edge_bounds).1)
        .expect("hover Edge");
    harness
        .advance_time_by(Duration::from_millis(500))
        .expect("hover delay elapses");
    assert_eq!(
        harness.tooltip_shown_target(),
        Some(edge),
        "Edge tooltip shown"
    );

    let rect = harness
        .painted_tooltip_rect()
        .expect("shown tooltip has a painted rect");
    assert!(
        rect[2] <= 480.0,
        "tooltip right edge must stay inside the viewport: {rect:?}"
    );
    assert!(
        rect[0] >= 0.0 && rect[1] >= 0.0 && rect[3] <= 120.0,
        "resolved tooltip rect must stay inside the viewport: {rect:?}"
    );
    assert!(
        rect[2] > rect[0] && rect[3] > rect[1],
        "resolved rect must be non-empty: {rect:?}"
    );
}
