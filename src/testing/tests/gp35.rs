#![allow(unused_imports)]
use super::*;

fn harness() -> UiTestHarness<crate::lang::AmeRuntime> {
    let runtime = crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/canvas_modifiers_repro.ame"
    ))
    .expect("canvas modifier example compiles");
    UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 360,
        },
    )
    .expect("harness builds")
}

fn cursor_names(tree: &crate::view::ViewTree) -> Vec<String> {
    fn walk(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Cursor { name } = &node.kind {
            out.push(name.clone());
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&tree.root, &mut out);
    out
}

#[test]
fn declarative_canvas_modifiers_lower_to_named_cursor_markers() {
    let harness = harness();
    let names = cursor_names(harness.tree());
    assert!(
        names.iter().any(|name| name == "orbit"),
        "canvas_cursor must become a named cursor region: {names:?}"
    );
    assert!(
        names
            .iter()
            .any(|name| name == crate::app::CANVAS_POINTER_LOCK_MARKER),
        "pointer_lock must become the reserved marker: {names:?}"
    );
}

#[test]
fn pointer_lock_marker_is_hit_testable_after_paint() {
    let mut harness = harness();
    harness.capture_snapshot().expect("canvas paints");
    let canvas = harness
        .tree()
        .root
        .children
        .iter()
        .find_map(|node| {
            matches!(&node.kind, crate::view::ViewKind::Canvas { .. }).then_some(node.id)
        })
        .or_else(|| {
            fn find(node: &crate::view::ViewNode) -> Option<ViewId> {
                if matches!(&node.kind, crate::view::ViewKind::Canvas { .. }) {
                    return Some(node.id);
                }
                node.children.iter().find_map(find)
            }
            find(&harness.tree().root)
        })
        .expect("canvas node exists");
    let [x, y, width, height] = harness.layout_bounds(canvas).expect("canvas bounds");
    assert!(harness.renderer.pointer_lock_marker_at(
        f64::from(x) + f64::from(width) * 0.5,
        f64::from(y) + f64::from(height) * 0.5
    ));
    assert!(!harness.renderer.pointer_lock_marker_at(-10.0, -10.0));
}

struct Issue126And132App {
    checked: bool,
    menu_count: u32,
}

impl crate::app::App for Issue126And132App {
    fn view(&mut self) -> crate::view::View {
        use crate::view::*;
        VStack(vec![
            Text(format!("checked={} menu={}", self.checked, self.menu_count)),
            View::Checkbox(Checkbox("Enable", self.checked).action_id("toggle_enable")),
        ])
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        match event {
            crate::event::AmeEvent::CheckboxChanged { checked, .. } => {
                self.checked = *checked;
            }
            crate::event::AmeEvent::ActionInvoked { action_id, .. } if action_id == "menu_ping" => {
                self.menu_count += 1;
            }
            _ => {}
        }
    }
}

#[test]
fn click_checkbox_toggles_state_and_invoke_action_plus_texts_work() {
    let mut harness = UiTestHarness::new(
        Issue126And132App {
            checked: false,
            menu_count: 0,
        },
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness");
    fn find_cb(node: &crate::view::ViewNode) -> Option<ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Checkbox { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_cb)
    }
    let cb = find_cb(&harness.tree().root).expect("checkbox node");
    assert!(harness.click_checkbox(cb).expect("click checkbox"));
    assert!(harness.app().checked);
    assert!(harness.texts().iter().any(|t| t == "checked=true menu=0"));

    assert!(
        harness
            .invoke_action("menu_ping", None)
            .expect("invoke menu action")
    );
    assert_eq!(harness.app().menu_count, 1);
    assert!(harness.texts().iter().any(|t| t == "checked=true menu=1"));
}

struct ScaleFactorApp {
    events: Vec<(Option<String>, f64)>,
    hooks: Vec<(Option<String>, f64)>,
}

impl crate::app::App for ScaleFactorApp {
    fn view(&mut self) -> crate::view::View {
        crate::view::View::Text(format!("scales={}", self.hooks.len()))
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::ScaleFactorChanged {
            window_key,
            scale_factor,
        } = event
        {
            self.events.push((window_key.clone(), *scale_factor));
        }
    }

    fn on_scale_factor_changed(&mut self, window_key: Option<&str>, scale_factor: f64) -> bool {
        self.hooks
            .push((window_key.map(str::to_owned), scale_factor));
        true
    }
}

#[test]
fn harness_set_scale_factor_delivers_event_and_hook() {
    let mut harness = UiTestHarness::new(
        ScaleFactorApp {
            events: Vec::new(),
            hooks: Vec::new(),
        },
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness");
    harness.set_scale_factor(2.0).expect("set scale factor");
    assert_eq!(harness.app().events, vec![(None, 2.0)]);
    assert_eq!(harness.app().hooks, vec![(None, 2.0)]);
    assert!(harness.texts().iter().any(|t| t == "scales=1"));
}

struct PressHandlingApp {
    local_hits: std::rc::Rc<std::cell::Cell<u32>>,
    clicked_events: u32,
    action_events: u32,
}

impl crate::app::App for PressHandlingApp {
    fn view(&mut self) -> crate::view::View {
        use crate::view::*;
        let hits1 = self.local_hits.clone();
        let hits2 = self.local_hits.clone();
        let hits3 = self.local_hits.clone();
        VStack(vec![
            View::Button(
                Button("Both")
                    .action_id("b_both")
                    .on_press(move |_| hits1.set(hits1.get() + 1)),
            ),
            View::Button(
                Button("Local")
                    .action_id("b_local")
                    .press_handling(ButtonPressHandling::LocalOnly)
                    .on_press(move |_| hits2.set(hits2.get() + 1)),
            ),
            View::Button(
                Button("Action")
                    .action_id("b_action")
                    .press_handling(ButtonPressHandling::ActionOnly)
                    .on_press(move |_| hits3.set(hits3.get() + 1)),
            ),
        ])
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        match event {
            crate::event::AmeEvent::ButtonClicked(_) => self.clicked_events += 1,
            crate::event::AmeEvent::ActionInvoked { .. } => self.action_events += 1,
            _ => {}
        }
    }
}

#[test]
fn button_press_handling_controls_local_and_action_dispatch() {
    let local_hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut harness = UiTestHarness::new(
        PressHandlingApp {
            local_hits: local_hits.clone(),
            clicked_events: 0,
            action_events: 0,
        },
        crate::app::Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness");

    let both = harness.find_button("Both").unwrap();
    let local = harness.find_button("Local").unwrap();
    let action = harness.find_button("Action").unwrap();

    assert!(harness.click_button(both).unwrap());
    assert_eq!(
        (
            local_hits.get(),
            harness.app().clicked_events,
            harness.app().action_events
        ),
        (1, 1, 1)
    );

    assert!(harness.click_button(local).unwrap());
    assert_eq!(
        (
            local_hits.get(),
            harness.app().clicked_events,
            harness.app().action_events
        ),
        (2, 1, 1)
    );

    assert!(harness.click_button(action).unwrap());
    assert_eq!(
        (
            local_hits.get(),
            harness.app().clicked_events,
            harness.app().action_events
        ),
        (2, 2, 2)
    );
}

struct Issue129App {
    value: std::rc::Rc<std::cell::RefCell<String>>,
    submitted: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl crate::app::App for Issue129App {
    fn view(&mut self) -> crate::view::View {
        let value = self.value.clone();
        let submitted = self.submitted.clone();
        let current = value.borrow().clone();
        crate::view::View::VStack(vec![
            crate::view::View::TextField(crate::view::TextFieldView::new("", "First")),
            crate::view::View::TextField(
                crate::view::TextFieldView::new(current, "Second")
                    .autofocus(true)
                    .on_change(move |text| *value.borrow_mut() = text)
                    .on_submit_value(move |text| *submitted.borrow_mut() = Some(text)),
            ),
        ])
    }
}

#[test]
fn issue_129_textfield_autofocus_and_on_submit_value() {
    let value = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let submitted = std::rc::Rc::new(std::cell::RefCell::new(None));
    let mut harness = UiTestHarness::new(
        Issue129App {
            value: value.clone(),
            submitted: submitted.clone(),
        },
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness");

    let second = harness.find_text_field("Second").expect("second field");
    assert_eq!(harness.focused_widget_id(), Some(second));

    harness.type_text("hello world").expect("type");
    let submitted_id = harness.press_enter().expect("enter");
    assert_eq!(submitted_id, Some(second));
    assert_eq!(submitted.borrow().as_deref(), Some("hello world"));
}

struct Issue130App;

impl crate::app::App for Issue130App {
    fn view(&mut self) -> crate::view::View {
        let long = "This is a very long label that would normally wrap across several lines inside a narrow column";
        crate::view::View::VStack(vec![
            crate::view::View::Text(long.to_owned())
                .max_lines(1)
                .text_overflow(crate::view::TextOverflow::Ellipsis)
                .max_width(120),
            crate::view::View::Text(long.to_owned())
                .max_lines(2)
                .text_overflow(crate::view::TextOverflow::Ellipsis)
                .max_width(120),
            crate::view::View::Text(long.to_owned())
                .weight(crate::view::TextWeight::Semibold)
                .max_lines(1)
                .text_overflow(crate::view::TextOverflow::CenterEllipsis)
                .max_width(120),
            crate::view::View::Text(long.to_owned())
                .text_overflow(crate::view::TextOverflow::Clip)
                .max_width(120),
            crate::view::View::Text(long.to_owned()).max_width(120),
        ])
    }
}

#[test]
fn issue_130_text_overflow_and_max_lines_bound_layout_and_render() {
    let mut harness = UiTestHarness::new(
        Issue130App,
        crate::app::Viewport {
            width: 320,
            height: 400,
        },
    )
    .expect("harness");

    let stack_children: Vec<_> = harness.tree().root.children.iter().map(|c| c.id).collect();
    assert_eq!(stack_children.len(), 5);
    let h1 = harness.layout_bounds(stack_children[0]).expect("b0")[3];
    let h2 = harness.layout_bounds(stack_children[1]).expect("b1")[3];
    let h_weighted = harness.layout_bounds(stack_children[2]).expect("b2")[3];
    let h_full = harness.layout_bounds(stack_children[4]).expect("b4")[3];
    assert!(
        h1 > 0.0 && h1 < h2 && h2 < h_full,
        "heights: h1={h1} h2={h2} h_full={h_full}"
    );
    assert!(
        (h_weighted - h1).abs() < 2.0,
        "weighted single-line h={h_weighted} vs h1={h1}"
    );

    let frame = harness.capture_snapshot().expect("render");
    assert!(frame.as_raw().iter().any(|&b| b != 0));
}

struct Issue202RowApp {
    with_ellipsis: bool,
}

impl crate::app::App for Issue202RowApp {
    fn view(&mut self) -> crate::view::View {
        let row = |label: &str, indent: u32| {
            let mut text = crate::view::View::Text(label.to_owned());
            if self.with_ellipsis {
                text = text
                    .max_lines(1)
                    .text_overflow(crate::view::TextOverflow::Ellipsis);
            }
            text = text.font_size(12).max_width(176);
            crate::view::View::Button(crate::view::ButtonView::new(label).content(
                crate::view::View::HStack(vec![
                    crate::view::View::Spacer.frame(Some(indent), None),
                    crate::view::View::Spacer.frame(Some(16), Some(16)),
                    text,
                ]),
            ))
            .frame(Some(212), Some(28))
        };
        crate::view::View::VStack(vec![
            row("Drums", 11),
            row("Bass", 11),
            row("Keys", 11),
            row("Sound Design", 0),
            row("Instruments", 11),
        ])
    }
}

#[test]
fn issue_202_button_content_ellipsis_does_not_truncate_fitting_labels() {
    let vp = crate::app::Viewport {
        width: 240,
        height: 200,
    };
    let mut plain = UiTestHarness::new(
        Issue202RowApp {
            with_ellipsis: false,
        },
        vp,
    )
    .expect("plain");
    let mut ellip = UiTestHarness::new(
        Issue202RowApp {
            with_ellipsis: true,
        },
        vp,
    )
    .expect("ellip");
    let plain_frame = plain.capture_snapshot().expect("plain frame");
    let ellip_frame = ellip.capture_snapshot().expect("ellip frame");

    assert!(
        plain_frame.as_raw() == ellip_frame.as_raw(),
        "short labels that fit inside button content must paint identically with max_lines(1) + TextOverflow::Ellipsis"
    );
}

#[test]
fn issue_202_overflowing_label_still_ellipsizes_to_allocated_width() {
    let mut r = crate::widgets::WidgetRenderer::new();
    let full = "Very Long Category Name That Overflows";
    let full_w = r.measure_text(full, 12.0).0;
    let fitted_full = r.fit_text_with_overflow(
        full,
        full_w.ceil(),
        12.0,
        crate::view::TextOverflow::Ellipsis,
    );
    assert_eq!(fitted_full, full);

    let fitted_narrow =
        r.fit_text_with_overflow(full, 80.0, 12.0, crate::view::TextOverflow::Ellipsis);
    assert!(
        fitted_narrow.ends_with('…'),
        "expected ellipsis, got {fitted_narrow:?}"
    );
    assert!(r.measure_text(&fitted_narrow, 12.0).0 <= 80.0);
}

#[test]
fn weighted_and_decorated_single_line_ellipsis_match_weight_and_overflow() {
    let mut r = crate::widgets::WidgetRenderer::new();
    let label = "Bold Weighted Category Label";
    let bold_w = r
        .measure_text_wrapped_weighted_with_line_height(
            label,
            12.0,
            f32::MAX,
            crate::view::TextWeight::Bold,
            None,
        )
        .0;
    let fitted = r.fit_text_with_overflow_weighted(
        label,
        bold_w.ceil(),
        12.0,
        crate::view::TextWeight::Bold,
        crate::view::TextOverflow::Ellipsis,
    );
    assert_eq!(fitted, label);

    let narrow = r.fit_text_with_overflow_weighted(
        label,
        64.0,
        12.0,
        crate::view::TextWeight::Bold,
        crate::view::TextOverflow::Ellipsis,
    );
    assert!(narrow.ends_with('…'), "expected ellipsis, got {narrow:?}");
}
