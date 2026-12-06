//! Named docking/workspace save & restore core (REQ-546).
//!
//! `DockSpace`/`SplitPane` already describe a live docking tree; this module is
//! deliberately *not* a second docking implementation. It is the pure,
//! deterministic slice an app needs to persist a workspace under a name and
//! bring it back after the screen geometry changes:
//!
//! - [`PanelPlacement`] records how each named panel was laid out
//!   (docked / split / floating / tabbed / hidden).
//! - [`Workspace::save`] produces a serializable [`WorkspaceSnapshot`];
//!   [`Workspace::restore`] rebuilds a workspace against a new [`Viewport`],
//!   clamping every rectangle fully inside it so no panel is left off-screen
//!   after a monitor or resolution change.
//! - [`LayoutPolicy`] optionally tabifies auxiliary panels on narrow
//!   viewports, keeping primary content visible.
//! - Hidden tabs keep their internal state (scroll offset, focus target and
//!   opaque app values) plus the placement to return to, via
//!   [`Workspace::set_hidden`] / [`Workspace::get_hidden_state`].
//!
//! Everything is total: callers feed host geometry in and consume the resolved
//! placements out. There is **no** DockSpace/View/DSL, window-event,
//! mouse/keyboard or persistence-backend wiring here yet, so this is a
//! foundation slice rather than an end-to-end feature.
//!
//! Wiring status: real `DockSpace` save/restore, monitor-change events and
//! persisted storage are still pending; only this pure API and its pins exist
//! today.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Which edge of the dock area a docked panel is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// Orientation of a split placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

/// A finite rectangle in screen coordinates (origin + size).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge (x + width).
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge (y + height).
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// `true` when the whole rectangle lies inside `viewport` (small epsilon to
    /// absorb float round-off from clamping). Non-finite rects never qualify.
    pub fn is_within(self, viewport: Viewport) -> bool {
        const EPS: f32 = 1e-3;
        if !(self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite())
        {
            return false;
        }
        self.x + EPS >= viewport.x
            && self.y + EPS >= viewport.y
            && self.right() <= viewport.x + viewport.width + EPS
            && self.bottom() <= viewport.y + viewport.height + EPS
    }
}

/// Screen geometry of the target monitor: origin + size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// A viewport whose origin is `(0, 0)`.
    pub const fn size(width: f32, height: f32) -> Self {
        Self::new(0.0, 0.0, width, height)
    }
}

/// Sanitizes a coordinate used by the total clamp routine.
fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Clamps `rect` so it lies fully inside `viewport`.
///
/// Oversized rectangles shrink to the viewport (keeping their top-left corner
/// at the viewport origin); otherwise only the position moves. The function is
/// total: NaN/infinite inputs fall back to a finite geometry.
pub fn clamp_rect(rect: Rect, viewport: Viewport) -> Rect {
    let vx = finite_or(viewport.x, 0.0);
    let vy = finite_or(viewport.y, 0.0);
    let vw = finite_or(viewport.width, 0.0).max(0.0);
    let vh = finite_or(viewport.height, 0.0).max(0.0);

    let width = finite_or(rect.width, 0.0).clamp(0.0, vw);
    let height = finite_or(rect.height, 0.0).clamp(0.0, vh);
    let max_x = (vx + vw - width).max(vx);
    let max_y = (vy + vh - height).max(vy);
    let x = finite_or(rect.x, vx).clamp(vx, max_x);
    let y = finite_or(rect.y, vy).clamp(vy, max_y);

    Rect {
        x,
        y,
        width,
        height,
    }
}

/// How a named panel is placed in a workspace. Every variant carries the
/// rectangle it occupied, so restore can clamp all of them uniformly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PanelPlacement {
    Dock {
        side: DockSide,
        rect: Rect,
    },
    Split {
        axis: SplitAxis,
        ratio: f32,
        rect: Rect,
    },
    Float {
        rect: Rect,
    },
    Tab {
        group: String,
        rect: Rect,
    },
    /// Hidden panel: geometry is retained so unhiding restores its position.
    Hidden {
        rect: Rect,
    },
}

impl PanelPlacement {
    /// The rectangle associated with this placement.
    pub fn rect(&self) -> Rect {
        match self {
            Self::Dock { rect, .. }
            | Self::Split { rect, .. }
            | Self::Float { rect }
            | Self::Tab { rect, .. }
            | Self::Hidden { rect } => *rect,
        }
    }

