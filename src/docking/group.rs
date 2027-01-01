//! Shared multi-window docking workspace lifecycle and validation.

use super::*;
#[cfg(test)]
use crate::widgets::pane_ops::PaneTree;
use std::sync::atomic::Ordering;

impl DockWorkspaceGroup {
    /// Project a workspace's tab-group topology into the `pane_ops` tree model.
    ///
    /// Each tab group becomes one [`PaneTree::Leaf`] keyed by its stable group
    /// ID, and every docking split becomes a [`PaneTree::Split`] carrying the
    /// same axis and ratio. This is the bridge that lets the pure split/merge
    /// rewrites in `pane_ops` describe a real docking layout, so a headless
    /// drag-drop gesture can be pinned against the same tree model those
    /// helpers rewrite (REQ-466). Consumed by the drag-drop pin; `allow`
    /// keeps the non-test build warning-free until a renderer consumer lands.
    #[cfg(test)]
    pub(crate) fn pane_tree(&self, key: &str) -> Option<PaneTree> {
        fn project(node: &DockNode) -> PaneTree {
            match node {
                DockNode::Tabs { id, .. } => PaneTree::Leaf(id.clone()),
                DockNode::Split {
                    axis,
                    ratio,
                    first,
                    second,
                    ..
                } => PaneTree::Split {
                    axis: match axis {
                        StackAxis::Horizontal => 'x',
                        StackAxis::Vertical => 'y',
                    },
                    ratio: *ratio,
                    first: Box::new(project(first)),
                    second: Box::new(project(second)),
                },
            }
        }
        self.layouts
            .with(|layouts| layouts.get(key).map(|layout| project(layout.root())))
    }

    /// Creates shared, validated layouts keyed by managed-window key. Panel
    /// IDs must be unique across the group so a drop can identify its source.
    pub fn new<I, K>(context: &StateContext, workspaces: I) -> Result<Self, DockError>
    where
        I: IntoIterator<Item = (K, DockLayout)>,
        K: Into<String>,
    {
        let mut layouts = HashMap::new();
        for (key, layout) in workspaces {
            let key = key.into();
            validate_workspace_key(&key)?;
            layout.validate()?;
            if layouts.insert(key.clone(), layout).is_some() {
                return Err(DockError::DuplicateWorkspaceKey(key));
            }
        }
        validate_workspace_layouts(&layouts)?;
        Ok(Self {
            layouts: context.state(layouts),
            last_error: Default::default(),
            emptied_workspaces: Default::default(),
            next_floating_window_id: std::sync::Arc::new(AtomicU64::new(1)),
        })
    }

    /// Returns the shared state for persistence or coordinated workspace
    /// updates.
    pub fn layout_state(&self) -> State<HashMap<String, DockLayout>> {
        self.layouts.clone()
    }

    /// Creates a window view for an existing workspace key.
    pub fn workspace(&self, key: impl Into<String>) -> Result<DockWorkspaceWindow, DockError> {
        let key = key.into();
        if !self.layouts.with(|layouts| layouts.contains_key(&key)) {
            return Err(DockError::MissingWorkspace(key));
        }
        Ok(DockWorkspaceWindow {
            group: self.clone(),
            key,
        })
    }

