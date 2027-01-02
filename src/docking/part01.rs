pub use super::*;

pub const MIN_SPLIT_RATIO: f32 = 0.05;
pub const MAX_SPLIT_RATIO: f32 = 0.95;
pub const MAX_DOCK_DEPTH: usize = 64;
pub const MAX_DOCK_NODES: usize = 2048;
pub const MAX_DOCK_ID_LENGTH: usize = 128;
pub const DOCK_LAYOUT_VERSION: u32 = 1;

pub fn default_layout_version() -> u32 {
    DOCK_LAYOUT_VERSION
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

    /// Returns the currently maximized panel ID, if any.
    pub fn maximized_panel(&self) -> Option<String> {
        self.layout
            .with(|layout| layout.maximized_panel().map(str::to_owned))
    }

    /// Temporarily maximizes `panel` across the workspace, or restores the
    /// previous split/tab layout if `panel` is already maximized. Returns
    /// `true` if `panel` is now maximized and `false` if restored.
    pub fn toggle_maximize_panel(&self, panel: &str) -> Result<bool, DockError> {
        let mut result = Ok(false);
        let panel_owned = panel.to_owned();
        self.layout.update(|layout| {
            let previous = layout.clone();
            match layout.toggle_maximize_panel(&panel_owned) {
                Ok(maximized) => {
                    result = Ok(maximized);
                    *layout != previous
                }
                Err(error) => {
                    result = Err(error);
                    false
                }
            }
        });
        result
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
            maximized_panel: None,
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
            maximized_panel: None,
        };
        layout.validate()?;
        Ok(layout)
    }

    pub fn root(&self) -> &DockNode {
        &self.root
    }

    /// Project this layout into the pure `pane_ops` tree model (REQ-466).
    pub(crate) fn pane_tree(&self) -> crate::widgets::pane_ops::PaneTree {
        super::group::project_pane_tree(&self.root)
    }

    pub fn contains_panel(&self, panel: &str) -> bool {
        find_panel_group(&self.root, panel).is_some()
    }

    /// Returns the temporarily maximized panel ID, if one is active.
    pub fn maximized_panel(&self) -> Option<&str> {
        self.maximized_panel.as_deref()
    }

    /// Sets or clears the temporarily maximized panel without altering the
    /// underlying split/tab topology.
    pub fn set_maximized_panel(&mut self, panel: Option<&str>) -> Result<(), DockError> {
        match panel {
            Some(panel_id) => {
                let group_id = find_panel_group(&self.root, panel_id)
                    .ok_or_else(|| DockError::MissingPanel(panel_id.to_owned()))?
                    .to_owned();
                self.activate(&group_id, panel_id)?;
                self.maximized_panel = Some(panel_id.to_owned());
            }
            None => {
                self.maximized_panel = None;
            }
        }
        Ok(())
    }

    /// Temporarily maximizes `panel` across the dock workspace, or restores the
    /// original split/tab layout when `panel` is already maximized (REQ-723).
    /// Returns `true` when `panel` becomes maximized, `false` when restored.
    pub fn toggle_maximize_panel(&mut self, panel: &str) -> Result<bool, DockError> {
        if self.maximized_panel.as_deref() == Some(panel) {
            self.maximized_panel = None;
            Ok(false)
        } else {
            self.set_maximized_panel(Some(panel))?;
            Ok(true)
        }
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
                    if !crate::widgets::pane_ops::is_valid_ratio(*ratio)
                        || !(MIN_SPLIT_RATIO..=MAX_SPLIT_RATIO).contains(ratio)
                    {
                        return Err(DockError::InvalidSplitRatio(id.clone()));
                    }
                    visit(first, depth + 1, count, node_ids, panel_ids)?;
                    visit(second, depth + 1, count, node_ids, panel_ids)?;
                }
            }
            Ok(())
        }

        let mut count = 0;
        let mut panel_ids = HashSet::new();
        visit(
            &self.root,
            0,
            &mut count,
            &mut HashSet::new(),
            &mut panel_ids,
        )?;
        if let Some(max_panel) = &self.maximized_panel
            && !panel_ids.contains(max_panel)
        {
            return Err(DockError::MissingPanel(max_panel.clone()));
        }
        Ok(())
    }

    /// Collects every panel ID referenced by this layout, in tree order.
    pub fn panel_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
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
        visit(&self.root, &mut ordered, &mut seen);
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
            DockAction::ClosePanel { panel } => {
                let before = self.pane_tree();
                let closing_group = find_panel_group(&self.root, &panel).map(str::to_owned);
                let closing_group_single = closing_group.as_deref().is_some_and(|group| {
                    matches!(find_tab_group(&self.root, group), Some(DockNode::Tabs { panels, .. }) if panels.len() == 1)
                });
                self.remove_panel(&panel)?;
                if closing_group_single
                    && panel_ids(&self.root).len() > 0
                    && let Some(group) = closing_group
                {
                    let after = self.pane_tree();
                    let expected = crate::widgets::pane_ops::merge_pane(&before, &group);
                    if expected.as_ref() != Some(&after) {
                        return Err(DockError::InvalidDocument(format!(
                            "close of panel `{panel}` left a pane topology outside pane_ops merge"
                        )));
                    }
                }
                Ok(())
            }
            DockAction::OpenPanel { tab_group, panel } => self.open_panel(&panel, &tab_group),
            DockAction::ToggleMaximizePanel { panel } => {
                self.toggle_maximize_panel(&panel).map(|_| ())
            }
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
                    let before = self.pane_tree();
                    let source_group = find_panel_group(&self.root, &panel).map(str::to_owned);
                    let source_group_single = source_group.as_deref().is_some_and(|group| {
                        matches!(find_tab_group(&self.root, group), Some(DockNode::Tabs { panels, .. }) if panels.len() == 1)
                    });
                    let before = if source_group_single
                        && source_group.as_deref() != Some(tab_group.as_str())
                    {
                        let removed = source_group
                            .as_deref()
                            .and_then(|group| crate::widgets::pane_ops::merge_pane(&before, group));
                        match removed {
                            Some(tree) => tree,
                            None => before,
                        }
                    } else {
                        before
                    };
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
                    self.split_group(
                        &panel,
                        &tab_group,
                        axis,
                        side,
                        split_id,
                        group_id.clone(),
                    )?;
                    let axis_char = match axis {
                        StackAxis::Horizontal => 'x',
                        StackAxis::Vertical => 'y',
                    };
                    let expected = crate::widgets::pane_ops::split_leaf(
                        &before,
                        &tab_group,
                        &group_id,
                        axis_char,
                        0.5,
                    )
                    .map(|tree| match side {
                        DockSide::After => tree,
                        DockSide::Before => match tree {
                            crate::widgets::pane_ops::PaneTree::Split {
                                axis,
                                first,
                                second,
                                ratio,
                            } => crate::widgets::pane_ops::PaneTree::Split {
                                axis,
                                first: second,
                                second: first,
                                ratio,
                            },
                            leaf => leaf,
                        },
                    });
                    let after = self.pane_tree();
                    if expected.as_ref() != Some(&after) {
                        return Err(DockError::InvalidDocument(format!(
                            "drop into `{tab_group}` produced a pane topology outside pane_ops split"
                        )));
                    }
                    Ok(())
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
            if let Some(DockNode::Tabs { active, .. }) =
                find_tab_group_mut(&mut self.root, target_group)
            {
                *active = panel.to_owned();
            }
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
        if self.maximized_panel.as_deref() == Some(panel) {
            self.maximized_panel = None;
        }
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
            let mut remaining = Self::from_root(root)?;
            if self.maximized_panel.as_deref() != Some(panel) {
                remaining.maximized_panel = self.maximized_panel.clone();
            }
            Some(remaining)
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
        let mut next_destination = Self::from_root(destination_root)?;
        if let Some(maximized) = &destination.maximized_panel
            && find_panel_group(&next_destination.root, maximized).is_some()
        {
            next_destination.maximized_panel = Some(maximized.clone());
        }
        Ok((remaining_source, next_destination))
    }
}

pub fn find_tab_group<'a>(node: &'a DockNode, id: &str) -> Option<&'a DockNode> {
    match node {
        DockNode::Tabs { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_tab_group(first, id).or_else(|| find_tab_group(second, id))
        }
        _ => None,
    }
}

pub fn find_tab_group_mut<'a>(node: &'a mut DockNode, id: &str) -> Option<&'a mut DockNode> {
    match node {
        DockNode::Tabs { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_tab_group_mut(first, id).or_else(|| find_tab_group_mut(second, id))
        }
        _ => None,
    }
}

pub fn find_split_mut<'a>(node: &'a mut DockNode, id: &str) -> Option<&'a mut DockNode> {
    match node {
        DockNode::Split { id: candidate, .. } if candidate == id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_split_mut(first, id).or_else(|| find_split_mut(second, id))
        }
        _ => None,
    }
}
