use super::clipboard::{ClipboardCommand, clipboard_command};
use super::*;

use crate::{
    event::{AmeEvent, KeyModifiers},
    view::{ButtonView, CheckboxView, TextAreaView, View},
};
use winit::dpi::PhysicalSize;

#[test]
fn system_tray_config_rejects_bad_pixels_and_duplicate_commands() {
    use crate::app::{SystemTrayConfig, TrayMenuItem};

    let valid = || {
        SystemTrayConfig::new(
            "Ame UI",
            vec![255; 16 * 16 * 4],
            16,
            16,
            vec![TrayMenuItem::new("show", "Show")],
        )
    };
    assert!(validate_system_tray_config(&valid()).is_ok());

    let mut bad_icon = valid();
    bad_icon.icon_rgba.pop();
    assert!(validate_system_tray_config(&bad_icon).is_err());

    let mut duplicate = valid();
    duplicate
        .items
        .push(TrayMenuItem::new("show", "Show Again"));
    assert!(validate_system_tray_config(&duplicate).is_err());

    let mut reserved = valid();
    reserved.items[0].id = "__ame_tray__nested".to_owned();
    assert!(validate_system_tray_config(&reserved).is_err());
}

struct RecordingApp {
    events: Vec<AmeEvent>,
}

#[derive(Default)]
struct MemoryClipboard {
    text: Option<String>,
    fail_writes: bool,
    html: Option<String>,
}

impl ClipboardAccess for MemoryClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.text = Some(text);
        Ok(())
    }

    fn get_html(&mut self) -> Result<Option<String>, String> {
        Ok(self.html.clone())
    }

    fn set_html(&mut self, html: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.html = Some(html);
        Ok(())
    }
}

impl App for RecordingApp {
    fn on_event(&mut self, event: &AmeEvent) {
        self.events.push(event.clone());
    }
}

#[test]
fn physical_resize_and_pointer_coordinates_use_logical_pixels() {
    assert_eq!(logical_size(1800, 1200, 1.5), (1200, 800));
    let event = AmeEvent::PointerMoved { x: 301.0, y: 99.0 };
    let source = WindowEvent::Resized(PhysicalSize::new(1800, 1200));
    assert_eq!(
        to_logical_event(&event, &source, 2.0),
        AmeEvent::PointerMoved { x: 150.5, y: 49.5 }
    );
}

#[test]
fn stylus_pointer_samples_are_scaled_to_logical_window_coordinates() {
    let source = WindowEvent::Resized(PhysicalSize::new(1800, 1200));
    let input = AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Moved,
        pointer_id: 7,
        x: 300.0,
        y: 150.0,
        button: None,
        pressure: Some(0.75),
        tilt: Some([0.1, -0.2]),
        coalesced_samples: vec![crate::app::CanvasPointerSample {
            x: 280.0,
            y: 140.0,
            pressure: Some(0.5),
            tilt: Some([0.05, -0.1]),
        }],
    };

    assert_eq!(
        to_logical_event(&input, &source, 2.0),
        AmeEvent::StylusPointer {
            phase: crate::event::StylusPointerPhase::Moved,
            pointer_id: 7,
            x: 150.0,
            y: 75.0,
            button: None,
            pressure: Some(0.75),
            tilt: Some([0.1, -0.2]),
            coalesced_samples: vec![crate::app::CanvasPointerSample {
                x: 140.0,
                y: 70.0,
                pressure: Some(0.5),
                tilt: Some([0.05, -0.1]),
            }],
        }
    );
}

#[test]
fn sub_one_scale_factor_is_not_clamped_to_one() {
    assert_eq!(logical_size(800, 480, 0.8), (1000, 600));
}

#[test]
fn resize_redraws_are_immediate_then_coalesced_to_about_60_fps() {
    let now = Instant::now();
    assert_eq!(next_resize_redraw(None, now), now);

    let last_frame = now - std::time::Duration::from_millis(5);
    assert_eq!(
        next_resize_redraw(Some(last_frame), now),
        last_frame + std::time::Duration::from_millis(16)
    );

    let last_frame = now - std::time::Duration::from_millis(20);
    assert!(next_resize_redraw(Some(last_frame), now) <= now);
}

