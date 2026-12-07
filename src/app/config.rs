#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_cursor_spec_validates_dimensions_bytes_and_hotspot() {
        let valid = CustomCursorSpec {
            name: "pencil".to_owned(),
            rgba: vec![255; 16 * 16 * 4],
            width: 16,
            height: 16,
            hotspot_x: 0,
            hotspot_y: 15,
        };
        valid.validate().expect("valid spec passes");

        // Wrong rgba length
        let mut bad = valid.clone();
        bad.rgba = vec![0; 10];
        assert!(bad.validate().is_err());
        // Zero-dimensions
        let mut bad = valid.clone();
        bad.width = 0;
        assert!(bad.validate().is_err());
        // Hotspot out of bounds
        let mut bad = valid.clone();
        bad.hotspot_x = 16;
        assert!(bad.validate().is_err());
        // Name must fit charset
        let mut bad = valid.clone();
        bad.name = "bad name!".to_owned();
        assert!(bad.validate().is_err());
        // Duplicate names matter to the registry, not the spec; test a long name
        let mut bad = valid.clone();
        bad.name = "a".repeat(65);
        assert!(bad.validate().is_err());
    }

    #[test]
    fn window_config_defaults_preserve_legacy_native_chrome() {
        let config = WindowConfig::default();
        assert!(!config.csd);
        assert!(!config.titlebar_hidden);
        assert_eq!(config.csd_corner_radius, 14.0);
        assert!(config.csd_shadow);
        assert!(!config.transparent);
        // Locale negotiation is opt-in: the neutral default preserves all
        // existing app behavior byte-for-byte.
        assert_eq!(config.locale, None);
        assert!(config.restore_geometry.is_none());
    }

    #[test]
    fn window_geometry_persists_and_clamps_offscreen_coordinates() {
        let dir = std::env::temp_dir().join("ame_ui_geometry_test");
        let path = dir.join("geometry.json");
        let _ = std::fs::remove_file(&path);
        assert!(WindowGeometry::load_from_path(&path).is_none());

        let geom = WindowGeometry {
            width: 1440.0,
            height: 900.0,
            x: Some(5000),
            y: Some(-400),
            maximized: false,
        };
        geom.save_to_path(&path).expect("geometry saves");
        let loaded = WindowGeometry::load_from_path(&path).expect("geometry loads");
        assert_eq!(loaded, geom);

        let clamped = loaded.clamp_to_monitor(0, 0, 1920, 1080, 640.0, 480.0);
        assert_eq!(clamped.x, Some(480));
        assert_eq!(clamped.y, Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_config_locale_builder_sets_host_preference() {
        let config = WindowConfig::default().locale("ja_JP.UTF-8");
        assert_eq!(config.locale.as_deref(), Some("ja_JP.UTF-8"));
        // Other fields are untouched by the builder.
        assert_eq!(config, WindowConfig::default().locale("ja_JP.UTF-8"));
        assert_eq!(
            WindowConfig::default().locale("fr-CA;q=0.9,en;q=0.8").locale,
            Some("fr-CA;q=0.9,en;q=0.8".to_owned())
        );
    }

    #[test]
    fn clamp_to_monitor_with_scale_and_offscreen_fallback() {
        let geom = WindowGeometry {
            width: 800.0,
            height: 600.0,
            x: Some(3840),
            y: Some(100),
            maximized: false,
        };
        let monitors = [(0, 0, 1920, 1080, 2.0)];
        assert!(
            geom.clone().clamp_to_available_monitors(&monitors, 400.0, 300.0).is_none(),
            "off-screen geometry should return None so startup recenters"
        );

        let on_screen = WindowGeometry {
            width: 800.0,
            height: 400.0,
            x: Some(1500),
            y: Some(100),
            maximized: false,
        };
        // At 2.0 scale, 800 logical = 1600 physical; max_x = 1920 - 1600 = 320.
        let clamped = on_screen
            .clamp_to_available_monitors(&monitors, 400.0, 300.0)
            .expect("intersects monitor");
        assert_eq!(clamped.x, Some(320));
        assert_eq!(clamped.y, Some(100));
    }
}

/// Name and pixel data for a host-registered custom cursor./// Name and pixel data for a host-registered custom cursor. The host has no
/// filesystem or platform image dependencies here; it is expected to supply
/// RGBA bytes it already holds (embedded assets, generated glyphs).
#[derive(Debug, Clone)]
pub struct CustomCursorSpec {
    pub name: String,
    pub rgba: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub hotspot_x: u16,
    pub hotspot_y: u16,
}

impl CustomCursorSpec {
    pub const MAX_DIMENSION: u16 = 2048;

    /// Validates the spec in the same order winit will reject it, so headless
    /// tests can pin the contract without creating an event loop.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.is_empty()
            || self.name.chars().count() > 64
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(format!(
                "custom cursor name `{}` must be 1-64 chars of [a-zA-Z0-9_-]",
                self.name.chars().take(32).collect::<String>()
            ));
        }
        if self.width == 0 || self.height == 0 {
            return Err(format!("custom cursor `{}` has zero dimensions", self.name));
        }
        if self.width > Self::MAX_DIMENSION || self.height > Self::MAX_DIMENSION {
            return Err(format!(
                "custom cursor `{}` exceeds {}x{}",
                self.name,
                Self::MAX_DIMENSION,
                Self::MAX_DIMENSION
            ));
        }
        let expected = usize::from(self.width) * usize::from(self.height) * 4;
        if self.rgba.len() != expected {
            return Err(format!(
                "custom cursor `{}` expects {} rgba bytes, got {}",
                self.name,
                expected,
                self.rgba.len()
            ));
        }
        if self.hotspot_x >= self.width || self.hotspot_y >= self.height {
            return Err(format!(
                "custom cursor `{}` hotspot ({}, {}) is outside {}x{}",
                self.name, self.hotspot_x, self.hotspot_y, self.width, self.height
            ));
        }
        Ok(())
    }
}
/// RGBA icon bitmap for native window / dock / taskbar presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIcon {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl WindowIcon {
    pub fn new(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, String> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| "window icon dimensions overflow".to_owned())?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return Err(format!(
                "window icon expects {}x{}*4={} rgba bytes, got {}",
                width,
                height,
                expected,
                rgba.len()
            ));
        }
        Ok(Self {
            rgba,
            width,
            height,
        })
    }

    pub fn to_winit_icon(&self) -> Result<winit::window::Icon, String> {
        winit::window::Icon::from_rgba(self.rgba.clone(), self.width, self.height)
            .map_err(|e| format!("invalid window icon: {e}"))
    }
}

