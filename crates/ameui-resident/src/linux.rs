use std::process::Command;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, ImageFormat, ImageOrder};
use x11rb::rust_connection::RustConnection;

use super::{
    BridgeError, CapturedDisplay, ResidentSystemBackend, ScreenRect, SystemSettingsPane,
    TrackedWindow,
};

/// Active Linux display session type detected from environment variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxSessionKind {
    X11,
    Wayland,
    Headless,
}

/// Detects the current Linux display session kind from environment variables.
#[must_use]
pub fn detect_session_kind() -> LinuxSessionKind {
    detect_session_kind_from(
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
        std::env::var_os("DISPLAY").as_deref(),
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
    )
}

fn detect_session_kind_from(
    wayland_display: Option<&std::ffi::OsStr>,
    x11_display: Option<&std::ffi::OsStr>,
    xdg_session_type: Option<&str>,
) -> LinuxSessionKind {
    let wayland_non_empty = wayland_display.is_some_and(|v| !v.is_empty());
    let x11_non_empty = x11_display.is_some_and(|v| !v.is_empty());
    match xdg_session_type
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("wayland") if wayland_non_empty || !x11_non_empty => LinuxSessionKind::Wayland,
        Some("x11") if x11_non_empty || !wayland_non_empty => LinuxSessionKind::X11,
        _ if wayland_non_empty => LinuxSessionKind::Wayland,
        _ if x11_non_empty => LinuxSessionKind::X11,
        _ => LinuxSessionKind::Headless,
    }
}

fn parse_wm_class(raw: &[u8]) -> String {
    let parts: Vec<&[u8]> = raw.split(|&b| b == 0).filter(|s| !s.is_empty()).collect();
    let chosen = parts
        .get(1)
        .or_else(|| parts.first())
        .copied()
        .unwrap_or(&[]);
    String::from_utf8_lossy(chosen).into_owned()
}

fn settings_candidates_for_pane(
    pane: &SystemSettingsPane,
    desktop: Option<&str>,
) -> Vec<(String, Vec<String>)> {
    if let SystemSettingsPane::Custom(uri) = pane {
        return vec![("xdg-open".to_owned(), vec![uri.clone()])];
    }

    let is_kde = desktop.is_some_and(|d| d.to_ascii_lowercase().contains("kde"));
    let gnome_panel = match pane {
        SystemSettingsPane::ScreenCapture | SystemSettingsPane::Privacy => "privacy",
        SystemSettingsPane::Accessibility => "universal-access",
        SystemSettingsPane::Microphone => "sound",
        SystemSettingsPane::Camera => "privacy",
        SystemSettingsPane::Custom(_) => unreachable!(),
    };
    let kde_module = match pane {
        SystemSettingsPane::ScreenCapture | SystemSettingsPane::Privacy => "kcm_flatpak",
        SystemSettingsPane::Accessibility => "kcm_access",
        SystemSettingsPane::Microphone => "kcm_pulseaudio",
        SystemSettingsPane::Camera => "kcm_kamera",
        SystemSettingsPane::Custom(_) => unreachable!(),
    };

    if is_kde {
        vec![
            ("systemsettings".to_owned(), vec![kde_module.to_owned()]),
            ("systemsettings5".to_owned(), vec![kde_module.to_owned()]),
            (
                "gnome-control-center".to_owned(),
                vec![gnome_panel.to_owned()],
            ),
        ]
    } else {
        vec![
            (
                "gnome-control-center".to_owned(),
                vec![gnome_panel.to_owned()],
            ),
            ("systemsettings".to_owned(), vec![kde_module.to_owned()]),
        ]
    }
}

/// Converts one 32bpp X11 ZPixmap pixel to RGBA using the connection's byte order.
fn zpixmap_pixel_to_rgba(px: [u8; 4], msb_first: bool) -> [u8; 4] {
    if msb_first {
        [px[1], px[2], px[3], 255]
    } else {
        [px[2], px[1], px[0], 255]
    }
}

