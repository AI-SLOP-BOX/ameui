//! Persistent docking layouts built from tabs and nested split panes.
//!
//! `DockLayout` owns the serializable workspace topology. Applications own
//! panel state and supply panel views when building a frame, keeping document
//! lifetimes separate from layout persistence.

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

mod group;
mod view;

const MIN_SPLIT_RATIO: f32 = 0.05;
const MAX_SPLIT_RATIO: f32 = 0.95;
const MAX_DOCK_DEPTH: usize = 64;
const MAX_DOCK_NODES: usize = 2048;
const MAX_DOCK_ID_LENGTH: usize = 128;
const DOCK_LAYOUT_VERSION: u32 = 1;

/// Serializable topology for a docked workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockLayout {
    #[serde(default = "default_layout_version")]
    version: u32,
    root: DockNode,
}

fn default_layout_version() -> u32 {
    DOCK_LAYOUT_VERSION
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

impl DockWorkspace {
    /// Creates a workspace whose changes invalidate the supplied app context.
    pub fn new(context: &StateContext, layout: DockLayout) -> Self {
        Self {
            layout: context.state(layout),
            last_error: Default::default(),
        }
    }

    /// Returns the shared state used to persist or programmatically change the
    /// workspace topology.
    pub fn layout_state(&self) -> State<DockLayout> {
        self.layout.clone()
    }

    /// Reads the current layout without cloning it.
    pub fn with_layout<R>(&self, read: impl FnOnce(&DockLayout) -> R) -> R {
        self.layout.with(read)
    }

    /// Builds the active panel views and wires all layout interactions back
    /// into this workspace's shared state.
    pub fn to_view(&self, panels: HashMap<String, DockPanel>) -> Result<View, DockError> {
        let layout = self.layout.get();
        let state = self.layout.clone();
        let last_error = std::sync::Arc::clone(&self.last_error);
        layout.to_view(panels, move |action| {
            let mut action = Some(action);
            state.update(|layout| {
                let Some(action) = action.take() else {
                    return false;
                };
                let previous = layout.clone();
                match layout.apply_action(action) {
                    Ok(()) => {
                        *last_error
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner()) = None;
                        *layout != previous
                    }
                    Err(error) => {
                        *last_error
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner()) = Some(error);
                        false
                    }
                }
            });
        })
    }

    /// Returns and clears the last invalid layout interaction error.
    pub fn take_error(&self) -> Option<DockError> {
        self.last_error
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }
}

impl DockPanel {
    pub fn new(title: impl Into<String>, content: impl Into<View>) -> Self {
        Self {
            title: title.into(),
            content: content.into(),
        }
    }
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
}

