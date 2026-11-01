//! Window geometry, platform event conversion, and recovery helpers.

use super::*;

pub(super) fn render_failure_frame(
    context: &RenderContext,
    surface: &mut RenderSurface<'static>,
    engine: &mut Engine,
    message: &str,
) {
    eprintln!("Ame UI frame failed: {message}");
    let width = f64::from(surface.config.width);
    let height = f64::from(surface.config.height);
    let mut scene = Scene::new();
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgb8(20, 21, 23),
        None,
        &Rect::new(0.0, 0.0, width, height),
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgb8(220, 72, 42),
        None,
        &Rect::new(0.0, 0.0, width, 4.0_f64.min(height)),
    );
    if let Err(error) = engine.render(context, surface, &scene, Color::from_rgb8(20, 21, 23)) {
        eprintln!("Ame UI could not draw its error frame: {error}");
    }
}

pub(super) fn next_resize_redraw(last_frame: Option<Instant>, now: Instant) -> Instant {
    // Keep live resizing responsive on 60 Hz displays while still collapsing
    // the much higher frequency stream of native resize notifications.
    const RESIZE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
    last_frame.map_or(now, |last| last + RESIZE_FRAME_INTERVAL)
}

pub(super) fn surface_retry_deadline(now: Instant) -> Instant {
    now + std::time::Duration::from_millis(16)
}

#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(super) fn validate_system_tray_config(
    config: &crate::app::SystemTrayConfig,
) -> Result<(), String> {
    if config.tooltip.trim().is_empty() {
        return Err("system-tray tooltip cannot be empty".to_owned());
    }
    let byte_count = config
        .icon_width
        .checked_mul(config.icon_height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "system-tray icon dimensions overflow".to_owned())?;
    if config.icon_width == 0
        || config.icon_height == 0
        || config.icon_width > 512
        || config.icon_height > 512
        || config.icon_rgba.len() != byte_count as usize
    {
        return Err(
            "system-tray icon must be 1..512 pixels with exactly width * height * 4 RGBA bytes"
                .to_owned(),
        );
    }
    if config.items.len() > 64 {
        return Err("system-tray menus are limited to 64 items".to_owned());
    }
    let mut ids = std::collections::HashSet::new();
    for item in &config.items {
        if item.id.trim().is_empty() || item.label.trim().is_empty() {
            return Err("system-tray item ids and labels cannot be empty".to_owned());
        }
        if item.id.starts_with("__ame_tray__") {
            return Err("system-tray item ids may not use the reserved event prefix".to_owned());
        }
        if !ids.insert(item.id.as_str()) {
            return Err(format!("duplicate system-tray action id `{}`", item.id));
        }
    }
    Ok(())
}