/// Builds the detached GUI launcher command with nulled standard streams.
fn settings_spawn_command(bin: &str, args: &[String]) -> Command {
    let mut command = Command::new(bin);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

/// Linux X11 backend for cursor position, root display capture, window bounds,
/// and desktop settings deep-linking.
/// Gracefully returns [`BridgeError::Failed`] when no X11 display is reachable.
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

        if !matches!(reply.depth, 24 | 32) {
            return Err(BridgeError::Failed(format!(
                "unsupported X11 capture depth {}",
                reply.depth
            )));
        }
        let expected_len = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| BridgeError::Failed("X11 capture dimensions overflow".to_owned()))?;
        if reply.data.len() != expected_len {
            return Err(BridgeError::Failed(format!(
                "X11 capture returned {} bytes, expected {expected_len}",
                reply.data.len()
            )));
        }
        let msb_first = conn.setup().image_byte_order == ImageOrder::MSB_FIRST;
        let mut rgba = Vec::with_capacity(expected_len);
        for px in reply.data.as_chunks::<4>().0 {
            rgba.extend_from_slice(&zpixmap_pixel_to_rgba(*px, msb_first));
        }
        Ok(CapturedDisplay {
            width: u32::from(width),
            height: u32::from(height),
            scale_factor: 1.0,
            rgba_bytes: rgba,
        })
    }

    fn open_system_settings_pane(&self, pane: SystemSettingsPane) -> Result<(), BridgeError> {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        if let SystemSettingsPane::Custom(uri) = &pane {
            super::validate_custom_settings_uri(uri, "https")?;
        }
        let candidates = settings_candidates_for_pane(&pane, desktop.as_deref());
        let mut last_err = None;
        for (bin, args) in candidates {
            match settings_spawn_command(&bin, &args).spawn() {
                Ok(_child) => return Ok(()),
                Err(err) => last_err = Some(format!("{bin}: {err}")),
            }
        }
        Err(BridgeError::Failed(format!(
            "no Linux settings launcher succeeded ({})",
            last_err.unwrap_or_else(|| "no candidates".to_owned())
        )))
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
        let net_wm_pid = conn
            .intern_atom(false, b"_NET_WM_PID")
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
            let mut title = conn
                .get_property(false, win, net_wm_name, utf8_string, 0, 1024)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| String::from_utf8_lossy(&r.value).into_owned())
                .unwrap_or_default();
            if title.is_empty() {
                title = conn
                    .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 1024)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| String::from_utf8_lossy(&r.value).into_owned())
                    .unwrap_or_default();
            }
            let app_id = conn
                .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| parse_wm_class(&r.value))
                .unwrap_or_default();
            let pid = conn
                .get_property(false, win, net_wm_pid, AtomEnum::CARDINAL, 0, 1)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().and_then(|mut it| it.next()))
                .unwrap_or(0);

            let matched = title.to_lowercase().contains(&query_lower)
                || app_id.to_lowercase().contains(&query_lower);
            if matched
                && let Ok(geom_cookie) = conn.get_geometry(win)
                && let Ok(geom) = geom_cookie.reply()
                && let Ok(coords_cookie) = conn.translate_coordinates(win, root, 0, 0)
                && let Ok(coords) = coords_cookie.reply()
            {
                return Ok(Some(TrackedWindow {
                    title,
                    app_id,
                    pid,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn detect_session_kind_handles_wayland_x11_and_headless() {
        assert_eq!(
            detect_session_kind_from(Some(OsStr::new("wayland-0")), None, Some("wayland")),
            LinuxSessionKind::Wayland
        );
        assert_eq!(
            detect_session_kind_from(None, Some(OsStr::new(":0")), Some("x11")),
            LinuxSessionKind::X11
        );
        assert_eq!(
            detect_session_kind_from(None, None, None),
            LinuxSessionKind::Headless
        );
    }

    #[test]
    fn parse_wm_class_prefers_class_name_and_handles_single_entry() {
        assert_eq!(parse_wm_class(b"navigator\0Firefox\0"), "Firefox");
        assert_eq!(parse_wm_class(b"Alacritty\0"), "Alacritty");
        assert_eq!(parse_wm_class(b""), "");
    }

    #[test]
    fn zpixmap_pixels_respect_image_byte_order() {
        let bgrx = [0x30, 0x20, 0x10, 0x00];
        assert_eq!(zpixmap_pixel_to_rgba(bgrx, false), [0x10, 0x20, 0x30, 255]);
        let xrgb = [0x00, 0x10, 0x20, 0x30];
        assert_eq!(zpixmap_pixel_to_rgba(xrgb, true), [0x10, 0x20, 0x30, 255]);
    }

    #[test]
    fn settings_candidates_respect_desktop_and_custom_uri() {
        let custom = settings_candidates_for_pane(
            &SystemSettingsPane::Custom("https://example.invalid".to_owned()),
            Some("GNOME"),
        );
        assert_eq!(
            custom,
            vec![(
                "xdg-open".to_owned(),
                vec!["https://example.invalid".to_owned()]
            )]
        );

        let kde = settings_candidates_for_pane(&SystemSettingsPane::Accessibility, Some("KDE"));
        assert_eq!(kde[0].0, "systemsettings");
        assert_eq!(kde[0].1, vec!["kcm_access".to_owned()]);
    }
}
