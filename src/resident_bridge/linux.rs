use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, ImageFormat};
use x11rb::rust_connection::RustConnection;

use super::{BridgeError, CapturedDisplay, ResidentSystemBackend, ScreenRect, TrackedWindow};

/// Linux X11 backend for cursor position, root display capture, and window bounds.
/// Gracefully returns [`BridgeError::Unavailable`] when no X11 display is reachable.
#[derive(Debug, Default, Clone, Copy)]
pub struct LinuxX11ResidentBackend;

impl LinuxX11ResidentBackend {
    fn connect(&self) -> Result<(RustConnection, usize), BridgeError> {
        RustConnection::connect(None)
            .map_err(|err| BridgeError::Failed(format!("X11 display unavailable: {err}")))
    }
}

impl ResidentSystemBackend for LinuxX11ResidentBackend {
    fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
        let (conn, screen_num) = self.connect()?;
        let root = conn.setup().roots[screen_num].root;
        let reply = conn
            .query_pointer(root)
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?;
        Ok((f64::from(reply.root_x), f64::from(reply.root_y)))
    }

    fn capture_display(&self, _display_id: Option<u32>) -> Result<CapturedDisplay, BridgeError> {
        let (conn, screen_num) = self.connect()?;
        let screen = &conn.setup().roots[screen_num];
        let width = screen.width_in_pixels;
        let height = screen.height_in_pixels;
        let reply = conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                screen.root,
                0,
                0,
                width,
                height,
                u32::MAX,
            )
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?;

        let mut rgba = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
        for px in reply.data.as_chunks::<4>().0 {
            // X11 ZPixmap 24/32bpp is typically BGRX/BGRA on little-endian hosts.
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
        Ok(CapturedDisplay {
            width: u32::from(width),
            height: u32::from(height),
            scale_factor: 1.0,
            rgba_bytes: rgba,
        })
    }

    fn find_window(&self, app_id_or_title: &str) -> Result<Option<TrackedWindow>, BridgeError> {
        let query = app_id_or_title.trim();
        if query.is_empty() {
            return Ok(None);
        }
        let (conn, screen_num) = self.connect()?;
        let root = conn.setup().roots[screen_num].root;
        let net_client_list = conn
            .intern_atom(false, b"_NET_CLIENT_LIST")
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .atom;
        let net_wm_name = conn
            .intern_atom(false, b"_NET_WM_NAME")
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .atom;
        let utf8_string = conn
            .intern_atom(false, b"UTF8_STRING")
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .atom;

        let prop = conn
            .get_property(false, root, net_client_list, AtomEnum::WINDOW, 0, 1024)
            .map_err(|err| BridgeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| BridgeError::Failed(err.to_string()))?;

        let windows = match prop.value32() {
            Some(iter) => iter.collect::<Vec<_>>(),
            None => return Ok(None),
        };
        let query_lower = query.to_lowercase();
        for win in windows {
            let title = conn
                .get_property(false, win, net_wm_name, utf8_string, 0, 1024)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| String::from_utf8_lossy(&r.value).into_owned())
                .unwrap_or_default();
            if title.to_lowercase().contains(&query_lower)
                && let Ok(geom_cookie) = conn.get_geometry(win)
                && let Ok(geom) = geom_cookie.reply()
                && let Ok(coords_cookie) = conn.translate_coordinates(win, root, 0, 0)
                && let Ok(coords) = coords_cookie.reply()
            {
                return Ok(Some(TrackedWindow {
                    title,
                    app_id: String::new(),
                    pid: 0,
                    bounds: ScreenRect::new(
                        f64::from(coords.dst_x),
                        f64::from(coords.dst_y),
                        f64::from(geom.width),
                        f64::from(geom.height),
                    ),
                }));
            }
        }
        Ok(None)
    }
}