impl DockAction {
    /// Decode the action emitted when a dragged dock tab is dropped on a
    /// workspace tab group. The caller chooses tab insertion or a split edge.
    pub fn from_drop_event(action_id: &str, value: &ActionValue) -> Option<Self> {
        let tab_group = action_id.strip_prefix("ame.dock.group.")?;
        if tab_group.is_empty() {
            return None;
        }
        let ActionValue::Drop { payload, position } = value else {
            return None;
        };
        let panel = payload.strip_prefix("ame.dock.panel.")?;
        if panel.is_empty() {
            return None;
        }
        Some(Self::DropPanel {
            tab_group: tab_group.to_owned(),
            panel: panel.to_owned(),
            position: *position,
        })
    }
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

impl std::fmt::Display for DockError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId(id) => write!(formatter, "invalid docking ID `{id}`"),
            Self::InvalidWorkspaceKey(key) => {
                write!(formatter, "invalid docking workspace key `{key}`")
            }
            Self::DuplicateWorkspaceKey(key) => {
                write!(formatter, "docking workspace key `{key}` already exists")
            }
            Self::MissingWorkspace(key) => {
                write!(formatter, "docking workspace `{key}` does not exist")
            }
            Self::DuplicateNodeId(id) => write!(formatter, "duplicate docking node ID `{id}`"),
            Self::DuplicatePanelId(id) => write!(formatter, "panel `{id}` appears more than once"),
            Self::EmptyTabGroup(id) => write!(formatter, "tab group `{id}` is empty"),
            Self::MissingActivePanel { group, panel } => {
                write!(
                    formatter,
                    "active panel `{panel}` is missing from tab group `{group}`"
                )
            }
            Self::InvalidSplitRatio(id) => write!(formatter, "split `{id}` has an invalid ratio"),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported docking layout version {version}")
            }
            Self::InvalidDocument(message) => {
                write!(formatter, "invalid docking layout: {message}")
            }
            Self::Serialization(message) => {
                write!(formatter, "could not serialize docking layout: {message}")
            }
            Self::TreeTooDeep => formatter.write_str("docking tree exceeds the maximum depth"),
            Self::TooManyNodes => formatter.write_str("docking tree exceeds the node limit"),
            Self::MissingPanel(id) => write!(formatter, "panel `{id}` is not docked"),
            Self::MissingTabGroup(id) => write!(formatter, "tab group `{id}` does not exist"),
            Self::MissingSplit(id) => write!(formatter, "split `{id}` does not exist"),
            Self::MissingPanelView(id) => write!(formatter, "panel view `{id}` was not supplied"),
            Self::UnexpectedPanelView(id) => {
                write!(formatter, "panel view `{id}` is not in the layout")
            }
            Self::WindowOpenNotQueued(key) => {
                write!(formatter, "could not queue floating window `{key}`")
            }
            Self::ConcurrentWorkspaceChange(key) => write!(
                formatter,
                "workspace `{key}` changed while rolling back a rejected detach"
            ),
            Self::CannotSplitOnlyPanelFromGroup => {
                formatter.write_str("the only panel in a tab group cannot be split beside itself")
            }
            Self::CannotRemoveLastPanel => {
                formatter.write_str("cannot remove the last docked panel")
            }
        }
    }
}

impl std::error::Error for DockError {}

impl DockLayout {
    /// Creates a one-panel workspace.
    pub fn single(
        panel_id: impl Into<String>,
        tab_group_id: impl Into<String>,
    ) -> Result<Self, DockError> {
        Self::tabs(tab_group_id, [panel_id.into()], None)
    }

    /// Creates a tab group. The first panel is active unless `active` is given.
    pub fn tabs<I, K>(
        tab_group_id: impl Into<String>,
        panels: I,
        active: Option<String>,
    ) -> Result<Self, DockError>
    where
        I: IntoIterator<Item = K>,
        K: Into<String>,
    {
        let panels = panels.into_iter().map(Into::into).collect::<Vec<_>>();
        let active = active
            .or_else(|| panels.first().cloned())
            .unwrap_or_default();
        let layout = Self {
            version: DOCK_LAYOUT_VERSION,
            root: DockNode::Tabs {
                id: tab_group_id.into(),
                panels,
                active,
            },
        };
        layout.validate()?;
        Ok(layout)
    }

    /// Combines two validated workspaces in a resizable split.
    pub fn split(
        split_id: impl Into<String>,
        axis: StackAxis,
        ratio: f32,
        first: DockLayout,
        second: DockLayout,
    ) -> Result<Self, DockError> {
        first.validate()?;
        second.validate()?;
        Self::from_root(DockNode::Split {
            id: split_id.into(),
            axis,
            ratio,
            first: Box::new(first.root),
            second: Box::new(second.root),
        })
    }

    /// Builds a layout from a deserialized or manually constructed node tree.
    pub fn from_root(root: DockNode) -> Result<Self, DockError> {
        let layout = Self {
            version: DOCK_LAYOUT_VERSION,
            root,
        };
        layout.validate()?;
        Ok(layout)
    }

    pub fn root(&self) -> &DockNode {
        &self.root
    }

    fn contains_panel(&self, panel: &str) -> bool {
        find_panel_group(&self.root, panel).is_some()
    }