    /// Clamps the contained rectangle into `viewport`, preserving the variant.
    pub fn clamp_to_viewport(&mut self, viewport: Viewport) {
        match self {
            Self::Dock { rect, .. }
            | Self::Split { rect, .. }
            | Self::Float { rect }
            | Self::Tab { rect, .. }
            | Self::Hidden { rect } => *rect = clamp_rect(*rect, viewport),
        }
    }

    pub fn is_hidden(&self) -> bool {
        matches!(self, Self::Hidden { .. })
    }
}

/// Layout importance of a panel, used by narrow-screen tabification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelRole {
    /// Main content that must stay visible on a narrow viewport.
    Primary,
    /// Supporting panel that may be tabified to save space.
    Auxiliary,
}

/// One named panel in a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub placement: PanelPlacement,
    pub role: PanelRole,
}

impl Panel {
    pub fn new(placement: PanelPlacement, role: PanelRole) -> Self {
        Self { placement, role }
    }
}

/// Preserved state of a panel while it is hidden (a hidden tab).
///
/// `restore_placement` remembers where the panel was before hiding so unhiding
/// can put it back; it is consumed on unhide.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PanelState {
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub scroll_offset: f32,
    #[serde(default)]
    pub focus_target: Option<String>,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) restore_placement: Option<PanelPlacement>,
}

fn default_tab_group() -> String {
    "auxiliary".to_string()
}

/// Rules applied while restoring a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutPolicy {
    /// Auxiliary panels become tabs when the viewport width is strictly below
    /// this value. `0.0` (the default) disables tabification.
    #[serde(default)]
    pub tabify_below_width: f32,
    /// Group name assigned to tabified auxiliary panels.
    #[serde(default = "default_tab_group")]
    pub tab_group: String,
}

impl Default for LayoutPolicy {
    fn default() -> Self {
        Self {
            tabify_below_width: 0.0,
            tab_group: default_tab_group(),
        }
    }
}

impl LayoutPolicy {
    pub fn should_tabify(&self, width: f32) -> bool {
        width.is_finite() && width < self.tabify_below_width
    }
}

/// Errors from mutating a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    MissingPanel(String),
    DuplicatePanel(String),
    EmptyName,
}

/// A persisted workspace snapshot. Named so an app can save several layouts
/// and switch between them by restoring a different snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub name: String,
    pub panels: BTreeMap<String, Panel>,
    pub states: BTreeMap<String, PanelState>,
}

/// Applies viewport clamping and (optionally) narrow-screen tabification to a
/// placement. Used for both live placements and the stashed pre-hidden
/// placement, so unhiding after a resolution change also lands on-screen.
fn adapt_placement(
    placement: &mut PanelPlacement,
    role: PanelRole,
    viewport: Viewport,
    policy: &LayoutPolicy,
) {
    placement.clamp_to_viewport(viewport);
    if policy.should_tabify(viewport.width)
        && role == PanelRole::Auxiliary
        && !placement.is_hidden()
    {
        let rect = placement.rect();
        *placement = PanelPlacement::Tab {
            group: policy.tab_group.clone(),
            rect,
        };
    }
}