#[test]
fn enter_is_not_submitted_while_ime_is_composing() {
    assert!(!should_submit_enter("Named(Enter)", true, false, true));
    assert!(should_submit_enter("Named(Enter)", true, false, false));
    assert!(!should_submit_enter("Named(Enter)", false, false, false));
    assert!(!should_submit_enter("Named(Enter)", true, true, false));
}

#[test]
fn ime_enabled_and_active_preedit_are_tracked_separately() {
    use winit::event::Ime;

    let mut composing = false;
    composing = next_ime_composition_state(composing, &Ime::Enabled);
    assert!(!composing, "enabling the platform IME is not composition");
    composing = next_ime_composition_state(composing, &Ime::Preedit("にほん".into(), None));
    assert!(composing);
    composing = next_ime_composition_state(composing, &Ime::Preedit(String::new(), None));
    assert!(!composing, "an empty preedit cancels composition");
    composing = next_ime_composition_state(composing, &Ime::Preedit("日本語".into(), None));
    composing = next_ime_composition_state(composing, &Ime::Commit("日本語".into()));
    assert!(!composing, "commit ends composition");
}

#[test]
fn focus_loss_cancels_text_area_preedit_without_losing_selection() {
    let value = "予定の確認\n議事録を作る";
    let context = StateContext::default();
    let built = View::TextArea(TextAreaView::new(value, "").height(180))
        .build()
        .expect("TextArea builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 520,
                height: 320,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("TextArea draws");
    assert!(app.widgets.move_focus(false));
    assert!(
        app.widgets
            .edit_key(
                "Named(ArrowLeft)",
                KeyModifiers {
                    shift: true,
                    ..Default::default()
                }
            )
            .is_none()
    );
    assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
    assert!(
        app.widgets
            .update_preedit("変更中".to_owned(), Some((0, 3)))
    );
    app.ime_enabled = true;
    app.ime_composing = true;

    app.handle_focus_lost();

    assert!(!app.ime_composing);
    assert!(!app.ime_enabled);
    assert!(app.widgets.has_text_focus());
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some(value));
    assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
}

#[test]
fn clipboard_html_access_round_trips_through_memory_host() {
    let mut clipboard = MemoryClipboard::default();
    assert_eq!(clipboard.get_html().unwrap(), None);
    clipboard
        .set_html("<b>hello</b>".to_owned())
        .expect("memory host stores html");
    assert_eq!(
        clipboard.get_html().unwrap().as_deref(),
        Some("<b>hello</b>")
    );
    assert_eq!(clipboard.get_text().unwrap(), None);
}

#[test]
fn default_clipboard_html_impl_reports_unsupported() {
    struct TextOnlyClipboard;

    impl ClipboardAccess for TextOnlyClipboard {
        fn get_text(&mut self) -> Result<Option<String>, String> {
            Ok(Some("plain".to_owned()))
        }

        fn set_text(&mut self, _text: String) -> Result<(), String> {
            Ok(())
        }
    }

    let mut host = TextOnlyClipboard;
    assert!(host.get_html().is_err());
    assert!(host.set_html("<b>x</b>".to_owned()).is_err());
}