    /// Validate stable IDs, active tabs, ratios, size, depth, and uniqueness.
    pub fn validate(&self) -> Result<(), DockError> {
        if self.version != DOCK_LAYOUT_VERSION {
            return Err(DockError::UnsupportedVersion(self.version));
        }
        fn valid_id(id: &str) -> bool {
            !id.is_empty()
                && id.len() <= MAX_DOCK_ID_LENGTH
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        }
        fn visit(
            node: &DockNode,
            depth: usize,
            count: &mut usize,
            node_ids: &mut HashSet<String>,
            panel_ids: &mut HashSet<String>,
        ) -> Result<(), DockError> {
            if depth > MAX_DOCK_DEPTH {
                return Err(DockError::TreeTooDeep);
            }
            *count += 1;
            if *count > MAX_DOCK_NODES {
                return Err(DockError::TooManyNodes);
            }
            let node_id = match node {
                DockNode::Tabs { id, .. } | DockNode::Split { id, .. } => id,
            };
            if !valid_id(node_id) {
                return Err(DockError::InvalidId(node_id.clone()));
            }
            if !node_ids.insert(node_id.clone()) {
                return Err(DockError::DuplicateNodeId(node_id.clone()));
            }
            match node {
                DockNode::Tabs { id, panels, active } => {
                    if panels.is_empty() {
                        return Err(DockError::EmptyTabGroup(id.clone()));
                    }
                    for panel in panels {
                        if !valid_id(panel) {
                            return Err(DockError::InvalidId(panel.clone()));
                        }
                        if !panel_ids.insert(panel.clone()) {
                            return Err(DockError::DuplicatePanelId(panel.clone()));
                        }
                    }
                    if !panels.iter().any(|panel| panel == active) {
                        return Err(DockError::MissingActivePanel {
                            group: id.clone(),
                            panel: active.clone(),
                        });
                    }
                }
                DockNode::Split {
                    id,
                    ratio,
                    first,
                    second,
                    ..
                } => {
                    if !ratio.is_finite() || !(MIN_SPLIT_RATIO..=MAX_SPLIT_RATIO).contains(ratio) {
                        return Err(DockError::InvalidSplitRatio(id.clone()));
                    }
                    visit(first, depth + 1, count, node_ids, panel_ids)?;
                    visit(second, depth + 1, count, node_ids, panel_ids)?;
                }
            }
            Ok(())
        }

        let mut count = 0;
        visit(
            &self.root,
            0,
            &mut count,
            &mut HashSet::new(),
            &mut HashSet::new(),
        )
    }

    /// Collects every panel ID referenced by this layout, in tree order.
    pub fn panel_ids(&self) -> Vec<String> {
        let mut ids = HashSet::new();
        fn collect(node: &DockNode, ids: &mut HashSet<String>) {
            match node {
                DockNode::Tabs { panels, .. } => ids.extend(panels.iter().cloned()),
                DockNode::Split { first, second, .. } => {
                    collect(first, ids);
                    collect(second, ids);
                }
            }
        }
        collect(&self.root, &mut ids);
        let mut ordered = Vec::new();
        fn visit(node: &DockNode, ordered: &mut Vec<String>, seen: &mut HashSet<String>) {
            match node {
                DockNode::Tabs { panels, .. } => {
                    for panel in panels {
                        if seen.insert(panel.clone()) {
                            ordered.push(panel.clone());
                        }
                    }
                }
                DockNode::Split { first, second, .. } => {
                    visit(first, ordered, seen);
                    visit(second, ordered, seen);
                }
            }
        }
        visit(&self.root, &mut ordered, &mut ids);
        ordered
    }