/// A named set of panels plus their preserved (possibly hidden) state.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    name: String,
    panels: BTreeMap<String, Panel>,
    states: BTreeMap<String, PanelState>,
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            panels: BTreeMap::new(),
            states: BTreeMap::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn panels(&self) -> &BTreeMap<String, Panel> {
        &self.panels
    }

    pub fn panel(&self, name: &str) -> Option<&Panel> {
        self.panels.get(name)
    }

    pub fn panel_mut(&mut self, name: &str) -> Option<&mut Panel> {
        self.panels.get_mut(name)
    }

    pub fn panel_names(&self) -> impl Iterator<Item = &str> {
        self.panels.keys().map(String::as_str)
    }

    /// Registers a named panel. Returns an error on an empty name or a
    /// duplicate, leaving the workspace unchanged.
    pub fn add_panel(
        &mut self,
        name: impl Into<String>,
        placement: PanelPlacement,
        role: PanelRole,
    ) -> Result<(), WorkspaceError> {
        let name = name.into();
        if name.is_empty() {
            return Err(WorkspaceError::EmptyName);
        }
        if self.panels.contains_key(&name) {
            return Err(WorkspaceError::DuplicatePanel(name));
        }
        self.panels.insert(name, Panel::new(placement, role));
        Ok(())
    }

    pub fn remove_panel(&mut self, name: &str) -> Option<Panel> {
        let removed = self.panels.remove(name);
        self.states.remove(name);
        removed
    }

    /// Hides or reveals a panel. Hiding stashes the current placement; revealing
    /// restores it (clamping happens on the next restore against a viewport).
    pub fn set_hidden(&mut self, name: &str, hidden: bool) -> Result<(), WorkspaceError> {
        let panel = self
            .panels
            .get_mut(name)
            .ok_or_else(|| WorkspaceError::MissingPanel(name.to_string()))?;

        if hidden {
            if !panel.placement.is_hidden() {
                let previous = panel.placement.clone();
                panel.placement = PanelPlacement::Hidden {
                    rect: previous.rect(),
                };
                let state = self.states.entry(name.to_string()).or_default();
                state.hidden = true;
                state.restore_placement = Some(previous);
            }
        } else if panel.placement.is_hidden() {
            let state = self.states.entry(name.to_string()).or_default();
            let previous = state
                .restore_placement
                .take()
                .unwrap_or(PanelPlacement::Float {
                    rect: panel.placement.rect(),
                });
            panel.placement = previous;
            state.hidden = false;
        }
        Ok(())
    }

    /// `true` when the named panel is currently hidden.
    pub fn is_hidden(&self, name: &str) -> bool {
        self.panels
            .get(name)
            .map(|p| p.placement.is_hidden())
            .unwrap_or(false)
            || self.states.get(name).map(|s| s.hidden).unwrap_or(false)
    }

    /// Preserved state of a panel, including a hidden tab's scroll/focus/values.
    pub fn get_hidden_state(&self, name: &str) -> Option<&PanelState> {
        self.states.get(name)
    }

    /// Mutable access for hosts recording scroll/focus/value changes while a
    /// tab is hidden.
    pub fn panel_state_mut(&mut self, name: &str) -> Option<&mut PanelState> {
        self.states.get_mut(name)
    }

    /// Serialization-friendly snapshot of the current workspace.
    pub fn save(&self) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            name: self.name.clone(),
            panels: self.panels.clone(),
            states: self.states.clone(),
        }
    }

    /// Rebuilds a workspace from `snapshot` against `new_viewport`, clamping
    /// every panel fully on-screen. Uses the default (no-tabification) policy.
    pub fn restore(snapshot: &WorkspaceSnapshot, new_viewport: Viewport) -> Self {
        Self::restore_with_policy(snapshot, new_viewport, &LayoutPolicy::default())
    }

    /// As [`Self::restore`], but applies `policy` (e.g. narrow-screen
    /// tabification of auxiliary panels).
    pub fn restore_with_policy(
        snapshot: &WorkspaceSnapshot,
        new_viewport: Viewport,
        policy: &LayoutPolicy,
    ) -> Self {
        let mut workspace = Self {
            name: snapshot.name.clone(),
            panels: snapshot.panels.clone(),
            states: snapshot.states.clone(),
        };

        for panel in workspace.panels.values_mut() {
            adapt_placement(&mut panel.placement, panel.role, new_viewport, policy);
        }
        for (name, state) in workspace.states.iter_mut() {
            if let Some(placement) = state.restore_placement.as_mut() {
                let role = snapshot
                    .panels
                    .get(name)
                    .map(|p| p.role)
                    .unwrap_or(PanelRole::Auxiliary);
                adapt_placement(placement, role, new_viewport, policy);
            }
        }

        workspace
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_workspace() -> Workspace {
        let mut ws = Workspace::new("arrange");
        ws.add_panel(
            "timeline",
            PanelPlacement::Dock {
                side: DockSide::Bottom,
                rect: Rect::new(0.0, 900.0, 1920.0, 180.0),
            },
            PanelRole::Primary,
        )
        .unwrap();
        ws.add_panel(
            "mixer",
            PanelPlacement::Float {
                rect: Rect::new(1600.0, 700.0, 500.0, 400.0),
            },
            PanelRole::Auxiliary,
        )
        .unwrap();
        ws.add_panel(
            "browser",
            PanelPlacement::Tab {
                group: "left".to_string(),
                rect: Rect::new(-40.0, 120.0, 240.0, 360.0),
            },
            PanelRole::Auxiliary,
        )
        .unwrap();
        ws
    }

    #[test]
    fn saved_workspace_restores_with_all_panels_on_screen_after_resolution_change() {
        // Completion pin: a saved 1920x1080 workspace restored at 800x600 must
        // leave *every* panel fully inside the new viewport.
        let saved = sample_workspace().save();
        let smaller = Viewport::size(800.0, 600.0);
        let restored = Workspace::restore(&saved, smaller);

        assert_eq!(restored.panel_names().count(), 3);
        for name in restored.panel_names().collect::<Vec<_>>() {
            let rect = restored.panel(name).unwrap().placement.rect();
            assert!(
                rect.is_within(smaller),
                "panel {name} restored off-screen: {rect:?}"
            );
        }
        // The oversized/floating panel must actually shrink, not just move.
        let mixer = restored.panel("mixer").unwrap().placement.rect();
        assert!(mixer.width <= smaller.width && mixer.height <= smaller.height);
        // The left-side tab had a negative x and must be pulled in.
        assert!(restored.panel("browser").unwrap().placement.rect().x >= 0.0);
    }

    #[test]
    fn clamp_rect_moves_partly_offscreen_rect_without_resizing_it() {
        let clamped = clamp_rect(
            Rect::new(1800.0, 500.0, 200.0, 100.0),
            Viewport::size(1920.0, 1080.0),
        );
        assert_eq!(clamped, Rect::new(1720.0, 500.0, 200.0, 100.0));
    }

    #[test]
    fn clamp_rect_shrinks_oversized_rect_to_the_viewport() {
        assert_eq!(
            clamp_rect(
                Rect::new(-100.0, -100.0, 3000.0, 2000.0),
                Viewport::size(800.0, 600.0),
            ),
            Rect::new(0.0, 0.0, 800.0, 600.0),
        );
    }

    #[test]
    fn clamp_rect_respects_a_nonzero_viewport_origin_on_monitor_change() {
        let monitor = Viewport::new(-1920.0, 0.0, 1920.0, 1080.0);
        let clamped = clamp_rect(Rect::new(100.0, 100.0, 200.0, 100.0), monitor);
        assert_eq!(clamped, Rect::new(-200.0, 100.0, 200.0, 100.0));
        assert!(clamped.is_within(monitor));
    }

    #[test]
    fn clamp_rect_is_total_for_non_finite_input() {
        let clamped = clamp_rect(
            Rect::new(f32::NAN, f32::INFINITY, f32::NAN, -5.0),
            Viewport::size(640.0, 480.0),
        );
        assert!(clamped.is_within(Viewport::size(640.0, 480.0)));
        assert!(clamped.width.is_finite() && clamped.height.is_finite());
    }

    #[test]
    fn hidden_tab_state_survives_save_and_restore() {
        // Completion pin: hidden tab internal state must come back intact.
        let mut ws = sample_workspace();
        ws.set_hidden("browser", true).unwrap();
        {
            let state = ws.panel_state_mut("browser").unwrap();
            state.scroll_offset = 128.0;
            state.focus_target = Some("filter_field".to_string());
            state
                .values
                .insert("query".to_string(), "drums".to_string());
        }
        let saved = ws.save();
        let restored = Workspace::restore(&saved, Viewport::size(1024.0, 768.0));

        assert!(restored.is_hidden("browser"));
        assert!(matches!(
            restored.panel("browser").unwrap().placement,
            PanelPlacement::Hidden { .. }
        ));
        let state = restored.get_hidden_state("browser").unwrap();
        assert!(state.hidden);
        assert_eq!(state.scroll_offset, 128.0);
        assert_eq!(state.focus_target.as_deref(), Some("filter_field"));
        assert_eq!(state.values.get("query").map(String::as_str), Some("drums"));
        // The stashed pre-hidden placement is preserved and clamped as well.
        let previous = state.restore_placement.as_ref().unwrap();
        assert!(matches!(previous, PanelPlacement::Tab { .. }));
        assert!(previous.rect().is_within(Viewport::size(1024.0, 768.0)));
    }

    #[test]
    fn unhiding_restores_previous_placement_and_clears_hidden_flag() {
        let mut ws = sample_workspace();
        let original = ws.panel("mixer").unwrap().placement.clone();
        ws.set_hidden("mixer", true).unwrap();
        assert!(ws.is_hidden("mixer"));
        ws.set_hidden("mixer", false).unwrap();

        assert!(!ws.is_hidden("mixer"));
        assert_eq!(ws.panel("mixer").unwrap().placement, original);
        let state = ws.get_hidden_state("mixer").unwrap();
        assert!(!state.hidden);
        assert!(state.restore_placement.is_none());
    }

    #[test]
    fn narrow_viewport_tabifies_auxiliary_panels_but_keeps_primary_content() {
        let saved = sample_workspace().save();
        let policy = LayoutPolicy {
            tabify_below_width: 1000.0,
            ..LayoutPolicy::default()
        };

        let narrow = Workspace::restore_with_policy(&saved, Viewport::size(800.0, 600.0), &policy);
        assert!(matches!(
            narrow.panel("mixer").unwrap().placement,
            PanelPlacement::Tab { ref group, .. } if group == "auxiliary"
        ));
        assert!(matches!(
            narrow.panel("browser").unwrap().placement,
            PanelPlacement::Tab { .. }
        ));
        assert!(matches!(
            narrow.panel("timeline").unwrap().placement,
            PanelPlacement::Dock { .. }
        ));

        // Same policy, wide viewport: floating panel must stay floating.
        let wide = Workspace::restore_with_policy(&saved, Viewport::size(1920.0, 1080.0), &policy);
        assert!(matches!(
            wide.panel("mixer").unwrap().placement,
            PanelPlacement::Float { .. }
        ));
    }

    #[test]
    fn hidden_panel_is_never_tabified_on_a_narrow_viewport() {
        let mut ws = sample_workspace();
        ws.set_hidden("mixer", true).unwrap();
        let saved = ws.save();
        let policy = LayoutPolicy {
            tabify_below_width: 1000.0,
            ..LayoutPolicy::default()
        };
        let restored =
            Workspace::restore_with_policy(&saved, Viewport::size(480.0, 320.0), &policy);
        assert!(matches!(
            restored.panel("mixer").unwrap().placement,
            PanelPlacement::Hidden { .. }
        ));
        // ... but its stashed placement is still clamped/tabified for unhide.
        let previous = restored
            .get_hidden_state("mixer")
            .unwrap()
            .restore_placement
            .as_ref()
            .unwrap();
        assert!(previous.rect().is_within(Viewport::size(480.0, 320.0)));
    }

    #[test]
    fn snapshot_is_a_detached_copy_of_the_live_workspace() {
        let mut ws = sample_workspace();
        let saved = ws.save();
        ws.add_panel(
            "later",
            PanelPlacement::Float {
                rect: Rect::new(10.0, 10.0, 100.0, 100.0),
            },
            PanelRole::Auxiliary,
        )
        .unwrap();
        assert_eq!(saved.name, "arrange");
        assert!(!saved.panels.contains_key("later"));
        assert_eq!(saved.panels.len(), 3);
    }

    #[test]
    fn snapshot_round_trips_through_serde() {
        let mut ws = sample_workspace();
        ws.set_hidden("browser", true).unwrap();
        let saved = ws.save();
        let json = serde_json::to_string(&saved).unwrap();
        let decoded: WorkspaceSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, saved);
        let restored = Workspace::restore(&decoded, Viewport::size(800.0, 600.0));
        assert!(restored.is_hidden("browser"));
    }

    #[test]
    fn invalid_mutations_are_rejected_without_changing_the_workspace() {
        let mut ws = sample_workspace();
        assert_eq!(
            ws.add_panel(
                "timeline",
                PanelPlacement::Float {
                    rect: Rect::new(0.0, 0.0, 1.0, 1.0),
                },
                PanelRole::Primary,
            ),
            Err(WorkspaceError::DuplicatePanel("timeline".to_string()))
        );
        assert_eq!(
            ws.add_panel(
                "",
                PanelPlacement::Float {
                    rect: Rect::new(0.0, 0.0, 1.0, 1.0),
                },
                PanelRole::Primary,
            ),
            Err(WorkspaceError::EmptyName)
        );
        assert_eq!(
            ws.set_hidden("missing", true),
            Err(WorkspaceError::MissingPanel("missing".to_string()))
        );
        assert_eq!(ws.panel_names().count(), 3);
    }
}
