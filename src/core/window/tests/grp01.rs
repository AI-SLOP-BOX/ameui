use super::*;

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
fn trailing_enter_right_after_ime_commit_is_suppressed() {
    let now = std::time::Instant::now();
    assert!(!ime_commit_recently_suppressed(None, now));
    assert!(ime_commit_recently_suppressed(Some(now), now));
    assert!(ime_commit_recently_suppressed(
        Some(now),
        now + std::time::Duration::from_millis(IME_COMMIT_ENTER_GUARD_MS),
    ));
    assert!(!ime_commit_recently_suppressed(
        Some(now),
        now + std::time::Duration::from_millis(IME_COMMIT_ENTER_GUARD_MS + 1),
    ));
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
    assert!(host.get_rtf().is_err());
    assert!(host.set_rtf("{\\rtf1 x}".to_owned()).is_err());
}

#[test]
fn clipboard_rtf_access_round_trips_through_memory_host() {
    let mut clipboard = MemoryClipboard::default();
    assert_eq!(clipboard.get_rtf().unwrap(), None);
    clipboard
        .set_rtf("{\\rtf1\\ansi Hello}".to_owned())
        .expect("memory host stores rtf");
    assert_eq!(
        clipboard.get_rtf().unwrap().as_deref(),
        Some("{\\rtf1\\ansi Hello}")
    );
    assert!(
        !clipboard
            .get_html()
            .unwrap()
            .is_some_and(|h| h.contains("rtf"))
    );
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
    assert_eq!(
        clipboard_command(
            "c",
            KeyModifiers {
                control: true,
                shift: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Linux,
        ),
        None,
        "Shift+Ctrl+C is not a plain clipboard copy"
    );
    assert_eq!(
        clipboard_command(
            "v",
            KeyModifiers {
                control: true,
                super_key: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Linux,
        ),
        None,
        "extra primary-side modifiers must not trigger paste"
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
        rtf: None,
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
fn read_only_text_area_copies_through_the_clipboard_shortcut() {
    let context = StateContext::default();
    let built = View::TextArea(
        crate::view::TextAreaView::new("read only selection", "Log").read_only(true),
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
        .set_focused_text_field(Some(built.tree.root.identity.clone()));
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
    assert!(app.handle_clipboard_shortcut("c", primary));
    assert_eq!(
        app.clipboard
            .as_mut()
            .unwrap()
            .get_text()
            .unwrap()
            .as_deref(),
        Some("read only selection")
    );
}