/// Initial native window settings for an Ame application.
/// Preferred swapchain presentation mode for a native window surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PresentModePreference {
    #[default]
    AutoVsync,
    AutoNoVsync,
    Fifo,
    Mailbox,
    Immediate,
}

impl PresentModePreference {
    pub fn to_wgpu(self) -> vello::wgpu::PresentMode {
        match self {
            Self::AutoVsync => vello::wgpu::PresentMode::AutoVsync,
            Self::AutoNoVsync => vello::wgpu::PresentMode::AutoNoVsync,
            Self::Fifo => vello::wgpu::PresentMode::Fifo,
            Self::Mailbox => vello::wgpu::PresentMode::Mailbox,
            Self::Immediate => vello::wgpu::PresentMode::Immediate,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    /// Optional maximum logical inner width and height.
    pub max_size: Option<(f64, f64)>,
    /// Hide the platform window frame. The application must provide its own
    /// window controls and drag region when this is enabled.
    pub titlebar_hidden: bool,
    /// Enable client-side decorations (CSD) on platforms that support them
    /// (currently macOS). Only takes effect together with `titlebar_hidden`;
    /// when active, AmeUI installs a transparent native window, rounded
    /// corners, a soft shadow and a drag region. Defaults to `false` so every
    /// existing app keeps its native window chrome.
    pub csd: bool,
    /// Corner radius in logical pixels for a CSD window. Invalid values are
    /// rejected at startup and replaced with the 14.0 default.
    pub csd_corner_radius: f32,
    /// Whether a CSD window requests a soft drop shadow. Defaults to `true`.
    pub csd_shadow: bool,
    /// Request a transparent native window. Platform compositors may limit
    /// how transparency is presented.
    pub transparent: bool,
    /// Request that the window remain above normal windows. The OS may ignore it.
    pub always_on_top: bool,
    /// Name of a registered custom cursor (`AmeApplication::register_custom_cursor`)
    /// to use as the default pointer cursor for this window. `None` keeps the OS default.
    pub default_cursor: Option<String>,
    /// Initial native placement applied once, right after the window is sized.
    /// Defaults to [`WindowPlacement::Current`] so existing apps keep whatever
    /// position the window manager chooses. Set [`WindowPlacement::Center`] for
    /// Search-style panels that should appear centered on the current monitor.
    pub placement: WindowPlacement,
    /// Host-declared locale preference for this window, e.g. `"ja_JP.UTF-8"`,
    /// `"en-US"` or an `Accept-Language` list (`"fr-CA;q=0.9,en;q=0.8"`).
    ///
    /// When set, Ame negotiates this preference against the catalog locales the
    /// app declares and exposes the winner through [`crate::app::App::resolved_locale`].
    /// For `.ame` apps the resolved catalog key is also written into the declared
    /// `translations(locale: ...)` binding, so text substitution sees it.
    /// `None` (the default) leaves locale negotiation opt-in and changes nothing
    /// for existing apps.
    pub locale: Option<String>,
    /// Name of a boolean binding whose true value marks the window as having
    /// unsaved changes. `AmeRuntime::window_modified()` reports it so the native
    /// title gains a trailing `*`. `None` (default) keeps all apps unchanged.
    pub modified_binding: Option<String>,
    /// Name of a Float binding holding the app's current zoom scale.
    /// `AmeRuntime::zoom_scale()` reports it so `ZoomLod` branches can select
    /// their visible child. `None` (default) keeps the scale at `1.0`.
    pub zoom_binding: Option<String>,
    /// Explicit logical-pixel safe-area insets `[top, right, bottom, left]`.
    /// Merged with OS safe-area every frame by the runtime. `None` (default)
    /// leaves existing apps unchanged.
    pub safe_area: Option<[u32; 4]>,
    /// Action invoked on a native close request. Returning `false` from the
    /// action keeps the window alive (e.g. to show a save dialog). `None`
    /// (default) accepts the close as before.
    pub close_action: Option<String>,
    /// Pause redraws and canvas `draw_canvas` callbacks while the OS reports
    /// the window as occluded/minimized (`WindowEvent::Occluded(true)`).
    /// Defaults to `true`; set `false` to opt out (e.g. for continuous capture).
    pub pause_when_occluded: bool,
    /// Optional RGBA window/dock icon applied at creation.
    pub icon: Option<WindowIcon>,
    /// Layout / reading direction for this window (`Ltr` or `Rtl`, REQ-687).
    pub text_direction: crate::rtl_layout::TextDirection,
    /// Preferred swapchain presentation mode (`AutoVsync` by default).
    pub present_mode: PresentModePreference,
    /// Optional path to persist and restore native window geometry (`REQ-655`).
    pub restore_geometry: Option<std::path::PathBuf>,
}

/// Persisted native window geometry (`REQ-655`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowGeometry {
    pub width: f64,
    pub height: f64,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
}

impl WindowGeometry {
    /// Clamp size and position so the restored window fits within a visible monitor.
    pub fn clamp_to_monitor(
        self,
        mon_x: i32,
        mon_y: i32,
        mon_w: u32,
        mon_h: u32,
        min_w: f64,
        min_h: f64,
    ) -> Self {
        self.clamp_to_monitor_with_scale(mon_x, mon_y, mon_w, mon_h, 1.0, min_w, min_h)
    }