    pub fn to_json(&self) -> Result<String, DockError> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|error| DockError::Serialization(error.to_string()))
    }

    pub fn from_json(json: &str) -> Result<Self, DockError> {
        let layout: Self = serde_json::from_str(json)
            .map_err(|error| DockError::InvalidDocument(error.to_string()))?;
        layout.validate()?;
        Ok(layout)
    }

    pub fn activate(&mut self, tab_group: &str, panel: &str) -> Result<(), DockError> {
        let group = find_tab_group_mut(&mut self.root, tab_group)
            .ok_or_else(|| DockError::MissingTabGroup(tab_group.to_owned()))?;
        let DockNode::Tabs { panels, active, .. } = group else {
            unreachable!()
        };
        if !panels.iter().any(|candidate| candidate == panel) {
            return Err(DockError::MissingPanel(panel.to_owned()));
        }
        *active = panel.to_owned();
        Ok(())
    }

    pub fn resize_split(&mut self, split: &str, ratio: f32) -> Result<(), DockError> {
        let target = find_split_mut(&mut self.root, split)
            .ok_or_else(|| DockError::MissingSplit(split.to_owned()))?;
        if !ratio.is_finite() {
            return Err(DockError::InvalidSplitRatio(split.to_owned()));
        }
        let DockNode::Split { ratio: current, .. } = target else {
            unreachable!()
        };
        *current = ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        Ok(())
    }

    /// Apply an interaction emitted by [`Self::to_view`]. Drops into the
    /// center of a tab group become tabs; drops in its before/after zones
    /// create a vertical split above or below that group with collision-free
    /// generated node IDs.
    pub fn apply_action(&mut self, action: DockAction) -> Result<(), DockError> {
        match action {
            DockAction::ActivatePanel { tab_group, panel } => self.activate(&tab_group, &panel),
            DockAction::ResizeSplit { split, ratio } => self.resize_split(&split, ratio),
            DockAction::ClosePanel { panel } => self.remove_panel(&panel),
            DockAction::OpenPanel { tab_group, panel } => self.open_panel(&panel, &tab_group),
            DockAction::DropPanel {
                tab_group,
                panel,
                position,
            } => match position {
                DropPosition::Inside => self.dock_as_tab(&panel, &tab_group),
                DropPosition::Before
                | DropPosition::After
                | DropPosition::Left
                | DropPosition::Right
                | DropPosition::Top
                | DropPosition::Bottom => {
                    let split_id = next_generated_node_id(&self.root, "dock_split");
                    let group_id = next_generated_node_id(&self.root, "dock_tabs");
                    let (axis, side) = match position {
                        DropPosition::Before | DropPosition::Top => {
                            (StackAxis::Vertical, DockSide::Before)
                        }
                        DropPosition::After | DropPosition::Bottom => {
                            (StackAxis::Vertical, DockSide::After)
                        }
                        DropPosition::Left => (StackAxis::Horizontal, DockSide::Before),
                        DropPosition::Right => (StackAxis::Horizontal, DockSide::After),
                        DropPosition::Inside => unreachable!(),
                    };
                    self.split_group(&panel, &tab_group, axis, side, split_id, group_id)
                }
            },
        }
    }

    /// Move a panel into an existing tab group and make it active.
    pub fn dock_as_tab(&mut self, panel: &str, target_group: &str) -> Result<(), DockError> {
        let source_group = find_panel_group(&self.root, panel)
            .ok_or_else(|| DockError::MissingPanel(panel.to_owned()))?;
        if find_tab_group(&self.root, target_group).is_none() {
            return Err(DockError::MissingTabGroup(target_group.to_owned()));
        }
        if source_group == target_group {
            return Ok(());
        }
        let Some(mut root) = remove_panel(self.root.clone(), panel) else {
            return Err(DockError::CannotRemoveLastPanel);
        };
        let target = find_tab_group_mut(&mut root, target_group)
            .ok_or_else(|| DockError::MissingTabGroup(target_group.to_owned()))?;
        let DockNode::Tabs { panels, active, .. } = target else {
            unreachable!()
        };
        panels.push(panel.to_owned());
        *active = panel.to_owned();
        let next = Self::from_root(root)?;
        self.root = next.root;
        Ok(())
    }

    /// Split a tab group and place a panel before or after it.
    pub fn split_group(
        &mut self,
        panel: &str,
        target_group: &str,
        axis: StackAxis,
        side: DockSide,
        split_id: impl Into<String>,
        new_group_id: impl Into<String>,
    ) -> Result<(), DockError> {
        let source_group = find_panel_group(&self.root, panel)
            .ok_or_else(|| DockError::MissingPanel(panel.to_owned()))?;
        if find_tab_group(&self.root, target_group).is_none() {
            return Err(DockError::MissingTabGroup(target_group.to_owned()));
        }
        if source_group == target_group
            && matches!(find_tab_group(&self.root, target_group), Some(DockNode::Tabs { panels, .. }) if panels.len() <= 1)
        {
            return Err(DockError::CannotSplitOnlyPanelFromGroup);
        }
        let new_group = DockNode::Tabs {
            id: new_group_id.into(),
            panels: vec![panel.to_owned()],
            active: panel.to_owned(),
        };
        let Some(root) = remove_panel(self.root.clone(), panel) else {
            return Err(DockError::CannotRemoveLastPanel);
        };
        let root = split_target_group(root, target_group, new_group, axis, side, split_id.into())
            .ok_or_else(|| DockError::MissingTabGroup(target_group.to_owned()))?;
        let next = Self::from_root(root)?;
        self.root = next.root;
        Ok(())
    }

    /// Remove a panel, collapsing empty tab groups and redundant splits.
    pub fn remove_panel(&mut self, panel: &str) -> Result<(), DockError> {
        if find_panel_group(&self.root, panel).is_none() {
            return Err(DockError::MissingPanel(panel.to_owned()));
        }
        if panel_ids(&self.root).len() == 1 {
            return Err(DockError::CannotRemoveLastPanel);
        }
        let root =
            remove_panel(self.root.clone(), panel).ok_or(DockError::CannotRemoveLastPanel)?;
        let next = Self::from_root(root)?;
        self.root = next.root;
        Ok(())
    }

    /// Reopens a registered panel in an existing tab group and makes it active.
    /// The panel's view is supplied again when building the next frame.
    pub fn open_panel(&mut self, panel: &str, tab_group: &str) -> Result<(), DockError> {
        if find_panel_group(&self.root, panel).is_some() {
            return Err(DockError::DuplicatePanelId(panel.to_owned()));
        }
        let mut root = self.root.clone();
        let group = find_tab_group_mut(&mut root, tab_group)
            .ok_or_else(|| DockError::MissingTabGroup(tab_group.to_owned()))?;
        let DockNode::Tabs { panels, active, .. } = group else {
            unreachable!()
        };
        panels.push(panel.to_owned());
        *active = panel.to_owned();
        self.root = Self::from_root(root)?.root;
        Ok(())
    }

    /// Compute an atomic transfer of one panel into another window's layout.
    ///
    /// The returned source is `None` when the transferred panel was its last
    /// panel, allowing the host to close that now-empty window. Both resulting
    /// layouts are validated before they are returned; this method never
    /// mutates either input. `position` uses the same center/tab and edge/split
    /// semantics as a drop inside one workspace.
    pub fn transfer_panel_to(
        &self,
        destination: &Self,
        panel: &str,
        target_group: &str,
        position: DropPosition,
    ) -> Result<(Option<Self>, Self), DockError> {
        self.validate()?;
        destination.validate()?;
        if find_panel_group(&self.root, panel).is_none() {
            return Err(DockError::MissingPanel(panel.to_owned()));
        }
        if find_panel_group(&destination.root, panel).is_some() {
            return Err(DockError::DuplicatePanelId(panel.to_owned()));
        }
        if find_tab_group(&destination.root, target_group).is_none() {
            return Err(DockError::MissingTabGroup(target_group.to_owned()));
        }

        let remaining_source = if panel_ids(&self.root).len() == 1 {
            None
        } else {
            let root = remove_panel(self.root.clone(), panel)
                .ok_or_else(|| DockError::MissingPanel(panel.to_owned()))?;
            Some(Self::from_root(root)?)
        };

        let destination_root = match position {
            DropPosition::Inside => {
                let mut root = destination.root.clone();
                let target = find_tab_group_mut(&mut root, target_group)
                    .ok_or_else(|| DockError::MissingTabGroup(target_group.to_owned()))?;
                let DockNode::Tabs { panels, active, .. } = target else {
                    unreachable!()
                };
                panels.push(panel.to_owned());
                *active = panel.to_owned();
                root
            }
            DropPosition::Before
            | DropPosition::After
            | DropPosition::Left
            | DropPosition::Right
            | DropPosition::Top
            | DropPosition::Bottom => {
                let split_id = next_generated_node_id(&destination.root, "dock_split");
                let group_id = next_generated_node_id(&destination.root, "dock_tabs");
                let (axis, side) = match position {
                    DropPosition::Before | DropPosition::Top => {
                        (StackAxis::Vertical, DockSide::Before)
                    }
                    DropPosition::After | DropPosition::Bottom => {
                        (StackAxis::Vertical, DockSide::After)
                    }
                    DropPosition::Left => (StackAxis::Horizontal, DockSide::Before),
                    DropPosition::Right => (StackAxis::Horizontal, DockSide::After),
                    DropPosition::Inside => unreachable!(),
                };
                let new_group = DockNode::Tabs {
                    id: group_id,
                    panels: vec![panel.to_owned()],
                    active: panel.to_owned(),
                };
                split_target_group(
                    destination.root.clone(),
                    target_group,
                    new_group,
                    axis,
                    side,
                    split_id,
                )
                .ok_or_else(|| DockError::MissingTabGroup(target_group.to_owned()))?
            }
        };
        let next_destination = Self::from_root(destination_root)?;
        Ok((remaining_source, next_destination))
    }
}

