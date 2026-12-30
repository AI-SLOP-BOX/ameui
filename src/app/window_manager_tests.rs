use super::{
    PRIMARY_WINDOW_KEY, WindowCommand, WindowManager, center_position, center_position_in,
};
use std::sync::{Arc, Mutex};

#[test]
fn manager_queues_window_open_close_and_message_requests() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.open("  "));
    assert!(!manager.close(""));
    assert!(!manager.open_at_physical(" ", 10, 20));
    assert!(manager.open("inspector"));
    assert!(!manager.open_modal_child("main", "main"));
    assert!(manager.open_modal_child("main", "confirm"));
    assert!(manager.open_at_physical("floating", 640, 240));
    assert!(manager.close("inspector"));
    assert!(!manager.send_to_window("", "refresh"));
    assert!(manager.send_to_window("inspector", "dock.layout.updated"));
    let commands = commands.lock().unwrap();
    assert!(matches!(&commands[0], WindowCommand::Open(key) if key == "inspector"));
    assert!(
        matches!(&commands[1], WindowCommand::OpenModalChild { parent, key }
        if parent == "main" && key == "confirm")
    );
    assert!(
        matches!(&commands[2], WindowCommand::OpenAtPhysical { key, x: 640, y: 240 }
        if key == "floating")
    );
    assert!(matches!(&commands[3], WindowCommand::Close(key) if key == "inspector"));
    assert!(
        matches!(&commands[4], WindowCommand::SendMessage { key, message }
        if key == "inspector" && message == "dock.layout.updated")
    );
}

#[test]
fn manager_emits_explicit_move_and_center_commands() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.move_to_physical(" ", 1, 2));
    assert!(!manager.center(""));
    assert!(manager.move_to_physical("floating", 120, 80));
    assert!(manager.center(PRIMARY_WINDOW_KEY));
    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 2);
    assert!(
        matches!(&commands[0], WindowCommand::MoveToPhysical { key, x: 120, y: 80 }
        if key == "floating")
    );
    assert!(matches!(&commands[1], WindowCommand::Center { key } if key == PRIMARY_WINDOW_KEY));
}

#[test]
fn center_position_centers_and_clamps_without_a_gui() {
    assert_eq!(center_position(400, 300, 1000, 800), (300, 250));
    // Odd spare space floors rather than overflowing the far edge.
    assert_eq!(center_position(401, 301, 1000, 801), (299, 250));
    // Oversized windows collapse to the origin instead of going negative.
    assert_eq!(center_position(1200, 900, 800, 600), (0, 0));
    assert_eq!(center_position(0, 0, 0, 0), (0, 0));
    assert_eq!(center_position(0, 0, 100, 100), (50, 50));
}

#[test]
fn center_position_in_honors_multi_monitor_origins() {
    assert_eq!(center_position_in(100, 50, 900, 700, 300, 200), (400, 300));
    // A monitor to the left of the primary one has a negative origin.
    assert_eq!(
        center_position_in(-1920, 0, 1920, 1080, 960, 540),
        (-1440, 270)
    );
    // Clamping still applies relative to that monitor's origin.
    assert_eq!(
        center_position_in(-1920, -200, 1920, 1080, 2400, 1200),
        (-1920, -200)
    );
}

#[test]
fn manager_publishes_a_sorted_snapshot_of_open_window_keys() {
    let manager = WindowManager::new(|_| true);
    manager.publish_open_keys([
        "inspector".to_owned(),
        "main".to_owned(),
        "inspector".to_owned(),
    ]);
    assert_eq!(manager.open_window_keys(), ["inspector", "main"]);
    assert!(manager.is_open("main"));
    assert!(!manager.is_open("missing"));
    manager.publish_focused_key(Some("main".to_owned()));
    assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

    manager.publish_open_keys(["main".to_owned()]);
    assert!(!manager.is_open("inspector"));
    assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

    manager.publish_open_keys(["inspector".to_owned()]);
    assert!(manager.is_open("inspector"));
    assert_eq!(
        manager.focused_window_key(),
        None,
        "closing the focused window must not leave a stale focus key"
    );
    manager.publish_focused_key(Some("missing".to_owned()));
    assert_eq!(manager.focused_window_key(), None);

    manager.publish_open_keys([]);
    assert_eq!(manager.focused_window_key(), None);
}

#[test]
fn manager_emits_fullscreen_maximize_and_minimize_commands() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_fullscreen(" ", true));
    assert!(!manager.set_maximized("", true));
    assert!(!manager.set_minimized("  ", true));
    assert!(manager.set_fullscreen(PRIMARY_WINDOW_KEY, true));
    assert!(manager.set_maximized(PRIMARY_WINDOW_KEY, true));
    assert!(manager.set_minimized(PRIMARY_WINDOW_KEY, false));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetFullscreen { key, fullscreen: true } if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetMaximized { key, maximized: true } if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &commands[2],
        WindowCommand::SetMinimized { key, minimized: false } if key == PRIMARY_WINDOW_KEY
    ));
}