    /// Clamp logical size and physical position against a monitor's physical
    /// bounds and DPI scale factor.
    #[allow(clippy::too_many_arguments)]
    pub fn clamp_to_monitor_with_scale(
        mut self,
        mon_x: i32,
        mon_y: i32,
        mon_w: u32,
        mon_h: u32,
        scale_factor: f64,
        min_w: f64,
        min_h: f64,
    ) -> Self {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let max_w = (f64::from(mon_w.max(1)) / scale).max(1.0);
        let max_h = (f64::from(mon_h.max(1)) / scale).max(1.0);
        self.width = if self.width.is_finite() {
            self.width.clamp(min_w.min(max_w), max_w)
        } else {
            min_w.min(max_w)
        };
        self.height = if self.height.is_finite() {
            self.height.clamp(min_h.min(max_h), max_h)
        } else {
            min_h.min(max_h)
        };
        if let (Some(x), Some(y)) = (self.x, self.y) {
            let phys_w = (self.width * scale).round() as i32;
            let phys_h = (self.height * scale).round() as i32;
            let max_x = mon_x + (mon_w as i32 - phys_w).max(0);
            let max_y = mon_y + (mon_h as i32 - phys_h).max(0);
            self.x = Some(x.clamp(mon_x, max_x));
            self.y = Some(y.clamp(mon_y, max_y));
        }
        self
    }