pub(super) fn window_attributes(config: &WindowConfig) -> WindowAttributes {
    let attributes = Window::default_attributes()
        .with_title(config.title.clone())
        .with_decorations(!config.titlebar_hidden)
        .with_transparent(config.transparent)
        .with_window_level(if config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_resizable(true)
        .with_maximized(false)
        .with_inner_size(LogicalSize::new(config.width, config.height))
        .with_min_inner_size(LogicalSize::new(config.min_width, config.min_height));
    if let Some((width, height)) = config.max_size {
        attributes.with_max_inner_size(LogicalSize::new(
            width.max(config.min_width),
            height.max(config.min_height),
        ))
    } else {
        attributes
    }
}

pub(super) fn to_logical_event(
    event: &AmeEvent,
    source: &WindowEvent,
    scale_factor: f64,
) -> AmeEvent {
    let scale_factor = valid_scale_factor(scale_factor);
    match event {
        AmeEvent::Resized { width, height } => AmeEvent::Resized {
            width: logical_size(*width, *height, scale_factor).0,
            height: logical_size(*width, *height, scale_factor).1,
        },
        AmeEvent::PointerMoved { x, y } => AmeEvent::PointerMoved {
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerDown { button, x, y } => AmeEvent::PointerDown {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::PointerUp { button, x, y } => AmeEvent::PointerUp {
            button: *button,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::Touch {
            pointer_id,
            phase,
            x,
            y,
        } => AmeEvent::Touch {
            pointer_id: *pointer_id,
            phase: *phase,
            x: x / scale_factor,
            y: y / scale_factor,
        },
        AmeEvent::Scroll { delta_x, delta_y } => {
            let pixel_delta = matches!(
                source,
                WindowEvent::MouseWheel {
                    delta: winit::event::MouseScrollDelta::PixelDelta(_),
                    ..
                }
            );
            let scale = if pixel_delta { scale_factor } else { 1.0 };
            AmeEvent::Scroll {
                delta_x: delta_x / scale,
                delta_y: delta_y / scale,
            }
        }
        AmeEvent::Pinch { delta, phase } => AmeEvent::Pinch {
            delta: *delta,
            phase: *phase,
        },
        AmeEvent::Pan {
            delta_x,
            delta_y,
            phase,
        } => AmeEvent::Pan {
            delta_x: delta_x / scale_factor,
            delta_y: delta_y / scale_factor,
            phase: *phase,
        },
        AmeEvent::Rotate {
            delta_degrees,
            phase,
        } => AmeEvent::Rotate {
            delta_degrees: *delta_degrees,
            phase: *phase,
        },
        AmeEvent::FileDragEntered { path, x, y } => AmeEvent::FileDragEntered {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        AmeEvent::FileDropped { path, x, y } => AmeEvent::FileDropped {
            path: path.clone(),
            x: x.map(|x| x / scale_factor),
            y: y.map(|y| y / scale_factor),
        },
        _ => event.clone(),
    }
}

pub(super) fn is_floating_placement(placement: Option<WindowPlacement>) -> bool {
    matches!(
        placement,
        Some(WindowPlacement::BottomRight | WindowPlacement::AtPhysical { .. })
    )
}

pub(super) fn desktop_position_from_client(
    inner_origin: PhysicalPosition<i32>,
    client_position: PhysicalPosition<f64>,
) -> Option<(i32, i32)> {
    let x = f64::from(inner_origin.x) + client_position.x;
    let y = f64::from(inner_origin.y) + client_position.y;
    (x.is_finite() && y.is_finite()).then(|| {
        (
            x.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32,
            y.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32,
        )
    })
}

/// Keeps a window's title-bar-sized grab region on a connected monitor after
/// restoring persisted coordinates or opening a floating tool window. Existing
/// placements that are already reachable are preserved exactly.
pub(super) fn keep_window_reachable(
    requested: PhysicalPosition<i32>,
    window_size: PhysicalSize<u32>,
    monitors: impl IntoIterator<Item = (PhysicalPosition<i32>, PhysicalSize<u32>)>,
) -> PhysicalPosition<i32> {
    let monitors = monitors
        .into_iter()
        .filter(|(_, size)| size.width > 0 && size.height > 0)
        .collect::<Vec<_>>();
    if monitors.is_empty() {
        return requested;
    }
    let window_x = i64::from(requested.x);
    let window_y = i64::from(requested.y);
    let window_width = i64::from(window_size.width.max(1));
    let window_height = i64::from(window_size.height.max(1));
    let required_width = window_width.min(64);
    let required_height = window_height.min(48);

    let monitor_rect = |origin: PhysicalPosition<i32>, size: PhysicalSize<u32>| {
        let left = i64::from(origin.x);
        let top = i64::from(origin.y);
        (
            left,
            top,
            left + i64::from(size.width),
            top + i64::from(size.height),
        )
    };
    let is_reachable = monitors.iter().any(|(origin, size)| {
        let (left, top, right, bottom) = monitor_rect(*origin, *size);
        (window_x + window_width).min(right) - window_x.max(left) >= required_width
            && (window_y + window_height).min(bottom) - window_y.max(top) >= required_height
    });
    if is_reachable {
        return requested;
    }

    let nearest = monitors
        .iter()
        .min_by(|(left_origin, left_size), (right_origin, right_size)| {
            let distance = |origin: PhysicalPosition<i32>, size: PhysicalSize<u32>| {
                let (left, top, right, bottom) = monitor_rect(origin, size);
                let dx = if window_x < left {
                    (left - window_x) as f64
                } else if window_x > right {
                    (window_x - right) as f64
                } else {
                    0.0
                };
                let dy = if window_y < top {
                    (top - window_y) as f64
                } else if window_y > bottom {
                    (window_y - bottom) as f64
                } else {
                    0.0
                };
                dx.mul_add(dx, dy * dy)
            };
            distance(*left_origin, *left_size).total_cmp(&distance(*right_origin, *right_size))
        })
        .expect("a non-empty monitor list has a nearest monitor");
    let (left, top, right, bottom) = monitor_rect(nearest.0, nearest.1);
    let visible_width = window_width.min(64);
    let visible_height = window_height.min(48);
    let min_x = left - window_width + visible_width;
    let max_x = right - visible_width;
    let min_y = top;
    let max_y = (bottom - visible_height).max(min_y);
    PhysicalPosition::new(
        window_x
            .clamp(min_x.min(max_x), max_x.max(min_x))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        window_y
            .clamp(min_y.min(max_y), max_y.max(min_y))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    )
}

pub(super) fn logical_position_in_window(
    desktop_position: (i32, i32),
    inner_origin: PhysicalPosition<i32>,
    scale_factor: f64,
) -> (f64, f64) {
    let scale_factor = valid_scale_factor(scale_factor);
    (
        (f64::from(desktop_position.0) - f64::from(inner_origin.x)) / scale_factor,
        (f64::from(desktop_position.1) - f64::from(inner_origin.y)) / scale_factor,
    )
}

pub(super) fn valid_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

pub(super) fn logical_size(
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
    let scale_factor = valid_scale_factor(scale_factor);
    const MAX_LOGICAL_WINDOW_DIMENSION: f64 = 32_768.0;
    (
        (f64::from(physical_width) / scale_factor)
            .round()
            .clamp(0.0, MAX_LOGICAL_WINDOW_DIMENSION) as u32,
        (f64::from(physical_height) / scale_factor)
            .round()
            .clamp(0.0, MAX_LOGICAL_WINDOW_DIMENSION) as u32,
    )
}

pub(super) fn next_ime_composition_state(current: bool, event: &winit::event::Ime) -> bool {
    match event {
        winit::event::Ime::Preedit(text, _) => !text.is_empty(),
        winit::event::Ime::Commit(_) | winit::event::Ime::Disabled => false,
        winit::event::Ime::Enabled => current,
    }
}

pub(super) fn should_submit_enter(
    key: &str,
    pressed: bool,
    repeat: bool,
    ime_composing: bool,
) -> bool {
    key == "Named(Enter)" && pressed && !repeat && !ime_composing
}

pub(super) fn clipboard_command(
    key: &str,
    modifiers: KeyModifiers,
    platform: crate::platform::DesktopPlatform,
) -> Option<ClipboardCommand> {
    if !platform.is_primary_modifier(modifiers) || modifiers.alt {
        return None;
    }
    match key {
        "c" | "C" => Some(ClipboardCommand::Copy),
        "x" | "X" => Some(ClipboardCommand::Cut),
        "v" | "V" => Some(ClipboardCommand::Paste),
        _ => None,
    }
}