#[test]
fn manager_emits_icon_and_progress_commands_with_clamped_fraction() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    let icon = crate::app::WindowIcon::new(vec![255, 0, 0, 255], 1, 1).expect("1x1 icon");
    assert!(manager.set_icon(PRIMARY_WINDOW_KEY, Some(icon.clone())));
    assert!(manager.set_progress(
        PRIMARY_WINDOW_KEY,
        Some(1.5),
        super::TaskbarProgressState::Normal
    ));
    assert!(manager.set_progress(PRIMARY_WINDOW_KEY, None, super::TaskbarProgressState::None));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetIcon { key, icon: Some(i) } if key == PRIMARY_WINDOW_KEY && i == &icon
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetProgress { key, fraction: Some(f), state: super::TaskbarProgressState::Normal }
            if key == PRIMARY_WINDOW_KEY && (*f - 1.0).abs() < 1e-9
    ));
    assert!(matches!(
        &commands[2],
        WindowCommand::SetProgress { key, fraction: None, state: super::TaskbarProgressState::None }
            if key == PRIMARY_WINDOW_KEY
    ));
}

#[test]
fn set_always_on_top_emits_window_command() {
    let commands = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&commands);
    let manager = WindowManager::new(move |cmd| {
        sink.lock().unwrap().push(cmd);
        true
    });
    assert!(manager.set_always_on_top(true));
    assert!(manager.set_window_always_on_top("pip", false));
    let recorded = commands.lock().unwrap();
    assert!(matches!(
        &recorded[0],
        WindowCommand::SetAlwaysOnTop { key, always_on_top: true } if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &recorded[1],
        WindowCommand::SetAlwaysOnTop { key, always_on_top: false } if key == "pip"
    ));
}

#[test]
fn window_manager_queues_show_primary_and_hide_to_tray() {
    let commands = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&commands);
    let manager = WindowManager::new(move |cmd| {
        sink.lock().unwrap().push(cmd);
        true
    });
    assert!(manager.show_primary());
    assert!(manager.hide_to_tray());
    let recorded = commands.lock().unwrap();
    assert!(matches!(recorded[0], WindowCommand::ShowPrimary));
    assert!(matches!(recorded[1], WindowCommand::HideToTray));
}

#[test]
fn set_cursor_hittest_emits_window_command() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&commands);
    let manager = WindowManager::new(move |cmd| {
        sink.lock().unwrap().push(cmd);
        true
    });

    assert!(!manager.set_cursor_hittest("  ", false));
    assert!(manager.set_cursor_hittest("overlay", false));
    assert!(manager.set_cursor_hittest(PRIMARY_WINDOW_KEY, true));

    let recorded = commands.lock().unwrap();
    assert_eq!(recorded.len(), 2);
    assert!(matches!(
        &recorded[0],
        WindowCommand::SetCursorHittest { key, hittest: false } if key == "overlay"
    ));
    assert!(matches!(
        &recorded[1],
        WindowCommand::SetCursorHittest { key, hittest: true } if key == PRIMARY_WINDOW_KEY
    ));
}

#[test]
fn manager_normalizes_and_emits_badge_label_and_represented_file() {
    use std::path::PathBuf;

    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_badge_label(" ", Some("5".to_owned())));
    assert!(!manager.set_represented_file("", Some(PathBuf::from("/tmp/doc.ame"))));
    assert!(manager.set_badge_label(PRIMARY_WINDOW_KEY, Some(" 12 ".to_owned())));
    assert!(manager.set_badge_label(PRIMARY_WINDOW_KEY, Some("   ".to_owned())));
    assert!(manager.set_represented_file(
        PRIMARY_WINDOW_KEY,
        Some(PathBuf::from("/Users/demo/Notes.ame")),
    ));
    assert!(manager.set_represented_file(PRIMARY_WINDOW_KEY, Some(PathBuf::new())));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 4);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetBadgeLabel { key, label: Some(label) }
            if key == PRIMARY_WINDOW_KEY && label == "12"
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetBadgeLabel { key, label: None } if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &commands[2],
        WindowCommand::SetRepresentedFile { key, path: Some(path) }
            if key == PRIMARY_WINDOW_KEY && path == &PathBuf::from("/Users/demo/Notes.ame")
    ));
    assert!(matches!(
        &commands[3],
        WindowCommand::SetRepresentedFile { key, path: None } if key == PRIMARY_WINDOW_KEY
    ));
}

#[test]
fn cursor_visible_commands_target_primary_and_named_windows() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_window_cursor_visible(" ", false));
    assert!(manager.set_cursor_visible(false));
    assert!(manager.set_window_cursor_visible("player", true));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 2);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetCursorVisible { key, visible: false }
            if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetCursorVisible { key, visible: true } if key == "player"
    ));
}

