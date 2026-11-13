/// Initial native window settings for an Ame application.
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
    /// Request a transparent native window. Platform compositors may limit
    /// how transparency is presented.
    pub transparent: bool,
    /// Request that the window remain above normal windows. The OS may ignore it.
    pub always_on_top: bool,
}

/// A native placement preset for a runtime window configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowPlacement {
    /// Keep the current native window position.
    Current,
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
    /// Stable identifier returned to [`App::on_native_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
    /// Optional keyboard accelerator. Use the same shortcut syntax as app
    /// shortcuts (for example, `Primary+S`) so the menu and command share one
    /// binding vocabulary.
    pub shortcut: Option<crate::event::Shortcut>,
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
        }
    }

    /// Builds a native menu item from the shared command declaration.
    pub fn from_command(command: &crate::command::Command) -> Self {
        Self {
            id: command.id().to_owned(),
            label: command.label().to_owned(),
            enabled: command.is_enabled(),
            shortcut: command.shortcuts().first().cloned(),
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets the menu accelerator using the app shortcut grammar, such as
    /// `Primary+S`, `Ctrl+Shift+P`, or `F5`.
    pub fn shortcut(mut self, pattern: &str) -> Result<Self, String> {
        let shortcut = crate::event::Shortcut::parse(pattern)?;
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
    /// Stable identifier passed to [`App::on_tray_menu_action`].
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
            transparent: false,
            always_on_top: false,
        }
    }
}

/// The current drawable area, in platform-independent logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}