#[test]
fn clipboard_shortcuts_follow_platform_modifier_conventions() {
    assert_eq!(
        clipboard_command(
            "c",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Linux,
        ),
        Some(ClipboardCommand::Copy)
    );
    assert_eq!(
        clipboard_command(
            "v",
            KeyModifiers {
                super_key: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::MacOs,
        ),
        Some(ClipboardCommand::Paste)
    );
    assert_eq!(
        clipboard_command(
            "x",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::MacOs,
        ),
        None,
        "macOS uses Command rather than Control"
    );
    assert_eq!(
        clipboard_command(
            "c",
            KeyModifiers {
                control: true,
                alt: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Windows,
        ),
        None
    );
}

#[test]
fn copy_cut_and_paste_operate_on_the_focused_text_selection() {
    let context = StateContext::default();
    let value = context.state("Ame UI".to_owned());
    let callback = value.clone();
    let built = View::TextField(
        crate::view::TextFieldView::new(value.get(), "Note")
            .on_change(move |text| callback.set(text)),
    )
    .build()
    .expect("view builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("field draws");
    assert!(app.widgets.move_focus(false));
    let primary =
        if crate::platform::DesktopPlatform::current() == crate::platform::DesktopPlatform::MacOs {
            KeyModifiers {
                super_key: true,
                ..Default::default()
            }
        } else {
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        };
    assert_eq!(app.widgets.edit_key("a", primary), None);
    app.clipboard = Some(Box::new(MemoryClipboard::default()));

    app.ime_enabled = true;
    app.ime_composing = false;
    assert!(app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.ime_composing = true;
    assert!(!app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.ime_composing = false;

    assert!(app.handle_clipboard_shortcut("c", primary));
    assert_eq!(
        app.clipboard
            .as_mut()
            .unwrap()
            .get_text()
            .unwrap()
            .as_deref(),
        Some("Ame UI")
    );
    app.clipboard = Some(Box::new(MemoryClipboard {
        text: None,
        fail_writes: true,
        html: None,
    }));
    assert!(app.handle_clipboard_shortcut("x", primary));
    assert_eq!(value.get(), "Ame UI", "failed copy must not delete text");
    assert!(app.app.events.contains(&AmeEvent::ClipboardFailed {
        operation: ClipboardOperation::Cut,
        message: "clipboard is read-only".to_owned(),
    }));
    app.clipboard = Some(Box::new(MemoryClipboard::default()));
    assert!(app.handle_clipboard_shortcut("x", primary));
    assert_eq!(value.get(), "");
    assert!(app.handle_clipboard_shortcut("v", primary));
    assert_eq!(value.get(), "Ame UI");
    assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
        built.tree.root.id,
        String::new(),
    )));
    assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
        built.tree.root.id,
        "Ame UI".to_owned(),
    )));
}

#[test]
fn keyboard_checkbox_activation_updates_state_and_emits_named_actions() {
    let context = StateContext::default();
    let enabled = context.state(false);
    let callback = enabled.clone();
    let built = View::Checkbox(
        CheckboxView::new("Sync", false)
            .action_id("settings.sync.changed")
            .on_toggle(move |checked| callback.set(checked)),
    )
    .build()
    .expect("view builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    let mut states = context.view_state_store();
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("checkbox view draws");
    assert!(app.widgets.move_focus(false));
    assert_eq!(app.widgets.focused_button_id(), Some(id));

    assert!(!app.activate_focused_control_for_key("Named(Space)", true, true, false));
    assert!(!app.activate_focused_control_for_key("Named(Space)", true, false, true));
    assert!(!app.activate_focused_control_for_key("Named(Enter)", false, false, false));
    assert!(!enabled.get());

    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(enabled.get());

    let callback = enabled.clone();
    let rebuilt = View::Checkbox(
        CheckboxView::new("Sync", enabled.get())
            .action_id("settings.sync.changed")
            .on_toggle(move |checked| callback.set(checked)),
    )
    .build()
    .expect("updated checkbox view builds");
    app.last_view_tree = Some(Arc::new(rebuilt.tree.clone()));
    app.actions = rebuilt.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &rebuilt.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("updated checkbox view draws");
    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(!enabled.get());

    assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
        target: id,
        checked: true,
    }));
    assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
        target: id,
        checked: false,
    }));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "settings.sync.changed".to_owned(),
        value: Some(event::ActionValue::Checked(true)),
    }));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "settings.sync.changed".to_owned(),
        value: Some(event::ActionValue::Checked(false)),
    }));
}