    /// Pick the intersecting monitor from `(mon_x, mon_y, mon_w, mon_h, scale)`
    /// and clamp into it, or return `None` if the restored position is
    /// completely off-screen.
    pub fn clamp_to_available_monitors(
        self,
        monitors: &[(i32, i32, u32, u32, f64)],
        min_w: f64,
        min_h: f64,
    ) -> Option<Self> {
        let (rx, ry) = self.x.zip(self.y)?;
        for &(mx, my, mw, mh, scale) in monitors {
            let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
            let pw = (self.width * s).round().max(1.0) as i32;
            let ph = (self.height * s).round().max(1.0) as i32;
            let m_right = mx.saturating_add(mw as i32);
            let m_bottom = my.saturating_add(mh as i32);
            let w_right = rx.saturating_add(pw);
            let w_bottom = ry.saturating_add(ph);
            if rx < m_right && w_right > mx && ry < m_bottom && w_bottom > my {
                return Some(self.clamp_to_monitor_with_scale(mx, my, mw, mh, s, min_w, min_h));
            }
        }
        None
    }

    /// Load persisted geometry from disk, returning `None` if absent or invalid.
    pub fn load_from_path(path: &std::path::Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        let parsed: Self = serde_json::from_str(&raw).ok()?;
        if !parsed.width.is_finite()
            || !parsed.height.is_finite()
            || parsed.width <= 0.0
            || parsed.height <= 0.0
        {
            return None;
        }
        Some(parsed)
    }