fn find_tab_group<'a>(node: &'a DockNode, id: &str) -> Option<&'a DockNode> {
    match node {
        DockNode::Tabs { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_tab_group(first, id).or_else(|| find_tab_group(second, id))
        }
        _ => None,
    }
}

fn find_tab_group_mut<'a>(node: &'a mut DockNode, id: &str) -> Option<&'a mut DockNode> {
    match node {
        DockNode::Tabs { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_tab_group_mut(first, id).or_else(|| find_tab_group_mut(second, id))
        }
        _ => None,
    }
}

fn find_split_mut<'a>(node: &'a mut DockNode, id: &str) -> Option<&'a mut DockNode> {
    match node {
        DockNode::Split { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_split_mut(first, id).or_else(|| find_split_mut(second, id))
        }
        _ => None,
    }
}

fn find_panel_group<'a>(node: &'a DockNode, panel: &str) -> Option<&'a str> {
    match node {
        DockNode::Tabs { id, panels, .. } if panels.iter().any(|candidate| candidate == panel) => {
            Some(id)
        }
        DockNode::Split { first, second, .. } => {
            find_panel_group(first, panel).or_else(|| find_panel_group(second, panel))
        }
        _ => None,
    }
}

fn remove_panel(node: DockNode, panel: &str) -> Option<DockNode> {
    match node {
        DockNode::Tabs {
            id,
            mut panels,
            mut active,
        } => {
            panels.retain(|candidate| candidate != panel);
            if panels.is_empty() {
                None
            } else {
                if active == panel {
                    active.clone_from(&panels[0]);
                }
                Some(DockNode::Tabs { id, panels, active })
            }
        }
        DockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = remove_panel(*first, panel);
            let second = remove_panel(*second, panel);
            match (first, second) {
                (Some(first), Some(second)) => Some(DockNode::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(node), None) | (None, Some(node)) => Some(node),
                (None, None) => None,
            }
        }
    }
}