#[test]
fn enter_activates_a_focused_button_and_reports_its_named_action() {
    let context = StateContext::default();
    let saved = context.state(false);
    let callback = saved.clone();
    let built = View::Button(
        ButtonView::new("Save")
            .action_id("document.save")
            .on_press(move |_| callback.set(true)),
    )
    .build()
    .expect("button view builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("button view draws");
    assert!(app.widgets.move_focus(false));

    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(app.widgets.release_focused_button());
    assert!(saved.get());
    assert!(app.app.events.contains(&AmeEvent::ButtonClicked(id)));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "document.save".to_owned(),
        value: None,
    }));
}

fn lay_out_single_canvas<A: App>(
    app: &mut AmeApplication<A>,
    canvas_id: &str,
) -> crate::app::CanvasBounds {
    let tree = View::Canvas(canvas_id.to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    app.widgets
        .canvas_bounds(canvas_id)
        .expect("canvas bounds recorded")
}

struct RecordingCanvasScrollApp {
    events: Vec<crate::app::CanvasScrollEvent>,
    consume: bool,
}

impl App for RecordingCanvasScrollApp {
    fn on_canvas_scroll(&mut self, _canvas_id: &str, event: crate::app::CanvasScrollEvent) -> bool {
        self.events.push(event);
        self.consume
    }
}

#[test]
fn canvas_scroll_is_delivered_in_slot_local_logical_coordinates() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasScrollApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

    assert!(app.dispatch_canvas_scroll(&AmeEvent::Scroll {
        delta_x: 2.0,
        delta_y: -36.0,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasScrollEvent {
            x: 17.0,
            y: 23.0,
            delta_x: 2.0,
            delta_y: -36.0,
            modifiers: KeyModifiers::default(),
        }]
    );
}

#[test]
fn canvas_scroll_outside_any_slot_is_not_delivered() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasScrollApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((0.0, 0.0));

    assert!(
        !app.dispatch_canvas_scroll(&AmeEvent::Scroll {
            delta_x: 0.0,
            delta_y: 10.0,
        }),
        "the wheel outside every canvas must keep scrolling widgets"
    );
    assert!(app.app.events.is_empty());
}

struct RecordingCanvasGestureApp {
    events: Vec<crate::app::CanvasGestureEvent>,
    consume: bool,
}

impl App for RecordingCanvasGestureApp {
    fn on_canvas_gesture(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasGestureEvent,
    ) -> bool {
        self.events.push(event);
        self.consume
    }
}

#[test]
fn canvas_gesture_is_delivered_in_slot_local_logical_coordinates() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasGestureApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

    assert!(app.dispatch_canvas_gesture(&AmeEvent::Pan {
        delta_x: 12.0,
        delta_y: -7.0,
        phase: crate::event::TouchPhase::Moved,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasGestureEvent {
            x: 17.0,
            y: 23.0,
            gesture: crate::app::CanvasGestureKind::Pan {
                delta_x: 12.0,
                delta_y: -7.0,
                phase: crate::event::TouchPhase::Moved,
            },
            modifiers: KeyModifiers::default(),
        }]
    );
}

struct RecordingCanvasKeyboardApp {
    keys: Vec<crate::app::CanvasKeyEvent>,
    focus: Vec<bool>,
}

impl App for RecordingCanvasKeyboardApp {
    fn on_canvas_pointer_event(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        event.phase == crate::app::CanvasPointerPhase::Down
    }

    fn on_canvas_focus_changed(&mut self, _canvas_id: &str, focused: bool) {
        self.focus.push(focused);
    }

    fn on_canvas_key_event(&mut self, _canvas_id: &str, event: crate::app::CanvasKeyEvent) -> bool {
        self.keys.push(event);
        true
    }
}

