//! Pure Raycast-style keyboard navigation model for a launcher palette.
//!
//! The model owns exactly three pieces of launcher state — the selected result
//! index, the query text, and the current result count — plus a few policy knobs
//! (edge behaviour, page size, visibility). Every key press is decoded into a
//! [`NavKey`] and produces one deterministic [`NavEffect`]; the host applies the
//! effect and reads the accessors back. Nothing here touches winit, a renderer,
//! a text field, the clock or the filesystem, so the whole navigation contract
//! is headless-testable (see `tests/measurement/req_launcher_input.rs`).
//!
//! Semantics worth calling out:
//! * Relative steps (arrows, Tab, Ctrl+N/P/J/K, PageUp/Down) honour
//!   [`EdgeBehavior`]: `Wrap` uses modular arithmetic, `Clamp` saturates at the
//!   ends. Absolute jumps (`Home`/`End`) always clamp.
//! * `Escape` is two-stage: the first press clears a non-empty query
//!   ([`NavEffect::ClearQuery`]), the next press hides the launcher
//!   ([`NavEffect::Hide`]). An empty query hides immediately.
//! * Any real query change resets the selection to index 0. This also applies
//!   to host-driven [`LauncherInput::set_query`] (e.g. paste) and to a shrinking
//!   [`LauncherInput::set_result_count`], whose stale index is clamped back into
//!   range. Zero results make every navigation/open key a no-op.
//! * `Cmd+K` is the "focus search" reset: clear query, reselect index 0.
//!
//! HONEST SCOPE / RESIDUAL: this is a state machine, not a widget. It does not
//! filter results (the host supplies `result_count`), does not own a real text
//! buffer with IME/composition, does not register OS hotkeys and does not
//! animate the hide transition. Hosts must decode their own OS key events into
//! [`NavKey`] (or use [`LauncherInput::handle_key`]) and feed result counts in.

use crate::event::KeyModifiers;

/// Default number of rows a PageUp/PageDown step moves.
pub const DEFAULT_PAGE_SIZE: usize = 10;

/// What a relative navigation step does at the first/last result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeBehavior {
    /// Step past the last result wraps to the first (and vice versa).
    Wrap,
    /// Step stops at the boundary; a further step is a no-op.
    Clamp,
}

impl Default for EdgeBehavior {
    fn default() -> Self {
        Self::Wrap
    }
}

/// A decoded launcher navigation key.
///
/// The dedicated variants keep the state machine independent of winit key-name
/// strings; [`NavKey::from_key`] bridges host key names + modifiers into them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    /// Printable character appended to the query.
    Char(char),
    /// Remove the last query character.
    Backspace,
    /// ArrowUp (or Ctrl+P / Ctrl+K).
    Up,
    /// ArrowDown (or Ctrl+N / Ctrl+J / Tab).
    Down,
    /// First result (absolute, clamps).
    Home,
    /// Last result (absolute, clamps).
    End,
    /// Tab: same as ArrowDown in this model.
    Tab,
    /// Move up by the configured page size.
    PageUp,
    /// Move down by the configured page size.
    PageDown,
    /// Open the selected result.
    Enter,
    /// Two-stage escape: clear query, then hide.
    Escape,
    /// Ctrl+N — down (with Ctrl+P).
    CtrlN,
    /// Ctrl+P — up (with Ctrl+K).
    CtrlP,
    /// Ctrl+J — vim down.
    CtrlJ,
    /// Ctrl+K — vim up.
    CtrlK,
    /// Cmd/Super+K — focus search (clear query + reset selection).
    CmdK,
}