fn split_target_group(
    node: DockNode,
    target_group: &str,
    new_group: DockNode,
    split_axis: StackAxis,
    side: DockSide,
    split_id: String,
) -> Option<DockNode> {
    match node {
        DockNode::Tabs { id, panels, active } => {
            let target = DockNode::Tabs {
                id: id.clone(),
                panels,
                active,
            };
            if id != target_group {
                return Some(target);
            }
            let (first, second) = match side {
                DockSide::Before => (new_group, target),
                DockSide::After => (target, new_group),
            };
            Some(DockNode::Split {
                id: split_id,
                axis: split_axis,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            })
        }
        DockNode::Split {
            id,
            axis: parent_axis,
            ratio,
            first,
            second,
        } => {
            if find_tab_group(&first, target_group).is_some() {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first: Box::new(split_target_group(
                        *first,
                        target_group,
                        new_group,
                        split_axis,
                        side,
                        split_id,
                    )?),
                    second,
                })
            } else if find_tab_group(&second, target_group).is_some() {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first,
                    second: Box::new(split_target_group(
                        *second,
                        target_group,
                        new_group,
                        split_axis,
                        side,
                        split_id,
                    )?),
                })
            } else {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first,
                    second,
                })
            }
        }
    }
}

fn panel_ids(node: &DockNode) -> HashSet<String> {
    fn visit(node: &DockNode, ids: &mut HashSet<String>) {
        match node {
            DockNode::Tabs { panels, .. } => ids.extend(panels.iter().cloned()),
            DockNode::Split { first, second, .. } => {
                visit(first, ids);
                visit(second, ids);
            }
        }
    }
    let mut ids = HashSet::new();
    visit(node, &mut ids);
    ids
}