#[test]
fn canvas_pointer_focus_routes_keys_and_clears_when_clicking_outside() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasKeyboardApp {
            keys: Vec::new(),
            focus: Vec::new(),
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    }));
    assert!(app.dispatch_canvas_key(&AmeEvent::Key {
        key: "a".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    }));
    assert_eq!(app.app.keys.len(), 1);
    assert_eq!(app.app.focus, [true]);
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    }));

    assert!(!app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x: 301.0,
        y: 201.0,
    }));
    assert_eq!(
        app.app.focus,
        [true, false],
        "pressing outside every canvas must release canvas keyboard focus"
    );
    assert!(!app.dispatch_canvas_key(&AmeEvent::Key {
        key: "a".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    }));
}

#[test]
fn stylus_canvas_events_preserve_measurements_order_and_capture() {
    struct StylusApp {
        events: Vec<crate::app::CanvasPointerEvent>,
    }
    impl App for StylusApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            self.events.push(event.clone());
            event.phase == crate::app::CanvasPointerPhase::Down
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        StylusApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let x = f64::from(bounds.x) + 17.0;
    let y = f64::from(bounds.y) + 23.0;
    let input = AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Down,
        pointer_id: 42,
        x,
        y,
        button: Some(crate::event::PointerButton::Primary),
        pressure: Some(1.4),
        tilt: Some([0.1, -0.2]),
        coalesced_samples: vec![
            crate::app::CanvasPointerSample {
                x: x - 2.0,
                y: y - 1.0,
                pressure: Some(0.25),
                tilt: Some([0.05, -0.1]),
            },
            crate::app::CanvasPointerSample {
                x: x - 1.0,
                y,
                pressure: Some(0.75),
                tilt: Some([0.08, -0.15]),
            },
        ],
    };
    assert!(app.dispatch_canvas_pointer(&input));

    assert_eq!(app.app.events.len(), 1);
    let delivered = &app.app.events[0];
    assert_eq!(delivered.kind, crate::app::CanvasPointerKind::Stylus);
    assert_eq!(delivered.pointer_id, Some(42));
    assert_eq!(delivered.pressure, Some(1.0));
    assert_eq!(delivered.tilt, Some([0.1, -0.2]));
    assert_eq!(delivered.coalesced_samples.len(), 2);
    assert_eq!(delivered.coalesced_samples[0].x, 15.0);
    assert_eq!(delivered.coalesced_samples[1].pressure, Some(0.75));

    assert!(!app.dispatch_canvas_pointer(&AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Moved,
        pointer_id: 43,
        x,
        y,
        button: None,
        pressure: None,
        tilt: None,
        coalesced_samples: Vec::new(),
    }));
    assert_eq!(
        app.app.events.len(),
        1,
        "another pen must not steal capture"
    );

    assert!(app.dispatch_canvas_pointer(&AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Cancelled,
        pointer_id: 42,
        x,
        y,
        button: None,
        pressure: None,
        tilt: None,
        coalesced_samples: Vec::new(),
    }));
    assert_eq!(app.app.events.len(), 2);
    assert_eq!(
        app.app.events[1].phase,
        crate::app::CanvasPointerPhase::Cancelled
    );
    assert!(app.canvas_pointer_capture.is_none());
}

#[test]
fn canvas_pointer_events_carry_a_consecutive_click_count() {
    struct ClickCountApp {
        counts: Vec<u32>,
    }
    impl App for ClickCountApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            if event.phase == crate::app::CanvasPointerPhase::Down {
                self.counts.push(event.click_count);
            }
            true
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        ClickCountApp { counts: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
    for expected in [1, 2, 3, 1] {
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));
        assert_eq!(
            app.app.counts,
            vec![expected],
            "the {expected}. consecutive click must report click_count {expected}"
        );
        app.app.counts.clear();
    }

    // A nearby quick press continues the cadence; a distant press
    // restarts it at 1.
    app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    });
    app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    });
    assert_eq!(
        app.app.counts,
        vec![2],
        "a nearby quick press continues the cadence"
    );
    app.app.counts.clear();
    app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x: f64::from(bounds.x) + 60.0,
        y: f64::from(bounds.y) + 60.0,
    });
    assert_eq!(
        app.app.counts,
        vec![1],
        "a distant press starts a new click"
    );
}

