use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::{Color, Fill},
    util::{RenderContext, RenderSurface},
};
use winit::{
    dpi::LogicalSize,
    window::{Window, WindowAttributes, WindowLevel},
};

use crate::app::WindowConfig;
use crate::core::engine::Engine;
use crate::wasm_time::Instant;

pub(crate) fn render_failure_frame(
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

pub(crate) fn next_resize_redraw(last_frame: Option<Instant>, now: Instant) -> Instant {
    // Keep live resizing responsive on 60 Hz displays while still collapsing
    // the much higher frequency stream of native resize notifications.
    const RESIZE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
    last_frame.map_or(now, |last| last + RESIZE_FRAME_INTERVAL)
}

pub(crate) fn window_attributes(config: &WindowConfig) -> WindowAttributes {
    let saved = config
        .restore_geometry
        .as_deref()
        .and_then(crate::app::WindowGeometry::load_from_path);
    let (width, height, maximized, position) = match saved {
        Some(g)
            if g.width.is_finite() && g.height.is_finite() && g.width > 0.0 && g.height > 0.0 =>
        {
            (
                g.width.max(config.min_width),
                g.height.max(config.min_height),
                g.maximized,
                g.x.zip(g.y),
            )
        }
        _ => (config.width, config.height, false, None),
    };
    let mut attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_decorations(!config.titlebar_hidden)
        .with_transparent(config.transparent)
        .with_active(!config.nonactivating)
        .with_window_level(if config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_resizable(true)
        .with_maximized(maximized)
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(config.min_width, config.min_height));
    if let Some((x, y)) = position {
        attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(x, y));
    }
    if let Some(icon) = config.icon.as_ref().and_then(|i| i.to_winit_icon().ok()) {
        attrs.with_window_icon(Some(icon))
    } else {
        attrs
    }
}

pub(crate) fn sanitize_persisted_geometry(
    width: f64,
    height: f64,
    pos: Option<(i32, i32)>,
    maximized: bool,
    minimized: bool,
) -> Option<crate::app::WindowGeometry> {
    if minimized || !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    // Windows reports (-32000, -32000) for minimized/hidden windows; never persist sentinel coords.
    let valid_pos = pos.filter(|&(x, y)| x > -30_000 && y > -30_000);
    Some(crate::app::WindowGeometry {
        width,
        height,
        x: valid_pos.map(|(x, _)| x),
        y: valid_pos.map(|(_, y)| y),
        maximized,
    })
}

pub(crate) fn persist_window_geometry(window: &Window, config: &WindowConfig) {
    if let Some(path) = config.restore_geometry.as_deref() {
        persist_window_geometry_to_path(window, path);
    }
}

pub(crate) fn persist_window_geometry_to_path(window: &Window, path: &std::path::Path) {
    let scale = valid_scale_factor(window.scale_factor());
    let inner = window.inner_size().to_logical::<f64>(scale);
    let pos = window.outer_position().ok().map(|p| (p.x, p.y));
    let Some(geom) = sanitize_persisted_geometry(
        inner.width,
        inner.height,
        pos,
        window.is_maximized(),
        window.is_minimized().unwrap_or(false),
    ) else {
        return;
    };
    if let Err(err) = geom.save_to_path(path) {
        eprintln!("Ame UI could not persist window geometry: {err}");
    }
}

/// Where a window restored from persisted geometry should be placed on the
/// monitors that are connected right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestoreOrigin {
    /// The saved outer origin is still on a monitor: apply this clamped
    /// physical position.
    Position(i32, i32),
    /// A saved origin exists but no connected monitor contains it (the display
    /// it was saved on is gone). The window must fall back to centering
    /// instead of opening off-screen.
    Center,
    /// There is no saved geometry, or it carries no origin.
    Unspecified,
}

