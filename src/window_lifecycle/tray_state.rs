use super::WindowManager;

/// One declarative tray menu item (pure descriptor; no native handle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: String,
    pub label: String,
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

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// Declarative system-tray snapshot: icon name, tooltip, menu and visibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub icon: String,
    pub tooltip: String,
    pub items: Vec<TrayMenuItem>,
    pub visible: bool,
}

impl TrayState {
    pub fn new(icon: impl Into<String>, tooltip: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            tooltip: tooltip.into(),
            items: Vec::new(),
            visible: true,
        }
    }

    pub fn with_items(mut self, items: impl Into<Vec<TrayMenuItem>>) -> Self {
        self.items = items.into();
        self
    }

    pub fn hidden(mut self) -> Self {
        self.visible = false;
        self
    }

    /// Apply a desired declarative state to the OS mirror. Returns `true` only
    /// when at least one field changed, so hosts can skip the redundant OS call.
    /// Comparison covers every field including menu order and enabled flags.
    pub fn sync(current: &mut Self, desired: &Self) -> bool {
        if current == desired {
            return false;
        }
        *current = desired.clone();
        true
    }

    /// Derive the declarative tray state from live windows: one menu item per
    /// window plus a disabled placeholder when none are open. The tooltip names
    /// the focused window so focus moves are reflected without an extra call.
    pub fn from_windows(manager: &WindowManager, icon: impl Into<String>) -> Self {
        let icon = icon.into();
        let mut items: Vec<TrayMenuItem> = manager
            .ids()
            .map(|id| {
                TrayMenuItem::new(
                    format!("window-{}", id.get()),
                    format!("Window {}", id.get()),
                )
            })
            .collect();
        if items.is_empty() {
            items.push(TrayMenuItem::new("window-none", "No windows").disabled());
        }
        let tooltip = match manager.focused() {
            Some(id) => format!("{icon} — Window {}", id.get()),
            None => icon.clone(),
        };
        Self {
            icon,
            tooltip,
            items,
            visible: true,
        }
    }
}