/// Parse the action-view token emitted by a declarative dock view
/// (`__ame_dock__<binding>|<action>|<kind>|<node>`). This is the same wire
/// format the `DockWorkspace::to_action_view` path produces and the same
/// one `.ame` `DockSpace` emits; hosts can call this directly to route the
/// action through the workspace.
///
/// Returns `(binding, action, kind, node, optional_value)`, or `None` if the
/// token is not a dock action id.
pub(crate) fn parse_host_action_id(action_id: &str) -> Option<(String, String, String, String)> {
    let rest = action_id.strip_prefix("__ame_dock__")?;
    let mut parts = rest.splitn(4, '|');
    let binding = parts.next()?.to_owned();
    let action = parts.next()?.to_owned();
    let kind = parts.next()?.to_owned();
    let node = parts.next()?.to_owned();
    if binding.is_empty() || action.is_empty() || kind.is_empty() || node.is_empty() {
        return None;
    }
    Some((binding, action, kind, node))
}

/// Applies a host action encoded in the `payload` to `layout`. Returns the
/// action ID variant decoded, or `None` when `action_id` is not a dock
/// action after all. The returned value retains the caller's binding so
/// the host can persist the string back to the right `String` binding.
pub(crate) fn apply_host_action(
    layout: &mut DockLayout,
    action_id: &str,
    value: Option<&ActionValue>,
) -> Option<DockAction> {
    let (_binding, _action, kind, node) = parse_host_action_id(action_id)?;
    match kind.as_str() {
        "activate" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            let action = DockAction::ActivatePanel {
                tab_group: node,
                panel,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "close" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            let action = DockAction::ClosePanel { panel };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "open" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            // The Select sentinel `__ame_open_panel__` prefixes must not appear here:
            // open events are only delivered for registered closed panels,
            // never for the synthetic sentinel row.
            if panel.starts_with("__ame_open_panel__") {
                return None;
            }
            let action = DockAction::OpenPanel {
                tab_group: node,
                panel,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "resize" => {
            let ratio = value.and_then(|v| match v {
                ActionValue::Number(n) => Some(*n as f32),
                _ => None,
            })?;
            let action = DockAction::ResizeSplit { split: node, ratio };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "drop" => {
            let ActionValue::Drop { payload, position } = value? else {
                return None;
            };
            let panel = payload.strip_prefix("ame.dock.panel.")?;
            if panel.is_empty() {
                return None;
            }
            let action = DockAction::DropPanel {
                tab_group: node,
                panel: panel.to_owned(),
                position: *position,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        _ => None,
    }
}

fn next_generated_node_id(root: &DockNode, prefix: &str) -> String {
    fn collect(node: &DockNode, ids: &mut HashSet<String>) {
        match node {
            DockNode::Tabs { id, .. } | DockNode::Split { id, .. } => {
                ids.insert(id.clone());
            }
        }
        if let DockNode::Split { first, second, .. } = node {
            collect(first, ids);
            collect(second, ids);
        }
    }
    let mut ids = HashSet::new();
    collect(root, &mut ids);
    let mut ordinal = 1u32;
    loop {
        let candidate = format!("{prefix}_{ordinal}");
        if !ids.contains(&candidate) {
            return candidate;
        }
        ordinal = ordinal.saturating_add(1);
    }
}

#[cfg(test)]
#[path = "docking/tests.rs"]
mod tests;
