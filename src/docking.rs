use std::{
    collections::{HashMap, HashSet},
    sync::atomic::AtomicU64,
};

use serde::{Deserialize, Serialize};

use crate::{
    event::{ActionValue, DropPosition},
    state::{State, StateContext},
    view::{StackAxis, View},
};

mod geometry;
mod group;
mod layout;
mod view;

pub use geometry::*;
pub use view::dock_binding_action_view;

/// Serializable topology for a docked workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockLayout {
    #[serde(default = "default_layout_version")]
    version: u32,
    root: DockNode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    maximized_panel: Option<String>,
}

/// One branch of a dock workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DockNode {
    Tabs {
        id: String,
        panels: Vec<String>,
        active: String,
    },
    Split {
        id: String,
        axis: StackAxis,
        ratio: f32,
        first: Box<DockNode>,
        second: Box<DockNode>,
    },
}

/// Panel content supplied by the app for a particular layout build.
pub struct DockPanel {
    pub title: String,
    pub content: View,
}

/// A state-backed docking workspace that rebuilds its view from the current
/// layout and applies tab, split, and drop interactions automatically.
///
/// Applications still own panel contents and persistence. Keep a clone of
/// [`Self::layout_state`] when the workspace topology should be saved or
/// restored with the rest of the app's state.
#[derive(Clone)]
pub struct DockWorkspace {
    layout: State<DockLayout>,
    last_error: std::sync::Arc<std::sync::Mutex<Option<DockError>>>,
}

/// Shared docking state for several independently rendered native windows.
///
/// Each window gets a [`DockWorkspaceWindow`] view into the same state map.
/// Drop actions can therefore move a panel from another workspace by its
/// globally unique panel ID while updating both layouts in one state change.
#[derive(Clone)]
pub struct DockWorkspaceGroup {
    layouts: State<HashMap<String, DockLayout>>,
    last_error: std::sync::Arc<std::sync::Mutex<Option<DockError>>>,
    emptied_workspaces: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    next_floating_window_id: std::sync::Arc<AtomicU64>,
}

/// The docking workspace rendered inside one managed native window.
#[derive(Clone)]
pub struct DockWorkspaceWindow {
    group: DockWorkspaceGroup,
    key: String,
}

/// Dock layout interactions reported to the app.
#[derive(Debug, Clone, PartialEq)]
pub enum DockAction {
    /// Select an already-open tab.
    ActivatePanel { tab_group: String, panel: String },
    /// Update a split divider ratio.
    ResizeSplit { split: String, ratio: f32 },
    /// Move a panel into a tab group or create a split at its edge.
    DropPanel {
        tab_group: String,
        panel: String,
        position: DropPosition,
    },
    /// Close a panel. A workspace group removes the native workspace when its
    /// final panel closes.
    ClosePanel { panel: String },
    /// Reopen a registered panel in a tab group and make it active.
    OpenPanel { tab_group: String, panel: String },
    /// Temporarily maximize a panel to fill the dock workspace, or restore
    /// the original split/tab layout when it is already maximized (REQ-723).
    ToggleMaximizePanel { panel: String },
}

/// Which side of a tab group receives a newly split panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    Before,
    After,
}

/// Invalid or inapplicable docking operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockError {
    InvalidId(String),
    InvalidWorkspaceKey(String),
    DuplicateWorkspaceKey(String),
    MissingWorkspace(String),
    DuplicateNodeId(String),
    DuplicatePanelId(String),
    EmptyTabGroup(String),
    MissingActivePanel { group: String, panel: String },
    InvalidSplitRatio(String),
    UnsupportedVersion(u32),
    InvalidDocument(String),
    Serialization(String),
    TreeTooDeep,
    TooManyNodes,
    MissingPanel(String),
    MissingTabGroup(String),
    MissingSplit(String),
    MissingPanelView(String),
    UnexpectedPanelView(String),
    CannotSplitOnlyPanelFromGroup,
    CannotRemoveLastPanel,
    WindowOpenNotQueued(String),
    ConcurrentWorkspaceChange(String),
}

#[cfg(test)]
#[path = "docking/tests.rs"]
mod tests;

mod part01;
pub use part01::*;
mod part02;
pub use layout::*;
pub use part02::*;