    /// Adds a new window workspace while enforcing group-wide panel identity.
    pub fn insert_workspace(
        &self,
        key: impl Into<String>,
        layout: DockLayout,
    ) -> Result<(), DockError> {
        let key = key.into();
        validate_workspace_key(&key)?;
        layout.validate()?;
        let pending_key = key.clone();
        let result = self.update_layouts(|layouts| {
            if layouts.contains_key(&key) {
                return Err(DockError::DuplicateWorkspaceKey(key));
            }
            layouts.insert(key, layout);
            validate_workspace_layouts(layouts)?;
            Ok(((), true))
        });
        if result.is_ok() {
            self.emptied_workspaces
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|pending| pending != &pending_key);
        }
        result
    }

    /// Removes a workspace after its native window closes.
    pub fn remove_workspace(&self, key: &str) -> Result<DockLayout, DockError> {
        let removed = self.update_layouts(|layouts| {
            let removed = layouts
                .remove(key)
                .ok_or_else(|| DockError::MissingWorkspace(key.to_owned()))?;
            Ok((removed, true))
        });
        self.emptied_workspaces
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|pending| pending != key);
        removed
    }

    /// Applies a dock action in the named window. If a dropped panel belongs
    /// to another workspace in this group, the action transfers it atomically.
    pub fn apply_action(&self, key: &str, action: DockAction) -> Result<(), DockError> {
        let emptied_workspace = self.update_layouts(|layouts| {
            if !layouts.contains_key(key) {
                return Err(DockError::MissingWorkspace(key.to_owned()));
            }
            if let DockAction::ClosePanel { panel } = &action {
                let layout = layouts
                    .get(key)
                    .cloned()
                    .ok_or_else(|| DockError::MissingWorkspace(key.to_owned()))?;
                if !layout.contains_panel(panel) {
                    return Err(DockError::MissingPanel(panel.clone()));
                }
                if panel_ids(&layout.root).len() == 1 {
                    layouts.remove(key);
                    return Ok((Some(key.to_owned()), true));
                }
                let mut layout = layout;
                layout.remove_panel(panel)?;
                layouts.insert(key.to_owned(), layout);
                return Ok((None, true));
            }
            if let DockAction::DropPanel {
                tab_group,
                panel,
                position,
            } = &action
                && !layouts[key].contains_panel(panel)
            {
                let source_key = layouts
                    .iter()
                    .find_map(|(candidate, layout)| {
                        (candidate != key && layout.contains_panel(panel))
                            .then(|| candidate.clone())
                    })
                    .ok_or_else(|| DockError::MissingPanel(panel.clone()))?;
                let source = layouts[&source_key].clone();
                let destination = layouts[key].clone();
                let (remaining_source, next_destination) =
                    source.transfer_panel_to(&destination, panel, tab_group, *position)?;
                let emptied_source = remaining_source.is_none().then(|| source_key.clone());
                if let Some(remaining_source) = remaining_source {
                    layouts.insert(source_key, remaining_source);
                } else {
                    layouts.remove(&source_key);
                }
                layouts.insert(key.to_owned(), next_destination);
                validate_workspace_layouts(layouts)?;
                return Ok((emptied_source, true));
            }

            let changed = {
                let layout = layouts
                    .get_mut(key)
                    .ok_or_else(|| DockError::MissingWorkspace(key.to_owned()))?;
                let previous = layout.clone();
                layout.apply_action(action)?;
                *layout != previous
            };
            validate_workspace_layouts(layouts)?;
            Ok((None, changed))
        })?;
        if let Some(key) = emptied_workspace {
            self.publish_emptied_workspace(key);
        }
        Ok(())
    }

    /// Transfers a panel directly. Returns true when the source workspace was
    /// emptied and removed from the group.
    pub fn transfer_panel(
        &self,
        source_key: &str,
        destination_key: &str,
        panel: &str,
        target_group: &str,
        position: DropPosition,
    ) -> Result<bool, DockError> {
        self.update_layouts(|layouts| {
            if source_key == destination_key {
                return Err(DockError::InvalidDocument(
                    "source and destination workspaces must differ".to_owned(),
                ));
            }
            let source = layouts
                .get(source_key)
                .cloned()
                .ok_or_else(|| DockError::MissingWorkspace(source_key.to_owned()))?;
            let destination = layouts
                .get(destination_key)
                .cloned()
                .ok_or_else(|| DockError::MissingWorkspace(destination_key.to_owned()))?;
            let (remaining_source, next_destination) =
                source.transfer_panel_to(&destination, panel, target_group, position)?;
            let emptied = remaining_source.is_none();
            if let Some(remaining_source) = remaining_source {
                layouts.insert(source_key.to_owned(), remaining_source);
            } else {
                layouts.remove(source_key);
            }
            layouts.insert(destination_key.to_owned(), next_destination);
            validate_workspace_layouts(layouts)?;
            Ok((emptied.then(|| source_key.to_owned()), true))
        })
        .map(|emptied_key| {
            if let Some(key) = emptied_key {
                self.publish_emptied_workspace(key);
                true
            } else {
                false
            }
        })
    }

    /// Detaches a panel into a new workspace intended for a floating native
    /// window. The new workspace is installed atomically before returning;
    /// hosts can then open it with [`crate::app::WindowManager::open`] and
    /// build its view with [`Self::workspace`]. Returns true when the source
    /// workspace lost its last panel and should be closed.
    pub fn detach_panel_to_new_workspace(
        &self,
        source_key: &str,
        floating_key: &str,
        panel: &str,
    ) -> Result<bool, DockError> {
        let emptied = self.update_layouts(|layouts| {
            if source_key == floating_key {
                return Err(DockError::InvalidDocument(
                    "source and floating workspaces must differ".to_owned(),
                ));
            }
            validate_workspace_key(floating_key)?;
            if layouts.contains_key(floating_key) {
                return Err(DockError::DuplicateWorkspaceKey(floating_key.to_owned()));
            }
            let source = layouts
                .get(source_key)
                .cloned()
                .ok_or_else(|| DockError::MissingWorkspace(source_key.to_owned()))?;
            if !source.contains_panel(panel) {
                return Err(DockError::MissingPanel(panel.to_owned()));
            }

            let source_is_empty = panel_ids(&source.root).len() == 1;
            let remaining_source = if source_is_empty {
                None
            } else {
                let root = remove_panel(source.root.clone(), panel)
                    .ok_or_else(|| DockError::MissingPanel(panel.to_owned()))?;
                let mut remaining = DockLayout::from_root(root)?;
                if source.maximized_panel.as_deref() != Some(panel) {
                    remaining.maximized_panel = source.maximized_panel.clone();
                }
                Some(remaining)
            };
            let floating = DockLayout::single(panel, "floating_tabs")?;

            if let Some(remaining_source) = remaining_source {
                layouts.insert(source_key.to_owned(), remaining_source);
            } else {
                layouts.remove(source_key);
            }
            layouts.insert(floating_key.to_owned(), floating);
            validate_workspace_layouts(layouts)?;
            Ok((source_is_empty.then(|| source_key.to_owned()), true))
        })?;
        self.emptied_workspaces
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|pending| pending != floating_key);

        if let Some(key) = emptied {
            self.publish_emptied_workspace(key);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Detaches a panel, opens its new workspace at the supplied physical
    /// desktop coordinates, and requests closure when the source becomes empty.
    /// If the native open request cannot be queued, the workspace change is
    /// rolled back when no concurrent layout change has occurred. Returns true
    /// when the source workspace was emptied.
    ///
    /// Coordinates are passed through unchanged. Use
    /// [`Self::detach_panel_to_floating_window_in_viewport`] to have the pure
    /// `workspace::clamp_rect` model keep the new window on the target monitor.
    pub fn detach_panel_to_floating_window(
        &self,
        source_key: &str,
        floating_key: &str,
        panel: &str,
        desktop_x: i32,
        desktop_y: i32,
        windows: &crate::app::WindowManager,
    ) -> Result<bool, DockError> {
        self.detach_panel_to_floating_window_inner(
            source_key,
            floating_key,
            panel,
            desktop_x,
            desktop_y,
            windows,
        )
    }

    /// As [`Self::detach_panel_to_floating_window`], but clamps the drop origin
    /// into `viewport` first. The window size comes from the panel's real live
    /// dock rectangle, so the pure `workspace` model drives where the native
    /// floating window opens after a drop near or past a monitor edge.
    #[allow(clippy::too_many_arguments)]
    pub fn detach_panel_to_floating_window_in_viewport(
        &self,
        source_key: &str,
        floating_key: &str,
        panel: &str,
        desktop_x: i32,
        desktop_y: i32,
        viewport: crate::workspace::Viewport,
        windows: &crate::app::WindowManager,
    ) -> Result<bool, DockError> {
        let source = self
            .layouts
            .with(|layouts| layouts.get(source_key).cloned())
            .ok_or_else(|| DockError::MissingWorkspace(source_key.to_owned()))?;
        if !source.contains_panel(panel) {
            return Err(DockError::MissingPanel(panel.to_owned()));
        }
        let (x, y) = clamped_floating_origin(&source, panel, desktop_x, desktop_y, viewport);
        self.detach_panel_to_floating_window_inner(source_key, floating_key, panel, x, y, windows)
    }

    fn detach_panel_to_floating_window_inner(
        &self,
        source_key: &str,
        floating_key: &str,
        panel: &str,
        desktop_x: i32,
        desktop_y: i32,
        windows: &crate::app::WindowManager,
    ) -> Result<bool, DockError> {
        let original_source = self
            .layouts
            .with(|layouts| layouts.get(source_key).cloned())
            .ok_or_else(|| DockError::MissingWorkspace(source_key.to_owned()))?;
        if !original_source.contains_panel(panel) {
            return Err(DockError::MissingPanel(panel.to_owned()));
        }
        let source_will_be_empty = panel_ids(&original_source.root).len() == 1;
        let expected_source = if source_will_be_empty {
            None
        } else {
            let root = remove_panel(original_source.root.clone(), panel)
                .ok_or_else(|| DockError::MissingPanel(panel.to_owned()))?;
            let mut remaining = DockLayout::from_root(root)?;
            if original_source.maximized_panel.as_deref() != Some(panel) {
                remaining.maximized_panel = original_source.maximized_panel.clone();
            }
            Some(remaining)
        };
        let floating = DockLayout::single(panel, "floating_tabs")?;

        let source_emptied = self.detach_panel_to_new_workspace(source_key, floating_key, panel)?;
        if windows.open_at_physical(floating_key, desktop_x, desktop_y) {
            if source_emptied {
                self.request_close_emptied_workspaces(windows);
            }
            return Ok(source_emptied);
        }

        self.update_layouts(|layouts| {
            let floating_matches = layouts.get(floating_key) == Some(&floating);
            let source_matches = match &expected_source {
                Some(expected) => layouts.get(source_key) == Some(expected),
                None => !layouts.contains_key(source_key),
            };
            if !floating_matches || !source_matches {
                return Err(DockError::ConcurrentWorkspaceChange(
                    floating_key.to_owned(),
                ));
            }
            layouts.remove(floating_key);
            layouts.insert(source_key.to_owned(), original_source.clone());
            validate_workspace_layouts(layouts)?;
            Ok(((), true))
        })?;
        if source_emptied {
            self.emptied_workspaces
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|key| key != source_key);
        }
        Err(DockError::WindowOpenNotQueued(floating_key.to_owned()))
    }

    /// Handles an unclaimed release from one of this group's dock tabs by
    /// opening that panel in a new floating workspace. The caller can invoke
    /// this directly from [`crate::app::App::on_internal_drop_released_outside`].
    /// Non-docking payloads are ignored. The returned tuple contains the new
    /// managed-window key and whether the source workspace became empty.
    ///
    /// ```no_run
    /// # use ame_ui::{app::{App, WindowManager}, docking::DockWorkspaceGroup};
    /// # struct Editor { docks: DockWorkspaceGroup, windows: WindowManager }
    /// # impl App for Editor {
    /// #   fn view(&mut self) -> ame_ui::View { ame_ui::View::Spacer }
    /// fn on_internal_drop_released_outside(&mut self, payload: &str, x: i32, y: i32) {
    ///     if let Err(error) = self.docks.detach_dropped_panel_to_floating_window(
    ///         "main", payload, x, y, &self.windows,
    ///     ) {
    ///         eprintln!("could not detach dock panel: {error}");
    ///     }
    /// }
    /// # }
    /// ```
    pub fn detach_dropped_panel_to_floating_window(
        &self,
        source_key: &str,
        payload: &str,
        desktop_x: i32,
        desktop_y: i32,
        windows: &crate::app::WindowManager,
    ) -> Result<Option<(String, bool)>, DockError> {
        let Some(panel) = payload
            .strip_prefix("ame.dock.panel.")
            .filter(|panel| !panel.is_empty())
        else {
            return Ok(None);
        };
        loop {
            let id = self.next_floating_window_id.fetch_add(1, Ordering::Relaxed);
            let floating_key = format!("floating-{id}");
            if windows.is_open(&floating_key)
                || self
                    .layouts
                    .with(|layouts| layouts.contains_key(&floating_key))
            {
                continue;
            }
            let source_emptied = self.detach_panel_to_floating_window(
                source_key,
                &floating_key,
                panel,
                desktop_x,
                desktop_y,
                windows,
            )?;
            return Ok(Some((floating_key, source_emptied)));
        }
    }

    /// Returns and clears the keys of workspaces that lost their last panel
    /// during a cross-window transfer. Hosts can pass each key to
    /// [`crate::app::WindowManager::close`] so the normal close-request policy
    /// runs for the now-empty native window.
    pub fn take_emptied_workspace_keys(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .emptied_workspaces
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Requests normal native-window closure for workspaces that have lost
    /// their last panel. Returns keys whose close request could not be queued;
    /// those keys remain pending and can be retried later.
    pub fn request_close_emptied_workspaces(
        &self,
        windows: &crate::app::WindowManager,
    ) -> Vec<String> {
        let pending = self.take_emptied_workspace_keys();
        let mut retry = Vec::new();
        for key in pending {
            if !windows.close(key.clone()) {
                retry.push(key);
            }
        }
        for key in &retry {
            self.publish_emptied_workspace(key.clone());
        }
        retry
    }

    fn publish_emptied_workspace(&self, key: String) {
        let mut pending = self
            .emptied_workspaces
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !pending.contains(&key) {
            pending.push(key);
        }
    }

    /// Returns and clears the last rejected interaction error.
    pub fn take_error(&self) -> Option<DockError> {
        self.last_error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    fn update_layouts<R>(
        &self,
        operation: impl FnOnce(&mut HashMap<String, DockLayout>) -> Result<(R, bool), DockError>,
    ) -> Result<R, DockError> {
        let mut operation = Some(operation);
        let mut outcome = None;
        self.layouts.update(|layouts| {
            let previous = layouts.clone();
            match operation.take().expect("shared layout update runs once")(layouts) {
                Ok((value, changed)) => {
                    outcome = Some(Ok(value));
                    changed && *layouts != previous
                }
                Err(error) => {
                    *layouts = previous;
                    outcome = Some(Err(error));
                    false
                }
            }
        });
        outcome.unwrap_or_else(|| {
            Err(DockError::InvalidDocument(
                "layout update was skipped".into(),
            ))
        })
    }
}

impl DockWorkspaceWindow {
    /// Returns the stable key used by `run_with_window_factory`.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Builds this window's panel view and routes its interactions through the
    /// shared workspace group, including panel drops from sibling windows.
    pub fn to_view(&self, panels: HashMap<String, DockPanel>) -> Result<View, DockError> {
        let layout = self
            .group
            .layouts
            .with(|layouts| layouts.get(&self.key).cloned())
            .ok_or_else(|| DockError::MissingWorkspace(self.key.clone()))?;
        let group = self.group.clone();
        let key = self.key.clone();
        layout.to_view(panels, move |action| {
            if let Err(error) = group.apply_action(&key, action) {
                *group
                    .last_error
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = Some(error);
            } else {
                *group
                    .last_error
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = None;
            }
        })
    }
}

fn validate_workspace_key(key: &str) -> Result<(), DockError> {
    if key.is_empty()
        || key.len() > MAX_DOCK_ID_LENGTH
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
    {
        return Err(DockError::InvalidWorkspaceKey(key.to_owned()));
    }
    Ok(())
}

fn validate_workspace_layouts(layouts: &HashMap<String, DockLayout>) -> Result<(), DockError> {
    let mut panels = HashSet::new();
    for (key, layout) in layouts {
        validate_workspace_key(key)?;
        layout.validate()?;
        for panel in panel_ids(&layout.root) {
            if !panels.insert(panel.clone()) {
                return Err(DockError::DuplicatePanelId(panel));
            }
        }
    }
    Ok(())
}
