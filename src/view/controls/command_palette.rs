use super::*;

/// One command offered by a [`CommandPaletteView`]. IDs are stable values the
/// host dispatches on; labels are presentation text and `hint` is an optional
/// right-aligned annotation such as a key binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl CommandEntry {
    /// Creates a command with no hint annotation.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            disabled: false,
            category: None,
            icon: None,
        }
    }

    /// Sets the right-aligned hint annotation (for example a key binding).
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Marks the command as disabled (#116).
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sets an optional category/group label (#116).
    pub fn with_category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// Sets an optional leading icon glyph/label (REQ-751).
    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// A keyboard-first command search: a query row over a filtered command list.
/// The query and highlighted row are node-scoped state, so they survive
/// rebuilds without touching app bindings; choosing a command reports its
/// stable `id` through `on_change` (and the declared action in `.ame`).
#[derive(Default)]
pub struct CommandPaletteView {
    pub(crate) commands: Vec<CommandEntry>,
    pub(crate) action_id: Option<String>,
    pub(crate) placeholder: Option<String>,
    pub(crate) autofocus: bool,
    pub(crate) on_query: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl CommandPaletteView {
    /// Creates a palette offering `commands`.
    pub fn new(commands: impl IntoIterator<Item = CommandEntry>) -> Self {
        Self {
            commands: commands.into_iter().collect(),
            action_id: None,
            placeholder: None,
            autofocus: false,
            on_query: None,
            on_change: None,
        }
    }

    /// Automatically focuses the palette query input when the palette appears.
    pub fn autofocus(mut self, enabled: bool) -> Self {
        self.autofocus = enabled;
        self
    }

    /// Sets the placeholder shown while the query is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Declares the action invoked when a command is chosen. The host
    /// receives the command's stable `id` as the action value.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives query text updates as the user types.
    pub fn on_query(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_query = Some(Box::new(action));
        self
    }

    /// Receives the chosen command's stable `id`.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<CommandPaletteView> for View {
    fn from(palette: CommandPaletteView) -> Self {
        Self::CommandPalette(palette)
    }
}

/// Node-scoped command palette state: the query text, the highlighted
/// row within the current filtered list, and the recently activated
/// command ids (most recent first) that rank first on an empty query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommandPaletteState {
    pub query: String,
    pub selected: usize,
    pub recent: Vec<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}
