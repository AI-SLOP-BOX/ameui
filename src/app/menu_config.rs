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

#[cfg(all(feature = "tray", any(target_os = "macos", target_os = "windows")))]
pub(crate) fn native_menu_accelerator(
    shortcut: &crate::event::Shortcut,
) -> Result<muda::accelerator::Accelerator, String> {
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
