use super::*;
use crate::view::{ButtonView, CheckboxView, TextFieldView, View};

#[test]
fn named_actions_become_stable_serializable_host_events() {
    let tree = View::VStack(vec![
        View::Button(ButtonView::new("Save").action_id("document.save")),
        View::Checkbox(CheckboxView::new("Sync", false).action_id("settings.sync.changed")),
        View::TextField(
            TextFieldView::new("Draft", "Title")
                .change_action_id("document.title.changed")
                .submit_action_id("document.title.submit"),
        ),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let tree: crate::view::ViewTree =
        serde_json::from_str(&serde_json::to_string(&tree).unwrap()).unwrap();
    let button = &tree.root.children[0];
    let checkbox = &tree.root.children[1];
    let field = &tree.root.children[2];

    let pressed = action_invoked(&tree, button.id, ActionKind::ButtonPress, None).unwrap();
    assert_eq!(
        pressed,
        AmeEvent::ActionInvoked {
            target: button.id,
            action_id: "document.save".to_owned(),
            value: None,
        }
    );
    let toggled = action_invoked(
        &tree,
        checkbox.id,
        ActionKind::CheckboxChange,
        Some(ActionValue::Checked(true)),
    )
    .unwrap();
    assert_eq!(
        toggled,
        AmeEvent::ActionInvoked {
            target: checkbox.id,
            action_id: "settings.sync.changed".to_owned(),
            value: Some(ActionValue::Checked(true)),
        }
    );
    assert_eq!(
        serde_json::to_value(toggled).unwrap()["data"]["value"],
        true
    );
    let changed = action_invoked(
        &tree,
        field.id,
        ActionKind::TextChange,
        Some(ActionValue::Text("日本語入力".to_owned())),
    )
    .unwrap();
    assert_eq!(
        changed,
        AmeEvent::ActionInvoked {
            target: field.id,
            action_id: "document.title.changed".to_owned(),
            value: Some(ActionValue::Text("日本語入力".to_owned())),
        }
    );
    let submitted = action_invoked(
        &tree,
        field.id,
        ActionKind::TextSubmit,
        Some(ActionValue::Text("日本語入力".to_owned())),
    )
    .unwrap();
    let serialized = serde_json::to_value(submitted).unwrap();
    assert_eq!(serialized["type"], "action_invoked");
    assert_eq!(serialized["data"]["action_id"], "document.title.submit");
    assert_eq!(serialized["data"]["value"], "日本語入力");
    let serialized_button = serde_json::to_value(pressed).unwrap();
    assert!(serialized_button["data"].get("value").is_none());
    assert!(action_invoked(&tree, button.id, ActionKind::TextChange, None).is_none());
}

#[test]
fn clipboard_failures_are_serializable_application_events() {
    let event = AmeEvent::ClipboardFailed {
        operation: ClipboardOperation::Paste,
        message: "clipboard unavailable".to_owned(),
    };
    let encoded = serde_json::to_value(&event).expect("event serializes");
    assert_eq!(encoded["type"], "clipboard_failed");
    assert_eq!(encoded["data"]["operation"], "paste");
    assert_eq!(
        serde_json::from_value::<AmeEvent>(encoded).expect("event deserializes"),
        event
    );
}

#[test]
fn deep_link_event_is_serializable() {
    let link = crate::deep_link::parse_ame_deep_link("ame://oauth/cb?code=42#done").unwrap();
    let event = AmeEvent::DeepLink(link.clone());
    let encoded = serde_json::to_value(&event).expect("deep link event serializes");
    assert_eq!(encoded["type"], "deep_link");
    assert_eq!(encoded["data"]["host"], "oauth");
    assert_eq!(
        serde_json::from_value::<AmeEvent>(encoded).expect("deep link event deserializes"),
        event
    );
}

#[test]
fn modifiers_map_to_selection_modes_and_are_serializable() {
    use crate::platform::DesktopPlatform;
    assert_eq!(
        SelectionMode::for_modifiers(KeyModifiers::default(), DesktopPlatform::MacOs),
        SelectionMode::Replace
    );
    assert_eq!(
        SelectionMode::for_modifiers(KeyModifiers::ctrl(), DesktopPlatform::Linux),
        SelectionMode::Toggle
    );
    let cmd = KeyModifiers {
        super_key: true,
        ..KeyModifiers::default()
    };
    assert_eq!(
        SelectionMode::for_modifiers(cmd, DesktopPlatform::MacOs),
        SelectionMode::Toggle
    );
    assert_eq!(
        SelectionMode::for_modifiers(KeyModifiers::shift(), DesktopPlatform::MacOs),
        SelectionMode::Extend
    );
    let shift_cmd = KeyModifiers {
        shift: true,
        super_key: true,
        ..KeyModifiers::default()
    };
    assert_eq!(
        SelectionMode::for_modifiers(shift_cmd, DesktopPlatform::MacOs),
        SelectionMode::Extend
    );
    let value = ActionValue::Selection {
        group: "layers".to_owned(),
        key: "l3".to_owned(),
        mode: SelectionMode::Extend,
        anchor_key: Some("l1".to_owned()),
    };
    let json = serde_json::to_value(&value).expect("selection value serializes");
    assert_eq!(json["mode"], "extend");
    assert_eq!(json["anchor_key"], "l1");
    assert_eq!(
        serde_json::from_value::<ActionValue>(json).expect("selection value deserializes"),
        value
    );
}

#[test]
fn ime_preedit_and_commit_preserve_japanese_text_and_cursor_range() {
    let preedit = WindowEvent::Ime(Ime::Preedit("にほん".to_owned(), Some((3, 6))));
    assert_eq!(
        translate_with_ime(&preedit, None, true),
        Some(AmeEvent::ImePreedit {
            text: "にほん".to_owned(),
            cursor_range: Some((3, 6)),
        })
    );
    let commit = WindowEvent::Ime(Ime::Commit("日本語".to_owned()));
    assert_eq!(
        translate_with_ime(&commit, None, true),
        Some(AmeEvent::ImeCommit("日本語".to_owned()))
    );
    assert_eq!(
        translate(&WindowEvent::Ime(Ime::Enabled), None),
        None,
        "IME lifecycle events stay private to the window runtime"
    );
}

#[test]
fn named_backspace_and_delete_with_control_text_never_become_text_input() {
    use winit::keyboard::{Key, NamedKey};
    let plain = KeyModifiers::default();
    assert!(!should_emit_text_input(
        &Key::Named(NamedKey::Backspace),
        "\u{8}",
        false,
        plain
    ));
    assert!(!should_emit_text_input(
        &Key::Named(NamedKey::Delete),
        "\u{7f}",
        false,
        plain
    ));
    assert!(!should_emit_text_input(
        &Key::Named(NamedKey::Space),
        " ",
        false,
        plain
    ));
    assert!(!should_emit_text_input(
        &Key::Character("\u{7f}".into()),
        "\u{7f}",
        false,
        plain
    ));
    assert!(should_emit_text_input(
        &Key::Character("a".into()),
        "a",
        false,
        plain
    ));
    assert!(!should_emit_text_input(
        &Key::Character("a".into()),
        "a",
        true,
        plain
    ));
}

#[test]
fn altgr_printable_text_becomes_text_input_while_plain_ctrl_does_not() {
    use winit::keyboard::Key;
    let ctrl_only = KeyModifiers {
        control: true,
        ..Default::default()
    };
    let altgr = KeyModifiers {
        control: true,
        alt: true,
        ..Default::default()
    };
    let cmd_alt = KeyModifiers {
        super_key: true,
        alt: true,
        ..Default::default()
    };
    assert!(!should_emit_text_input(
        &Key::Character("c".into()),
        "c",
        false,
        ctrl_only
    ));
    assert!(should_emit_text_input(
        &Key::Character("@".into()),
        "@",
        false,
        altgr
    ));
    assert!(!should_emit_text_input(
        &Key::Character("c".into()),
        "c",
        false,
        cmd_alt
    ));
}

#[test]
fn synthetic_key_press_is_ignored_while_release_and_real_press_are_not() {
    use super::winit_translate::is_synthetic_key_press;
    use winit::event::ElementState;
    assert!(is_synthetic_key_press(true, ElementState::Pressed));
    assert!(!is_synthetic_key_press(true, ElementState::Released));
    assert!(!is_synthetic_key_press(false, ElementState::Pressed));
    assert!(!is_synthetic_key_press(false, ElementState::Released));
}

#[test]
fn dead_key_does_not_emit_text_input() {
    use winit::keyboard::Key;
    assert!(!should_emit_text_input(
        &Key::Dead(Some('^')),
        "^",
        false,
        KeyModifiers::default()
    ));
    assert!(!should_emit_text_input(
        &Key::Dead(None),
        "`",
        false,
        KeyModifiers::default()
    ));
}

#[test]
fn mouse_release_without_pointer_position_still_emits_pointer_up() {
    use winit::event::{ElementState, MouseButton, WindowEvent};
    let device_id = winit::event::DeviceId::dummy();
    let press = WindowEvent::MouseInput {
        device_id,
        state: ElementState::Pressed,
        button: MouseButton::Left,
    };
    let release = WindowEvent::MouseInput {
        device_id,
        state: ElementState::Released,
        button: MouseButton::Left,
    };
    assert_eq!(translate(&press, None), None);
    assert_eq!(
        translate(&release, None),
        Some(AmeEvent::PointerUp {
            button: PointerButton::Primary,
            x: 0.0,
            y: 0.0,
        })
    );
}

#[test]
fn non_finite_mouse_wheel_is_ignored() {
    use winit::dpi::PhysicalPosition;
    use winit::event::{MouseScrollDelta, TouchPhase, WindowEvent};
    let device_id = winit::event::DeviceId::dummy();
    let wheel = WindowEvent::MouseWheel {
        device_id,
        delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::NAN, 12.0)),
        phase: TouchPhase::Moved,
    };
    assert_eq!(translate(&wheel, Some((10.0, 10.0))), None);
}

#[test]
fn shortcut_parse_accepts_literal_plus_key() {
    let ctrl_plus = Shortcut::parse("Ctrl++").expect("Ctrl++ parses");
    assert_eq!(ctrl_plus.key, "+");
    assert!(ctrl_plus.modifiers.control);

    let plus = Shortcut::parse("+").expect("literal plus parses");
    assert_eq!(plus.key, "+");
    assert_eq!(plus.modifiers, KeyModifiers::default());
}

#[test]
fn shortcut_matches_named_event_keys_and_shifted_character_case() {
    let ctrl = KeyModifiers {
        control: true,
        ..KeyModifiers::default()
    };
    let enter = Shortcut::parse("Ctrl+Enter").expect("Ctrl+Enter parses");
    assert!(enter.matches("Named(Enter)", ctrl));

    let f1 = Shortcut::parse("F1").expect("F1 parses");
    assert!(f1.matches("Named(F1)", KeyModifiers::default()));

    let shift_k = Shortcut::parse("Shift+K").expect("Shift+K parses");
    assert!(shift_k.matches("K", KeyModifiers::shift()));
}