impl NavKey {
    /// Decode a host key name and modifier mask.
    ///
    /// Both winit-style `"Named(ArrowDown)"` names and bare `"ArrowDown"` /
    /// single-character names are accepted. Ctrl+N/P/J/K and Cmd+K are matched
    /// before named/plain keys; any Alt chord, a Ctrl+Cmd chord or a shifted
    /// Ctrl chord is rejected. Shift+printable still yields [`NavKey::Char`].
    /// Unknown or ambiguous keys return `None` so the host may handle them.
    pub fn from_key(key: &str, mods: KeyModifiers) -> Option<Self> {
        let name = key
            .strip_prefix("Named(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or(key);

        if mods.control && !mods.super_key && !mods.alt && !mods.shift {
            return match name {
                "n" | "N" => Some(Self::CtrlN),
                "p" | "P" => Some(Self::CtrlP),
                "j" | "J" => Some(Self::CtrlJ),
                "k" | "K" => Some(Self::CtrlK),
                _ => None,
            };
        }
        if mods.super_key && !mods.control && !mods.alt {
            return match name {
                "k" | "K" => Some(Self::CmdK),
                _ => None,
            };
        }
        // Only bare (or Shift-only) keys may fall through to named/char keys.
        if mods.control || mods.super_key || mods.alt {
            return None;
        }

        match name {
            "ArrowUp" | "Up" => Some(Self::Up),
            "ArrowDown" | "Down" => Some(Self::Down),
            "Home" => Some(Self::Home),
            "End" => Some(Self::End),
            "Tab" => Some(Self::Tab),
            "PageUp" | "Prior" => Some(Self::PageUp),
            "PageDown" | "Next" => Some(Self::PageDown),
            "Enter" | "Return" => Some(Self::Enter),
            "Escape" | "Esc" => Some(Self::Escape),
            "Backspace" => Some(Self::Backspace),
            _ => match (name.chars().next(), name.chars().nth(1)) {
                (Some(ch), None) if !ch.is_control() => Some(Self::Char(ch)),
                _ => None,
            },
        }
    }
}

/// Deterministic, side-effect-free description of what one key did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavEffect {
    /// The highlighted index moved (carries the new index).
    Select(usize),
    /// Enter opened the given index (carries the opened index).
    Open(usize),
    /// Escape (stage 2) hid the launcher.
    Hide,
    /// Escape (stage 1) / Cmd+K cleared the query and reset selection.
    ClearQuery,
    /// Unhandled key, no-op or already at the requested state.
    None,
}

/// Pure launcher navigation state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherInput {
    selected: usize,
    query: String,
    result_count: usize,
    edge: EdgeBehavior,
    page_size: usize,
    visible: bool,
}

impl Default for LauncherInput {
    fn default() -> Self {
        Self::new(0)
    }
}

impl LauncherInput {
    /// Creates a visible launcher with the given number of results, first row
    /// selected, empty query, wraparound edges and a page size of
    /// [`DEFAULT_PAGE_SIZE`].
    pub fn new(result_count: usize) -> Self {
        Self {
            selected: 0,
            query: String::new(),
            result_count,
            edge: EdgeBehavior::default(),
            page_size: DEFAULT_PAGE_SIZE,
            visible: true,
        }
    }

    /// Builder override for the edge behaviour.
    pub fn with_edge_behavior(mut self, edge: EdgeBehavior) -> Self {
        self.edge = edge;
        self
    }

    /// Builder override for the page size (`0` is normalised to `1`).
    pub fn with_page_size(mut self, page_size: usize) -> Self {
        self.page_size = page_size.max(1);
        self
    }

    /// Currently highlighted result index (always `< result_count`, or `0`
    /// when there are no results).
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Current query text.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Number of results the host currently reports.
    pub fn result_count(&self) -> usize {
        self.result_count
    }

    /// Configured edge behaviour.
    pub fn edge_behavior(&self) -> EdgeBehavior {
        self.edge
    }

    /// Effective page size (always at least 1).
    pub fn page_size(&self) -> usize {
        self.page_size
    }

    /// Whether the launcher is currently shown.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Sets the edge behaviour at runtime.
    pub fn set_edge_behavior(&mut self, edge: EdgeBehavior) {
        self.edge = edge;
    }

    /// Sets the page size at runtime (`0` is normalised to `1`).
    pub fn set_page_size(&mut self, page_size: usize) {
        self.page_size = page_size.max(1);
    }

    /// Replaces the query (e.g. paste or host-side completion). A real change
    /// resets the selection to index 0 and reports [`NavEffect::Select(0)`].
    pub fn set_query(&mut self, query: impl Into<String>) -> NavEffect {
        let query = query.into();
        if !self.visible || query == self.query {
            return NavEffect::None;
        }
        self.query = query;
        self.selected = 0;
        NavEffect::Select(0)
    }

    /// Replaces the reported result count, clamping a now-stale selection back
    /// into range. A zero count parks the selection at index 0.
    pub fn set_result_count(&mut self, count: usize) -> NavEffect {
        if count == self.result_count || !self.visible {
            return NavEffect::None;
        }
        self.result_count = count;
        self.clamp_selected()
    }

    /// Shows the launcher again with a fresh empty query and selection 0.
    pub fn show(&mut self) {
        self.visible = true;
        self.query.clear();
        self.selected = 0;
    }

    /// Hides the launcher. Hidden launchers ignore every key until [`Self::show`].
    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Convenience host entry point: decode a raw key name + modifiers and
    /// handle it. Unmapped keys are ignored ([`NavEffect::None`]).
    pub fn handle_key(&mut self, key: &str, mods: KeyModifiers) -> NavEffect {
        match NavKey::from_key(key, mods) {
            Some(nav_key) => self.handle(nav_key),
            None => NavEffect::None,
        }
    }