    /// Persist geometry to disk atomically (temp -> sync -> replace -> sync_dir).
    pub fn save_to_path(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        static TEMP_GEOM_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let (temporary, mut file) = loop {
            let id = TEMP_GEOM_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let temporary = parent.join(format!(".ame-geom-{}-{id}.tmp", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
            {
                Ok(f) => break (temporary, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let res = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            crate::atomic_file::replace_file(&temporary, path)?;
            crate::atomic_file::sync_directory(parent)
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        res
    }
}

impl WindowConfig {
    /// Declare the host's preferred locale for this window.
    ///
    /// Accepts BCP-47 tags (`ja`, `en-US`, `zh-Hant-TW`), POSIX/OS spellings
    /// (`ja_JP.UTF-8`) and `Accept-Language` priority lists. The declared value
    /// is negotiated against the app's available catalogs; it is not itself a
    /// promise that a catalog exists. `WindowConfig::default()` has no locale.
    pub fn locale(mut self, preference: impl Into<String>) -> Self {
        self.locale = Some(preference.into());
        self
    }

    /// Declare the boolean binding that marks the window as modified.
    /// `AmeRuntime::window_modified()` reads it so the native title shows `*`.
    pub fn modified_binding(mut self, name: impl Into<String>) -> Self {
        self.modified_binding = Some(name.into());
        self
    }

    /// Declare the Float binding that holds the app's current zoom scale.
    /// `AmeRuntime::zoom_scale()` reads it so `ZoomLod` branches can gate their
    /// detail child. Non-finite values fall back to `1.0` at read time.
    pub fn zoom_binding(mut self, name: impl Into<String>) -> Self {
        self.zoom_binding = Some(name.into());
        self
    }

    /// Reserve logical-pixel safe-area insets `[top, right, bottom, left]`.
    pub fn safe_area(mut self, insets: [u32; 4]) -> Self {
        self.safe_area = Some(insets);
        self
    }

    /// Declare the action to run on a native close request.
    pub fn close_action(mut self, name: impl Into<String>) -> Self {
        self.close_action = Some(name.into());
        self
    }

    /// Control whether redraws and canvas draw callbacks pause while occluded.
    pub fn pause_when_occluded(mut self, pause: bool) -> Self {
        self.pause_when_occluded = pause;
        self
    }

    /// Persist and restore native window geometry at `path` (`REQ-655`).
    pub fn restore_geometry(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.restore_geometry = Some(path.into());
        self
    }

    /// Set the native window/dock icon.
    pub fn icon(mut self, icon: WindowIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Set the window's layout direction (`Ltr` or `Rtl`).
    pub fn text_direction(mut self, direction: crate::rtl_layout::TextDirection) -> Self {
        self.text_direction = direction;
        self
    }

    /// Set the preferred swapchain presentation mode (`AutoVsync`, `Mailbox`, etc.).
    pub fn present_mode(mut self, mode: PresentModePreference) -> Self {
        self.present_mode = mode;
        self
    }
}

/// A native placement preset for a runtime window configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowPlacement {
    /// Keep the current native window position.
    Current,
    /// Center the window within the available work area of the monitor it is
    /// currently on. Ideal for search-style panels.
    Center,
    /// Move to the bottom-right of the current display, with a small margin.
    BottomRight,
    /// Restore the position saved before the last floating placement.
    Restore,
    /// Place the native window at an explicit desktop position in physical
    /// pixels. This is useful for floating tool windows anchored to a drag
    /// location or another native window.
    AtPhysical { x: i32, y: i32 },
}

/// Optional native window changes that an app can request while it is running.
/// A `None` field leaves that native property alone.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WindowRuntimeConfig {
    /// Requested logical width and height.
    pub size: Option<(f64, f64)>,
    /// Requested minimum logical width and height.
    pub min_size: Option<(f64, f64)>,
    /// Requested maximum logical width and height. Values below the active
    /// minimum are raised to that minimum to avoid contradictory OS limits.
    pub max_size: Option<(f64, f64)>,
    /// Whether the window should remain above ordinary windows.
    pub always_on_top: Option<bool>,
    /// Whether to show the native window frame and title bar.
    pub decorations: Option<bool>,
    /// Native placement for floating utility windows.
    pub placement: Option<WindowPlacement>,
    /// Optional content width / height ratio. The window runtime corrects
    /// interactive resizes to preserve this ratio while it is active.
    pub aspect_ratio: Option<f64>,
}

/// One command in an operating-system menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenuItem {
    /// Stable identifier returned to [`crate::app::App::on_native_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
    /// Optional keyboard accelerator. Use the same shortcut syntax as app
    /// shortcuts (for example, `Primary+S`) so the menu and command share one
    /// binding vocabulary.
    pub shortcut: Option<crate::event::Shortcut>,
    /// Optional checkable state (`Some(true/false)` renders a check menu item) (#108).
    pub checked: Option<bool>,
    /// Whether this entry is a menu separator (#108).
    pub separator: bool,
    /// Optional nested submenu items (#108).
    pub submenu: Vec<NativeMenuItem>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn native_menu_accelerator(
    shortcut: &crate::event::Shortcut,
) -> Result<muda::accelerator::KeyAccelerator, String> {
    let mut modifiers = Vec::with_capacity(4);
    if shortcut.modifiers.control {
        modifiers.push("ctrl");
    }
    if shortcut.modifiers.shift {
        modifiers.push("shift");
    }
    if shortcut.modifiers.alt {
        modifiers.push("alt");
    }
    if shortcut.modifiers.super_key {
        modifiers.push("meta");
    }
    let pattern = if modifiers.is_empty() {
        shortcut.key.clone()
    } else {
        format!("{}+{}", modifiers.join("+"), shortcut.key)
    };
    pattern.parse().map_err(|error| {
        format!(
            "unsupported native menu shortcut `{}`: {error}",
            shortcut.key
        )
    })
}

impl NativeMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
            shortcut: None,
            checked: None,
            separator: false,
            submenu: Vec::new(),
        }
    }

    /// Builds a native menu item from the shared command declaration.
    pub fn from_command(command: &crate::command::Command) -> Self {
        Self {
            id: command.id().to_owned(),
            label: command.label().to_owned(),
            enabled: command.is_enabled(),
            shortcut: command.shortcuts().first().cloned(),
            checked: None,
            separator: false,
            submenu: Vec::new(),
        }
    }

    /// Creates a separator item (#108).
    pub fn separator() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            enabled: false,
            shortcut: None,
            checked: None,
            separator: true,
            submenu: Vec::new(),
        }
    }

