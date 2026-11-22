use super::*;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ame_ui::event::{ActionValue, AmeEvent};
use ame_ui::lang::AccessibilityAdaptation;
use ame_ui::view::StackAxis;

const TABS: [(&str, &str); 3] = [("a", "One"), ("b", "Two Long"), ("c", "Three Longest")];

/// This is the exact shape `.ame` `Tabs` lowering emits: a horizontal stack of
/// small buttons sharing one action id, each carrying its tab id as the action
/// value, with the selected tab painted in the primary tone.
struct TabSwitchApp {
    selected: Rc<RefCell<String>>,
}

impl App for TabSwitchApp {
    fn view(&mut self) -> View {
        let selected = self.selected.borrow().clone();
        let buttons = TABS
            .iter()
            .map(|(id, label)| {
                let button = Button((*label).to_owned())
                    .small()
                    .action_id("select_tab")
                    .action_value(*id);
                View::Button(if *id == selected {
                    button.primary()
                } else {
                    button.secondary()
                })
            })
            .collect();
        View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 6,
            children: buttons,
        }
        .frame(Some(480), Some(80))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            action_id,
            value: Some(ActionValue::Text(value)),
            ..
        } = event
            && action_id == "select_tab"
        {
            *self.selected.borrow_mut() = value.clone();
        }
    }
}

struct ReducedMotionTabSwitchApp {
    selected: Rc<RefCell<String>>,
}

impl App for ReducedMotionTabSwitchApp {
    fn view(&mut self) -> View {
        let selected = self.selected.borrow().clone();
        let buttons = TABS
            .iter()
            .map(|(id, label)| {
                let button = Button((*label).to_owned())
                    .small()
                    .action_id("select_tab")
                    .action_value(*id);
                View::Button(if *id == selected {
                    button.primary()
                } else {
                    button.secondary()
                })
            })
            .collect();
        View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 6,
            children: buttons,
        }
        .frame(Some(480), Some(80))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            action_id,
            value: Some(ActionValue::Text(value)),
            ..
        } = event
            && action_id == "select_tab"
        {
            *self.selected.borrow_mut() = value.clone();
        }
    }

    fn accessibility_adaptation(&self) -> AccessibilityAdaptation {
        AccessibilityAdaptation {
            reduced_motion: true,
            ..AccessibilityAdaptation::default()
        }
    }
}

fn tab_id(harness: &UiTestHarness<TabSwitchApp>, label: &str) -> ame_ui::view::ViewId {
    harness
        .find_button(label)
        .unwrap_or_else(|| panic!("tab button {label} exists"))
}

/// PIN (REQ-445): after switching tabs, the indicator painted on an
/// intermediate frame must have both its X coordinate and its width strictly
/// between the old and the new tab's geometry, then land exactly on the new
/// tab at the deadline. Without renderer wiring the accessor would either be
/// absent or report a jump straight to the target, so this test fails.
#[test]
fn req445_indicator_x_and_width_ease_between_old_and_new_tab() {
    let selected = Rc::new(RefCell::new("a".to_owned()));
    let app = TabSwitchApp {
        selected: Rc::clone(&selected),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 480,
            height: 120,
        },
    )
    .expect("harness builds");

    let tab_a = tab_id(&harness, "One");
    let tab_b = tab_id(&harness, "Two Long");
    let a_bounds = harness.button_bounds(tab_a).expect("tab A bounds");
    let b_bounds = harness.button_bounds(tab_b).expect("tab B bounds");
    assert!(
        b_bounds[0] > a_bounds[0] + 1.0,
        "fixture needs distinct tab x: {a_bounds:?} vs {b_bounds:?}"
    );
    assert!(
        b_bounds[2] > a_bounds[2] + 1.0,
        "fixture needs distinct tab widths: {a_bounds:?} vs {b_bounds:?}"
    );

    let before = harness
        .painted_tab_indicator(tab_a)
        .expect("indicator exists for the tab row");
    assert!(
        (before[0] - a_bounds[0]).abs() < 1e-3 && (before[2] - a_bounds[2]).abs() < 1e-3,
        "initial indicator must match the selected tab: {before:?} vs {a_bounds:?}"
    );

    // Clicking the second tab flips the primary tone; the logical selection is
    // already settled, but the painted indicator should still sit at the old
    // tab on this very frame.
    assert!(harness.click_button(tab_b).expect("click dispatches"));
    let at_start = harness
        .painted_tab_indicator(tab_a)
        .expect("indicator survives the switch");
    assert!(
        (at_start[0] - before[0]).abs() < 1e-3 && (at_start[2] - before[2]).abs() < 1e-3,
        "the switch frame still paints the old rect: {at_start:?} vs {before:?}"
    );

    // 90ms into a 180ms glide: smoothstep(0.5) puts both axes halfway.
    let mid_animating = harness
        .advance_time_by(Duration::from_millis(90))
        .expect("mid frame advances");
    let mid = harness
        .painted_tab_indicator(tab_a)
        .expect("mid indicator exists");
    assert!(
        mid_animating,
        "an in-flight tab glide must request continuous repaints"
    );
    assert!(
        mid[0] > before[0] && mid[0] < b_bounds[0],
        "intermediate indicator x must be strictly between the tabs: old={}, mid={}, new={}",
        before[0],
        mid[0],
        b_bounds[0]
    );
    assert!(
        mid[2] > before[2] && mid[2] < b_bounds[2],
        "intermediate indicator width must be strictly between the tabs: old={}, mid={}, new={}",
        before[2],
        mid[2],
        b_bounds[2]
    );

    harness
        .advance_time_by(Duration::from_millis(90))
        .expect("deadline frame advances");
    let end = harness
        .painted_tab_indicator(tab_a)
        .expect("final indicator exists");
    assert!(
        (end[0] - b_bounds[0]).abs() < 1e-3 && (end[2] - b_bounds[2]).abs() < 1e-3,
        "at the deadline the indicator must equal the new tab exactly: {end:?} vs {b_bounds:?}"
    );
    assert!(
        !harness
            .advance_time_by(Duration::from_millis(50))
            .expect("idle frame advances"),
        "a settled indicator must stop requesting repaints"
    );
    assert_eq!(
        harness.painted_tab_indicator(tab_a),
        Some(end),
        "further clock advances must not drift past the destination"
    );
}

