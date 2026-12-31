#[cfg(target_os = "linux")]
use super::{Scene, Window};

pub(super) fn tree_contains_backdrop_blur(node: &crate::view::ViewNode) -> bool {
    matches!(node.kind, crate::view::ViewKind::BackdropBlur { .. })
        || node.children.iter().any(tree_contains_backdrop_blur)
}

pub(super) fn tree_contains_liquid_glass(node: &crate::view::ViewNode) -> bool {
    matches!(
        node.kind,
        crate::view::ViewKind::PaintEffect {
            spec: crate::view::PaintEffectSpec::LiquidGlass { .. }
        }
    ) || node.children.iter().any(tree_contains_liquid_glass)
}

pub(super) fn count_view_nodes(node: &crate::view::ViewNode) -> usize {
    1 + node.children.iter().map(count_view_nodes).sum::<usize>()
}

/// Gates the dirty-region GPU skip. An unchanged cached frame may skip
/// presentation only when the surface matches the live window (not freshly
/// resized), the GPU device is healthy, and queued input was already released;
/// otherwise the frame must still be submitted so resized/stale contents and
/// device-loss recovery are not dropped.
pub(super) fn primary_can_skip_presentation(
    widgets_skip: bool,
    has_presented_frame: bool,
    input_releases_pending: bool,
    surface_matches_window: bool,
    device_ready: bool,
) -> bool {
    widgets_skip
        && has_presented_frame
        && !input_releases_pending
        && surface_matches_window
        && device_ready
}

#[cfg(target_os = "linux")]
pub(super) struct SoftwarePresentX11Ctx<'a> {
    pub(super) window: &'a Window,
    pub(super) device: &'a vello::wgpu::Device,
    pub(super) queue: &'a vello::wgpu::Queue,
    pub(super) engine: &'a mut crate::core::engine::Engine,
    pub(super) scene: &'a Scene,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) background: vello::peniko::Color,
}

#[cfg(target_os = "linux")]
pub(super) fn software_present_x11(ctx: SoftwarePresentX11Ctx<'_>) -> Result<(), String> {
    let SoftwarePresentX11Ctx {
        window,
        device,
        queue,
        engine,
        scene,
        width,
        height,
        background,
    } = ctx;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

    let crate::app::PlatformWindowHandle::X11Window(win_id) =
        crate::app::PlatformWindowHandle::from_winit_window(window)
    else {
        return Ok(());
    };
    let win_id = u32::try_from(win_id).map_err(|e| e.to_string())?;
    let img =
        crate::render_scene_offscreen(device, queue, engine, scene, width, height, background)?;
    let (conn, _screen_num) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let geom = conn
        .get_geometry(win_id)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let depth = geom.depth;
    let gc = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_gc(gc, win_id, &Default::default())
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| format!("create_gc: {e}"))?;

    let raw = img.as_raw();
    let strip_rows = 64u32;
    let upload = (|| -> Result<(), String> {
        let mut y = 0u32;
        while y < height {
            let rows = strip_rows.min(height - y);
            let start = (y * width * 4) as usize;
            let end = ((y + rows) * width * 4) as usize;
            let mut bgra = Vec::with_capacity(end - start);
            for px in raw[start..end].as_chunks::<4>().0 {
                bgra.push(px[2]);
                bgra.push(px[1]);
                bgra.push(px[0]);
                bgra.push(255);
            }
            conn.put_image(
                ImageFormat::Z_PIXMAP,
                win_id,
                gc,
                width as u16,
                rows as u16,
                0,
                y as i16,
                0,
                depth,
                &bgra,
            )
            .map_err(|e| e.to_string())?
            .check()
            .map_err(|e| format!("put_image: {e}"))?;
            y += rows;
        }
        Ok(())
    })();
    let free_result = conn.free_gc(gc).map_err(|e| e.to_string());
    let flush_result = conn.flush().map_err(|e| e.to_string());
    upload?;
    free_result?;
    flush_result?;
    Ok(())
}

#[cfg(test)]
mod tray_standby_tests {
    use crate::core::window::{AmeApplication, App};
    use crate::state::StateContext;
    use crate::wasm_time::Instant;
    use std::sync::Arc;

    struct DummyApp;
    impl App for DummyApp {}

    #[test]
    fn tray_standby_clears_caches_and_wakes_cleanly() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(DummyApp, state_context, view_state);
        app.canvas_redraw_due = Some(Instant::now());
        app.canvas_only_redraw = true;
        let built = crate::view::View::Text("standby".to_string())
            .build()
            .unwrap();
        app.last_view_tree = Some(Arc::new(built.tree));

        app.enter_tray_standby();
        assert!(app.tray_standby);
        assert!(app.last_view_tree.is_none());
        assert!(app.surface.is_none());
        assert!(app.engine.is_none());
        assert!(app.canvas_redraw_due.is_none());
        assert!(!app.canvas_only_redraw);

        app.wake_from_tray_standby();
        assert!(!app.tray_standby);
    }
}

#[cfg(test)]
mod presentation_skip_tests {
    use super::primary_can_skip_presentation;

    #[test]
    fn dirty_skip_requires_matching_surface_and_healthy_device() {
        assert!(primary_can_skip_presentation(true, true, false, true, true));
        assert!(
            !primary_can_skip_presentation(true, true, false, false, true),
            "fresh resize or mismatched window size must present"
        );
        assert!(
            !primary_can_skip_presentation(true, true, false, true, false),
            "device loss must reach the recovery path instead of skipping"
        );
        assert!(!primary_can_skip_presentation(
            true, false, false, true, true
        ));
        assert!(!primary_can_skip_presentation(true, true, true, true, true));
        assert!(!primary_can_skip_presentation(
            false, true, false, true, true
        ));
    }
}