    /// Creates a nested submenu (#108).
    pub fn submenu(label: impl Into<String>, items: Vec<NativeMenuItem>) -> Self {
        Self {
            id: String::new(),
            label: label.into(),
            enabled: true,
            shortcut: None,
            checked: None,
            separator: false,
            submenu: items,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Sets the menu accelerator using the app shortcut grammar, such as
    /// `Primary+S`, `Ctrl+Shift+P`, or `F5`.
    pub fn shortcut(mut self, pattern: &str) -> Result<Self, String> {
        let shortcut = crate::event::Shortcut::parse(pattern)?;
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        native_menu_accelerator(&shortcut)?;
        self.shortcut = Some(shortcut);
        Ok(self)
    }
}

/// A titled group of commands displayed in the native application menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenu {
    pub title: String,
    pub items: Vec<NativeMenuItem>,
}

impl NativeMenu {
    pub fn new(title: impl Into<String>, items: Vec<NativeMenuItem>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
}

/// One command shown in a system-tray context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    /// Stable identifier passed to [`crate::app::App::on_tray_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
}

impl TrayMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Static system-tray configuration created when the native event loop starts.
/// Icon bytes are unpremultiplied RGBA pixels, row-major, with dimensions in
/// physical pixels. Tray menus are currently fixed for the lifetime of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTrayConfig {
    pub tooltip: String,
    pub icon_rgba: Vec<u8>,
    pub icon_width: u32,
    pub icon_height: u32,
    pub items: Vec<TrayMenuItem>,
}

impl SystemTrayConfig {
    pub fn new(
        tooltip: impl Into<String>,
        icon_rgba: Vec<u8>,
        icon_width: u32,
        icon_height: u32,
        items: Vec<TrayMenuItem>,
    ) -> Self {
        Self {
            tooltip: tooltip.into(),
            icon_rgba,
            icon_width,
            icon_height,
            items,
        }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Ame UI".to_owned(),
            width: 960.0,
            height: 640.0,
            min_width: 320.0,
            min_height: 240.0,
            max_size: None,
            titlebar_hidden: false,
            csd: false,
            csd_corner_radius: 14.0,
            csd_shadow: true,
            transparent: false,
            always_on_top: false,
            default_cursor: None,
            placement: WindowPlacement::Current,
            locale: None,
            modified_binding: None,
            zoom_binding: None,
            safe_area: None,
            close_action: None,
            pause_when_occluded: true,
            icon: None,
            text_direction: crate::rtl_layout::TextDirection::Ltr,
            present_mode: PresentModePreference::AutoVsync,
            restore_geometry: None,
        }
    }
}

/// The current drawable area, in platform-independent logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}