#[test]
fn resize_increments_commands_sanitize_and_target_windows() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_window_resize_increments(" ", Some((8.0, 16.0))));
    assert!(manager.set_resize_increments(Some((8.0, 16.0))));
    assert!(manager.set_window_resize_increments("term", Some((0.0, 16.0))));
    assert!(manager.set_window_resize_increments("term", Some((f32::NAN, 16.0))));
    assert!(manager.set_resize_increments(None));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 4);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetResizeIncrements {
            key,
            increments: Some((w, h)),
        } if key == PRIMARY_WINDOW_KEY && (*w - 8.0).abs() < 1e-6 && (*h - 16.0).abs() < 1e-6
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetResizeIncrements { key, increments: None } if key == "term"
    ));
    assert!(matches!(
        &commands[2],
        WindowCommand::SetResizeIncrements { key, increments: None } if key == "term"
    ));
    assert!(matches!(
        &commands[3],
        WindowCommand::SetResizeIncrements { key, increments: None } if key == PRIMARY_WINDOW_KEY
    ));
}

#[test]
fn enabled_buttons_commands_target_primary_and_named_windows() {
    use winit::window::WindowButtons;

    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    let dialog_buttons = WindowButtons::CLOSE;
    let inspector_buttons = WindowButtons::CLOSE | WindowButtons::MINIMIZE;
    assert!(!manager.set_window_enabled_buttons(" ", dialog_buttons));
    assert!(manager.set_enabled_buttons(dialog_buttons));
    assert!(manager.set_window_enabled_buttons("inspector", inspector_buttons));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 2);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetEnabledButtons { key, buttons }
            if key == PRIMARY_WINDOW_KEY && *buttons == dialog_buttons
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetEnabledButtons { key, buttons }
            if key == "inspector" && *buttons == inspector_buttons
    ));
}

#[test]
fn skip_taskbar_commands_target_primary_and_named_windows() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_window_skip_taskbar(" ", true));
    assert!(manager.set_skip_taskbar(true));
    assert!(manager.set_window_skip_taskbar("tray_popup", true));
    assert!(manager.set_window_skip_taskbar("tray_popup", false));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetSkipTaskbar { key, skip: true } if key == PRIMARY_WINDOW_KEY
    ));
    assert!(matches!(
        &commands[1],
        WindowCommand::SetSkipTaskbar { key, skip: true } if key == "tray_popup"
    ));
    assert!(matches!(
        &commands[2],
        WindowCommand::SetSkipTaskbar { key, skip: false } if key == "tray_popup"
    ));
}

#[test]
fn set_window_bounds_validates_and_emits_bounds_command() {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let manager = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });

    assert!(!manager.set_window_bounds(" ", 10, 20, 800.0, 600.0));
    assert!(!manager.set_window_bounds("inspector", 10, 20, 0.0, 600.0));
    assert!(!manager.set_window_bounds("inspector", 10, 20, 800.0, f64::NAN));
    assert!(manager.set_window_bounds("inspector", 120, 80, 800.0, 600.0));

    let commands = commands.lock().unwrap();
    assert_eq!(commands.len(), 1);
    assert!(matches!(
        &commands[0],
        WindowCommand::SetBounds {
            key,
            x: 120,
            y: 80,
            width,
            height,
        } if key == "inspector" && *width == 800.0 && *height == 600.0
    ));
}

#[test]
fn set_window_bounds_clamps_to_selected_monitor_and_rejects_invalid_size() {
    let monitors = [
        (0, 0, 1920, 1080, 1.0),
        (-1280, 0, 1280, 1024, 1.0),
    ];
    assert_eq!(
        super::clamp_bounds_to_monitors(2000, 900, 800.0, 600.0, &monitors, 1.0, 1.0, 1.0),
        Some((1120, 480, 800.0, 600.0))
    );
    assert_eq!(
        super::clamp_bounds_to_monitors(-1200, 900, 800.0, 600.0, &monitors, 1.0, 1.0, 1.0),
        Some((-1200, 424, 800.0, 600.0))
    );
    assert_eq!(
        super::clamp_bounds_to_monitors(100, 100, 5000.0, 600.0, &monitors, 1.0, 1.0, 1.0),
        Some((0, 100, 1920.0, 600.0))
    );
    assert_eq!(
        super::clamp_bounds_to_monitors(100, 100, 1000.0, 600.0, &monitors, 2.0, 1.0, 1.0),
        Some((0, 0, 960.0, 540.0))
    );
    assert_eq!(
        super::clamp_bounds_to_monitors(0, 0, 0.0, 600.0, &monitors, 1.0, 1.0, 1.0),
        None
    );
    assert_eq!(
        super::clamp_bounds_to_monitors(0, 0, 800.0, f64::NAN, &monitors, 1.0, 1.0, 1.0),
        None
    );
}

#[test]
fn window_geometry_returns_none_for_unknown_window() {
    let manager = WindowManager::new(|_| true);
    assert!(manager.window_geometry("missing-window-2450").is_none());
}