/// PIN (REQ-445): the same glide is observable through real `.ame` `Tabs`
/// lowering, not just a hand-built button row. The local action flips the bound
/// selection on click, so the primary tone follows the lowered tab buttons.
#[test]
fn req445_ame_tabs_lowering_eases_the_indicator() {
    let source = r#"
app TabIndicatorProbe {
  window { title: "Tabs" size: 480, 240 min_size: 360, 180 }
  theme dark
  state page: String = "a"
  action page_change { page = "b"; }
  view {
    Tabs(page, action: page_change) {
      Tab("a", "One") { Text("first pane") }
      Tab("b", "Two Long") { Text("second pane") }
    }
  }
}
"#;
    let runtime = compile("tab_indicator.ame", source).expect("Tabs source compiles");
    let mut harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 480,
            height: 160,
        },
    )
    .expect("harness builds");
    let tab_a = harness
        .find_button("One")
        .expect("lowered first tab is a button");
    let tab_b = harness
        .find_button("Two Long")
        .expect("lowered second tab is a button");
    let a_bounds = harness.button_bounds(tab_a).expect("first tab bounds");
    let b_bounds = harness.button_bounds(tab_b).expect("second tab bounds");
    let before = harness
        .painted_tab_indicator(tab_a)
        .expect("real Tabs row registers an indicator");
    assert!(
        (before[0] - a_bounds[0]).abs() < 1e-3 && (before[2] - a_bounds[2]).abs() < 1e-3,
        "initial indicator must match the lowered primary tab: {before:?} vs {a_bounds:?}"
    );

    assert!(harness.click_button(tab_b).expect("click dispatches"));
    harness
        .advance_time_by(Duration::from_millis(90))
        .expect("mid frame advances");
    let mid = harness
        .painted_tab_indicator(tab_a)
        .expect("indicator survives the lowered selection change");
    assert!(
        mid[0] > a_bounds[0] && mid[0] < b_bounds[0],
        "lowered Tabs indicator x must ease: {a_bounds:?} -> {mid:?} -> {b_bounds:?}"
    );
    assert!(
        mid[2] > a_bounds[2] && mid[2] < b_bounds[2],
        "lowered Tabs indicator width must ease: {a_bounds:?} -> {mid:?} -> {b_bounds:?}"
    );
}

/// PIN (REQ-445): reduced motion skips the glide and paints the destination
/// immediately on the switch frame, with no intermediate frame to observe.
#[test]
fn req445_reduced_motion_indicator_jumps_to_target() {
    let selected = Rc::new(RefCell::new("a".to_owned()));
    let mut harness = UiTestHarness::new(
        ReducedMotionTabSwitchApp {
            selected: Rc::clone(&selected),
        },
        Viewport {
            width: 480,
            height: 120,
        },
    )
    .expect("harness builds");
    let tab_a = harness.find_button("One").expect("first tab exists");
    let tab_b = harness.find_button("Two Long").expect("second tab exists");
    let b_bounds = harness.button_bounds(tab_b).expect("tab B bounds");

    assert!(harness.click_button(tab_b).expect("click dispatches"));
    let at_start = harness
        .painted_tab_indicator(tab_a)
        .expect("indicator exists");
    harness
        .advance_time_by(Duration::from_millis(60))
        .expect("clock advances");
    let later = harness
        .painted_tab_indicator(tab_a)
        .expect("indicator still exists");

    assert!(
        (at_start[0] - b_bounds[0]).abs() < 1e-3 && (at_start[2] - b_bounds[2]).abs() < 1e-3,
        "reduced motion lands on the target immediately: {at_start:?} vs {b_bounds:?}"
    );
    assert_eq!(later, at_start, "reduced motion must not interpolate");
}
