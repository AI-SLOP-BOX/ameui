use super::*;

pub fn apply_to_window(command: &WindowCommand, window: &Window) -> bool {
    match command {
        WindowCommand::MoveToPhysical { x, y, .. } => {
            let (x, y) = clamp_position_for_window(window, *x, *y);
            window.set_outer_position(PhysicalPosition::new(x, y));
            true
        }
        WindowCommand::SetBounds {
            x,
            y,
            width,
            height,
            ..
        } => {
            let scale = crate::core::window::valid_scale_factor(window.scale_factor());
            let mut monitors: Vec<(i32, i32, u32, u32, f64)> = window
                .available_monitors()
                .map(|monitor| {
                    let p = monitor.position();
                    let s = monitor.size();
                    (
                        p.x,
                        p.y,
                        s.width,
                        s.height,
                        crate::core::window::valid_scale_factor(monitor.scale_factor()),
                    )
                })
                .collect();
            if monitors.is_empty()
                && let Some(monitor) = window
                    .current_monitor()
                    .or_else(|| window.primary_monitor())
            {
                let p = monitor.position();
                let s = monitor.size();
                monitors.push((
                    p.x,
                    p.y,
                    s.width,
                    s.height,
                    crate::core::window::valid_scale_factor(monitor.scale_factor()),
                ));
            }
            let Some((cx, cy, cw, ch)) =
                clamp_bounds_to_monitors(*x, *y, *width, *height, &monitors, scale, 1.0, 1.0)
            else {
                return false;
            };
            window.set_outer_position(PhysicalPosition::new(cx, cy));
            let _ = window.request_inner_size(LogicalSize::new(cw, ch));
            true
        }
        WindowCommand::Center { .. } => {
            let Some(monitor) = window
                .current_monitor()
                .or_else(|| window.primary_monitor())
            else {
                return false;
            };
            let origin = monitor.position();
            let area = monitor.size();
            let outer = window.outer_size();
            let (x, y) = center_position_in(
                origin.x,
                origin.y,
                area.width,
                area.height,
                outer.width,
                outer.height,
            );
            window.set_outer_position(PhysicalPosition::new(x, y));
            true
        }
        WindowCommand::SetFullscreen { fullscreen, .. } => {
            window
                .set_fullscreen(fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
            true
        }
        WindowCommand::SetMaximized { maximized, .. } => {
            window.set_maximized(*maximized);
            true
        }
        WindowCommand::SetMinimized { minimized, .. } => {
            window.set_minimized(*minimized);
            true
        }
        WindowCommand::SetIcon { icon, .. } => {
            let winit_icon = icon.as_ref().and_then(|i| i.to_winit_icon().ok());
            window.set_window_icon(winit_icon);
            true
        }
        WindowCommand::SetProgress { .. }
        | WindowCommand::SetBadgeLabel { .. }
        | WindowCommand::SetRepresentedFile { .. } => false,
        WindowCommand::SetAlwaysOnTop { always_on_top, .. } => {
            window.set_window_level(if *always_on_top {
                winit::window::WindowLevel::AlwaysOnTop
            } else {
                winit::window::WindowLevel::Normal
            });
            true
        }
        WindowCommand::SetCursorHittest { hittest, .. } => {
            use crate::platform::cursor_hittest::CursorHittestBackend;
            crate::platform::winit_adapter::WinitWindowAdapter::new(window)
                .set_ignore_cursor_events(!*hittest)
                .is_ok()
        }
        WindowCommand::SetCursorVisible { visible, .. } => {
            window.set_cursor_visible(*visible);
            true
        }
        WindowCommand::SetResizeIncrements { increments, .. } => {
            window
                .set_resize_increments(increments.map(|(w, h)| winit::dpi::LogicalSize::new(w, h)));
            true
        }
        WindowCommand::SetEnabledButtons { buttons, .. } => {
            window.set_enabled_buttons(*buttons);
            true
        }
        WindowCommand::SetSkipTaskbar { skip, .. } => {
            let _ = crate::platform::set_skip_taskbar(*skip);
            #[cfg(target_os = "windows")]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_skip_taskbar(*skip);
                true
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = skip;
                false
            }
        }
        _ => false,
    }
}

/// Applies a command to the window registered under its key. Exposed so a
/// host's own multi-window event loop can route commands through the same
/// implementation Ame uses for its primary window.
pub fn apply_registered_command(command: WindowCommand) -> bool {
    let (key, label) = match &command {
        WindowCommand::MoveToPhysical { key, x, y } => {
            (key.clone(), format!("MoveToPhysical {key} -> ({x}, {y})"))
        }
        WindowCommand::SetBounds {
            key,
            x,
            y,
            width,
            height,
        } => (
            key.clone(),
            format!("SetBounds {key} -> ({x}, {y}, {width}x{height})"),
        ),
        WindowCommand::Center { key } => (key.clone(), format!("Center {key}")),
        WindowCommand::SetFullscreen { key, fullscreen } => {
            (key.clone(), format!("SetFullscreen {key} -> {fullscreen}"))
        }
        WindowCommand::SetMaximized { key, maximized } => {
            (key.clone(), format!("SetMaximized {key} -> {maximized}"))
        }
        WindowCommand::SetMinimized { key, minimized } => {
            (key.clone(), format!("SetMinimized {key} -> {minimized}"))
        }
        WindowCommand::SetIcon { key, .. } => (key.clone(), format!("SetIcon {key}")),
        WindowCommand::SetProgress {
            key,
            fraction,
            state,
        } => (
            key.clone(),
            format!("SetProgress {key} -> {fraction:?} ({state:?})"),
        ),
        WindowCommand::SetBadgeLabel { key, label } => {
            (key.clone(), format!("SetBadgeLabel {key} -> {label:?}"))
        }
        WindowCommand::SetRepresentedFile { key, path } => {
            (key.clone(), format!("SetRepresentedFile {key} -> {path:?}"))
        }
        WindowCommand::SetAlwaysOnTop { key, always_on_top } => (
            key.clone(),
            format!("SetAlwaysOnTop {key} -> {always_on_top}"),
        ),
        WindowCommand::SetCursorHittest { key, hittest } => {
            (key.clone(), format!("SetCursorHittest {key} -> {hittest}"))
        }
        WindowCommand::SetCursorVisible { key, visible } => {
            (key.clone(), format!("SetCursorVisible {key} -> {visible}"))
        }
        WindowCommand::SetResizeIncrements { key, increments } => (
            key.clone(),
            format!("SetResizeIncrements {key} -> {increments:?}"),
        ),
        WindowCommand::SetEnabledButtons { key, buttons } => (
            key.clone(),
            format!("SetEnabledButtons {key} -> {buttons:?}"),
        ),
        WindowCommand::SetSkipTaskbar { key, skip } => {
            (key.clone(), format!("SetSkipTaskbar {key} -> {skip}"))
        }
        _ => return false,
    };
    let window = native_windows()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .get(&key)
        .cloned();
    let applied = window.is_some_and(|window| apply_to_window(&command, &window));
    if std::env::var_os("AME_DEBUG_KEYS").is_some() {
        eprintln!("AME_WINDOW_COMMAND: {label} applied={applied}");
    }
    applied
}