    /// Applies one navigation key and returns its deterministic effect.
    pub fn handle(&mut self, key: NavKey) -> NavEffect {
        if !self.visible {
            return NavEffect::None;
        }
        match key {
            NavKey::Char(ch) => self.push_char(ch),
            NavKey::Backspace => self.backspace(),
            NavKey::Up | NavKey::CtrlP | NavKey::CtrlK => self.step(-1),
            NavKey::Down | NavKey::Tab | NavKey::CtrlN | NavKey::CtrlJ => self.step(1),
            NavKey::PageUp => self.step(-(self.page_size as i128)),
            NavKey::PageDown => self.step(self.page_size as i128),
            NavKey::Home => self.move_to(0),
            NavKey::End => self.move_to(self.result_count.saturating_sub(1)),
            NavKey::Enter => {
                if self.result_count == 0 {
                    NavEffect::None
                } else {
                    NavEffect::Open(self.selected)
                }
            }
            NavKey::Escape => {
                if self.query.is_empty() {
                    self.visible = false;
                    NavEffect::Hide
                } else {
                    self.query.clear();
                    self.selected = 0;
                    NavEffect::ClearQuery
                }
            }
            NavKey::CmdK => {
                self.query.clear();
                self.selected = 0;
                NavEffect::ClearQuery
            }
        }
    }

    /// Clamps the selection into `[0, result_count - 1]` (>= 0 when empty).
    fn clamp_selected(&mut self) -> NavEffect {
        let target = self.selected.min(self.result_count.saturating_sub(1));
        if target == self.selected {
            NavEffect::None
        } else {
            self.selected = target;
            NavEffect::Select(target)
        }
    }

    /// Relative move `delta` rows under the configured edge behaviour.
    fn step(&mut self, delta: i128) -> NavEffect {
        if self.result_count == 0 || delta == 0 {
            return NavEffect::None;
        }
        // i128 keeps the modular arithmetic exact for any usize count and any
        // page size (a `usize::MAX` page must not wrap through `as i64`).
        let count = self.result_count as i128;
        let current = self.selected as i128;
        let next = match self.edge {
            EdgeBehavior::Wrap => (current + delta).rem_euclid(count) as usize,
            EdgeBehavior::Clamp => (current + delta).clamp(0, count - 1) as usize,
        };
        if next == self.selected {
            NavEffect::None
        } else {
            self.selected = next;
            NavEffect::Select(next)
        }
    }

    /// Absolute move, clamped to the last result regardless of edge mode.
    fn move_to(&mut self, index: usize) -> NavEffect {
        if self.result_count == 0 {
            return NavEffect::None;
        }
        let target = index.min(self.result_count - 1);
        if target == self.selected {
            NavEffect::None
        } else {
            self.selected = target;
            NavEffect::Select(target)
        }
    }

    fn push_char(&mut self, ch: char) -> NavEffect {
        if ch.is_control() {
            return NavEffect::None;
        }
        self.query.push(ch);
        self.selected = 0;
        NavEffect::Select(0)
    }

    fn backspace(&mut self) -> NavEffect {
        if self.query.pop().is_none() {
            return NavEffect::None;
        }
        self.selected = 0;
        NavEffect::Select(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_and_zero_results_are_safe() {
        let mut input = LauncherInput::default();
        assert_eq!(input.selected(), 0);
        assert_eq!(input.query(), "");
        assert_eq!(input.result_count(), 0);
        assert_eq!(input.edge_behavior(), EdgeBehavior::Wrap);
        assert_eq!(input.page_size(), DEFAULT_PAGE_SIZE);
        assert!(input.is_visible());
        assert_eq!(input.handle(NavKey::Down), NavEffect::None);
        assert_eq!(input.handle(NavKey::Enter), NavEffect::None);
        assert_eq!(input.handle(NavKey::End), NavEffect::None);
    }

    #[test]
    fn host_key_names_decode_to_nav_keys() {
        let plain = KeyModifiers::default();
        assert_eq!(
            NavKey::from_key("Named(ArrowDown)", plain),
            Some(NavKey::Down)
        );
        assert_eq!(NavKey::from_key("Named(PageUp)", plain), Some(NavKey::PageUp));
        assert_eq!(NavKey::from_key("x", plain), Some(NavKey::Char('x')));
        assert_eq!(
            NavKey::from_key("n", KeyModifiers::ctrl()),
            Some(NavKey::CtrlN)
        );
        assert_eq!(
            NavKey::from_key(
                "k",
                KeyModifiers {
                    super_key: true,
                    ..KeyModifiers::default()
                }
            ),
            Some(NavKey::CmdK)
        );
        assert_eq!(NavKey::from_key("ArrowLeft", plain), None);
    }
}
