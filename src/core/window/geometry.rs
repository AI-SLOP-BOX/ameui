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
        Some(g) => (
            g.width.max(config.min_width),
            g.height.max(config.min_height),
            g.maximized,
            g.x.zip(g.y),
        ),
        None => (config.width, config.height, false, None),
    };
    let mut attrs = Window::default_attributes()
        .with_title(config.title.clone())
        .with_decorations(!config.titlebar_hidden)
        .with_transparent(config.transparent)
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

pub(crate) fn persist_window_geometry(window: &Window, config: &WindowConfig) {
    let Some(path) = config.restore_geometry.as_deref() else {
        return;
    };
    let scale = valid_scale_factor(window.scale_factor());
    let inner = window.inner_size().to_logical::<f64>(scale);
    let pos = window.outer_position().ok();
    let geom = crate::app::WindowGeometry {
        width: inner.width,
        height: inner.height,
        x: pos.map(|p| p.x),
        y: pos.map(|p| p.y),
        maximized: window.is_maximized(),
    };
    if let Err(err) = geom.save_to_path(path) {
        eprintln!("Ame UI could not persist window geometry: {err}");
    }
}

pub(crate) fn valid_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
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