/// Resolves the origin to apply for persisted `restored` geometry against the
/// currently connected `monitors` (`(x, y, width, height, scale)`, physical).
pub(crate) fn restore_origin(
    restored: Option<&crate::app::WindowGeometry>,
    monitors: &[(i32, i32, u32, u32, f64)],
    min_w: f64,
    min_h: f64,
) -> RestoreOrigin {
    let Some(restored) = restored else {
        return RestoreOrigin::Unspecified;
    };
    if restored.x.is_none() || restored.y.is_none() {
        return RestoreOrigin::Unspecified;
    }
    match restored.clamp_to_available_monitors(monitors, min_w, min_h) {
        Some(clamped) => match (clamped.x, clamped.y) {
            (Some(x), Some(y)) => RestoreOrigin::Position(x, y),
            _ => RestoreOrigin::Unspecified,
        },
        None => RestoreOrigin::Center,
    }
}

pub(crate) fn valid_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

/// Converts AppKit `NSEvent.locationInWindow` (bottom-left origin, logical
/// points) into top-left-origin physical pixels for `AmeEvent::StylusPointer`.
pub(crate) fn native_stylus_window_point_to_physical(
    x: f64,
    y: f64,
    content_height: f64,
    scale_factor: f64,
) -> (f64, f64) {
    let scale = valid_scale_factor(scale_factor);
    (x * scale, (content_height - y) * scale)
}

pub(crate) fn logical_size(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_stylus_point_flips_y_and_scales_to_backing_pixels() {
        let (x, y) = native_stylus_window_point_to_physical(10.0, 20.0, 100.0, 2.0);
        assert_eq!((x, y), (20.0, 160.0));
        let (x, y) = native_stylus_window_point_to_physical(0.0, 100.0, 100.0, 1.0);
        assert_eq!((x, y), (0.0, 0.0));
        let (x, y) = native_stylus_window_point_to_physical(5.0, 10.0, 50.0, f64::NAN);
        assert_eq!((x, y), (5.0, 40.0));
    }

    #[test]
    fn sanitize_persisted_geometry_rejects_minimized_and_sentinel_positions() {
        assert_eq!(
            sanitize_persisted_geometry(800.0, 600.0, Some((100, 120)), false, true),
            None
        );
        assert_eq!(
            sanitize_persisted_geometry(0.0, 0.0, Some((-32000, -32000)), false, false),
            None
        );
        let geom = sanitize_persisted_geometry(800.0, 600.0, Some((-32000, -32000)), false, false)
            .expect("valid size with sentinel pos should still keep size");
        assert_eq!(geom.x, None);
        assert_eq!(geom.y, None);
        let ok = sanitize_persisted_geometry(1024.0, 768.0, Some((50, 80)), true, false)
            .expect("normal geometry");
        assert_eq!(ok.x, Some(50));
        assert_eq!(ok.y, Some(80));
        assert!(ok.maximized);
    }

    #[test]
    fn restored_origin_centers_when_the_saved_monitor_is_gone() {
        let monitors = [(0, 0, 1920, 1080, 2.0)];
        let on_another_display = crate::app::WindowGeometry {
            width: 400.0,
            height: 300.0,
            x: Some(3600),
            y: Some(120),
            maximized: false,
        };
        assert_eq!(
            restore_origin(Some(&on_another_display), &monitors, 100.0, 100.0),
            RestoreOrigin::Center,
            "a saved origin on a disconnected monitor must fall back to centering"
        );

        let on_screen = crate::app::WindowGeometry {
            x: Some(120),
            y: Some(120),
            ..on_another_display
        };
        assert_eq!(
            restore_origin(Some(&on_screen), &monitors, 100.0, 100.0),
            RestoreOrigin::Position(120, 120)
        );

        let size_only = crate::app::WindowGeometry {
            x: None,
            y: None,
            ..on_screen
        };
        assert_eq!(
            restore_origin(Some(&size_only), &monitors, 100.0, 100.0),
            RestoreOrigin::Unspecified
        );
        assert_eq!(
            restore_origin(None, &monitors, 100.0, 100.0),
            RestoreOrigin::Unspecified
        );
    }
}