#[test]
fn canvas_gestures_follow_the_last_touch_position_without_a_pointer() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasGestureApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    // Touch-first platforms never report a mouse pointer position; the
    // last touch location is the gesture anchor instead.
    app.last_touch_position = Some((f64::from(bounds.x) + 9.0, f64::from(bounds.y) + 14.0));
    assert!(app.dispatch_canvas_gesture(&AmeEvent::Pinch {
        delta: 0.25,
        phase: crate::event::TouchPhase::Moved,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasGestureEvent {
            x: 9.0,
            y: 14.0,
            gesture: crate::app::CanvasGestureKind::Pinch {
                delta: 0.25,
                phase: crate::event::TouchPhase::Moved,
            },
            modifiers: KeyModifiers::default(),
        }]
    );
}

#[test]
fn unconsumed_native_gestures_reach_the_app() {
    struct GestureApp {
        events: Vec<AmeEvent>,
    }
    impl App for GestureApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::Pinch { .. }) {
                self.events.push(event.clone());
            }
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        GestureApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.deliver_unconsumed_gesture(&AmeEvent::Pinch {
        delta: -0.5,
        phase: crate::event::TouchPhase::Ended,
    });
    assert!(matches!(
        app.app.events.as_slice(),
        [AmeEvent::Pinch { delta: -0.5, .. }]
    ));
}

#[test]
fn canvas_cursor_preference_wins_over_widget_cursors_while_hovering() {
    use winit::window::CursorIcon;
    struct TrimEdgeApp;
    impl App for TrimEdgeApp {
        fn canvas_cursor(
            &self,
            canvas_id: &str,
            local_x: f64,
            _local_y: f64,
        ) -> Option<CursorIcon> {
            match canvas_id {
                // Position-dependent: only the left trim edge shows the
                // resize cursor, matching on_canvas_pointer_event coords.
                "timeline" if local_x < 24.0 => Some(CursorIcon::EwResize),
                _ => None,
            }
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        TrimEdgeApp,
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "timeline");
    let slot_x = f64::from(bounds.x);

    assert_eq!(
        app.cursor_for_pointer(slot_x + 10.0, f64::from(bounds.y) + 10.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "the trim edge must show the host-declared cursor"
    );
    assert_ne!(
        app.cursor_for_pointer(slot_x + 60.0, f64::from(bounds.y) + 10.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "inside the canvas but off the trim edge the widget cursor applies"
    );
    assert_ne!(
        app.cursor_for_pointer(0.0, 0.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "outside the canvas the widget cursor applies"
    );
}

#[test]
fn table_fold_keyboard_fold_toggle_fires_with_row_key() {
    let source = r#"
app FoldApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: false },
    { id: 2, name: "Leaf", depth: 1, has_children: false, expanded: true }
  ];
  action toggle_row {}
  action select_row {}
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row, selection: rows, select_action: select_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let runtime = crate::lang::compile("fold_app.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("lowers to a tree");
    let view = crate::view::View::EmbeddedTree(tree);
    let built = view.build().expect("embedded tree builds");
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    let mut states = context.view_state_store();
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 400,
                height: 220,
            },
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("draws");
    // Paint order: the fold disclosure button paints before the row text, so
    // moving focus twice reaches the row's SelectionItem focus target.
    // The SelectionItem wrapper is the first focus target painted for the
    // row (its child Button is second), so the first move lands on the row.
    assert!(app.widgets.move_focus(false));
    let focused = app
        .widgets
        .focused_selection_bounds()
        .map(|bounds| bounds.0);
    assert!(focused.is_some(), "Table fold row is keyboard-focusable");
    let (_, action_id, key) = app
        .focused_table_fold_action("Named(ArrowRight)")
        .expect("fold toggle available on the focused row");
    assert_eq!(action_id, "toggle_row");
    assert_eq!(key, "1");
}
