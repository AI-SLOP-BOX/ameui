//! View construction for native and declarative docking workspaces.

use super::*;
use crate::view::{ButtonView, SelectOption, SelectView, SplitPaneView};

impl DockLayout {
    /// Build tab bars and draggable split panes from this layout.
    ///
    /// The panel map may include registered panels that are currently closed;
    /// they are ignored until reopened. Closed registered panels appear in a
    /// tab-bar selector. The close button is omitted when the workspace
    /// contains only one panel. Applications can also reopen a panel with
    /// [`DockLayout::open_panel`] or [`DockAction::OpenPanel`].
    pub fn to_view(
        &self,
        mut panels: HashMap<String, DockPanel>,
        on_action: impl FnMut(DockAction) + 'static,
    ) -> Result<View, DockError> {
        self.validate()?;
        let expected = panel_ids(&self.root);
        for panel in &expected {
            if !panels.contains_key(panel) {
                return Err(DockError::MissingPanelView(panel.clone()));
            }
        }
        let closed_panels = closed_panel_options(&panels, &expected);
        let callback = std::rc::Rc::new(std::cell::RefCell::new(on_action));
        let maximized_root = self.maximized_panel.as_deref().and_then(|panel_id| {
            find_panel_group(&self.root, panel_id).map(|group_id| DockNode::Tabs {
                id: group_id.to_owned(),
                panels: vec![panel_id.to_owned()],
                active: panel_id.to_owned(),
            })
        });
        let render_root = maximized_root.as_ref().unwrap_or(&self.root);
        build_node(
            render_root,
            &mut panels,
            &callback,
            expected.len() > 1,
            expected.len() > 1 || self.maximized_panel.is_some(),
            self.maximized_panel.is_some(),
            &closed_panels,
        )
    }

    /// Builds a docking view whose stable action IDs can be handled by a host
    /// runtime. This is used by declarative frontends that keep the serialized
    /// layout in their own state store. Supply closed panel views in `panels`
    /// to populate the tab-bar reopen selector and handle later
    /// [`DockAction::OpenPanel`] actions.
    pub fn to_action_view(
        &self,
        mut panels: HashMap<String, DockPanel>,
        state_binding: &str,
        on_change_action: &str,
    ) -> Result<View, DockError> {
        self.validate()?;
        let expected = panel_ids(&self.root);
        for panel in &expected {
            if !panels.contains_key(panel) {
                return Err(DockError::MissingPanelView(panel.clone()));
            }
        }
        let closed_panels = closed_panel_options(&panels, &expected);
        let maximized_root = self.maximized_panel.as_deref().and_then(|panel_id| {
            find_panel_group(&self.root, panel_id).map(|group_id| DockNode::Tabs {
                id: group_id.to_owned(),
                panels: vec![panel_id.to_owned()],
                active: panel_id.to_owned(),
            })
        });
        let render_root = maximized_root.as_ref().unwrap_or(&self.root);
        build_action_node(
            render_root,
            &mut panels,
            state_binding,
            on_change_action,
            expected.len() > 1,
            expected.len() > 1 || self.maximized_panel.is_some(),
            self.maximized_panel.is_some(),
            &closed_panels,
        )
    }
}

/// Builds the declarative `DockWorkspace` view for an inline topology whose
/// saved serialized layout is still empty (REQ-545 Phase 1).
///
/// Tab selection and split ratios are wired to ordinary `.ame` bindings via
/// the standard implicit binding-update action, so clicks and divider drags
/// work in `UiTestHarness` / `amec measure` without any serialized layout or
/// native window. Inline tabs are also real drag sources and each tab group
/// accepts `DockPanel` drops, emitting the same `Drop` payload the serialized
/// path uses; the host decides whether to persist the resulting topology.
pub fn dock_binding_action_view(
    layout: &DockLayout,
    mut panels: HashMap<String, DockPanel>,
    active_bindings: &HashMap<String, String>,
    ratio_bindings: &HashMap<String, String>,
) -> Result<View, DockError> {
    layout.validate()?;
    for panel in panel_ids(&layout.root) {
        if !panels.contains_key(&panel) {
            return Err(DockError::MissingPanelView(panel));
        }
    }
    build_binding_node(
        &layout.root,
        &mut panels,
        active_bindings,
        ratio_bindings,
    )
}

/// Inline (non-serialized) dock groups emit the same `Drop` payload as the
/// serialized path. The host applies it; no synthetic layout binding is
/// invented, so an inline workspace never lies about owning a saved layout.
fn inline_drop_action_id(group: &str) -> String {
    format!("ame.dock.inline.drop.{group}")
}

fn binding_action_id(binding: &str) -> String {
    format!("{}{binding}", crate::lang::IMPLICIT_BINDING_ACTION_PREFIX)
}

fn build_binding_node(
    node: &DockNode,
    panels: &mut HashMap<String, DockPanel>,
    active_bindings: &HashMap<String, String>,
    ratio_bindings: &HashMap<String, String>,
) -> Result<View, DockError> {
    match node {
        DockNode::Tabs {
            id,
            panels: ids,
            active,
        } => {
            let mut tabs = Vec::with_capacity(ids.len());
            for panel_id in ids {
                let panel = panels
                    .get(panel_id)
                    .ok_or_else(|| DockError::MissingPanelView(panel_id.clone()))?;
                let mut button = ButtonView::new(panel.title.clone()).small();
                if let Some(binding) = active_bindings.get(id) {
                    button = button
                        .action_id(binding_action_id(binding))
                        .action_value(panel_id.clone());
                }
                let button = if panel_id == active {
                    button.primary()
                } else {
                    button.ghost()
                };
                let payload = format!("ame.dock.panel.{panel_id}");
                tabs.push(View::drag_source(
                    payload.clone(),
                    payload,
                    View::Button(button),
                ));
            }
            let content = panels
                .remove(active)
                .ok_or_else(|| DockError::MissingActivePanel {
                    group: id.clone(),
                    panel: active.clone(),
                })?;
            Ok(View::drop_target_with_options(
                inline_drop_action_id(id),
                vec![crate::view::DropAccept::DockPanel],
                crate::view::DropPreview::Dock,
                View::VStack(vec![View::HStack(tabs), content.content]),
            ))
        }
        DockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = build_binding_node(first, panels, active_bindings, ratio_bindings)?;
            let second = build_binding_node(second, panels, active_bindings, ratio_bindings)?;
            let mut view = SplitPaneView::new(*axis, super::clamp_dock_ratio(*ratio), first, second);
            if let Some(binding) = ratio_bindings.get(id) {
                view = view.action_id(binding_action_id(binding));
            }
            Ok(view.into())
        }
    }
}

fn closed_panel_options(
    panels: &HashMap<String, DockPanel>,
    open_panel_ids: &HashSet<String>,
) -> Vec<(String, String)> {
    let mut closed = panels
        .iter()
        .filter(|(id, _)| !open_panel_ids.contains(*id))
        .map(|(id, panel)| (id.clone(), panel.title.clone()))
        .collect::<Vec<_>>();
    closed.sort_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(&right.0)));
    closed
}

fn open_panel_sentinel(closed_panels: &[(String, String)]) -> String {
    let mut sentinel = "__ame_open_panel__".to_owned();
    while closed_panels.iter().any(|(panel, _)| panel == &sentinel) {
        sentinel.push('_');
    }
    sentinel
}

fn dock_action_id(binding: &str, action: &str, kind: &str, node: &str) -> String {
    format!("__ame_dock__{binding}|{action}|{kind}|{node}")
}

#[allow(clippy::too_many_arguments)]
fn build_action_node(
    node: &DockNode,
    panels: &mut HashMap<String, DockPanel>,
    state_binding: &str,
    on_change_action: &str,
    show_close_buttons: bool,
    show_maximize_button: bool,
    is_maximized: bool,
    closed_panels: &[(String, String)],
) -> Result<View, DockError> {
    match node {
        DockNode::Tabs {
            id,
            panels: panel_ids,
            active,
        } => {
            let mut tabs = Vec::with_capacity(panel_ids.len());
            for panel_id in panel_ids {
                let panel = panels
                    .get(panel_id)
                    .ok_or_else(|| DockError::MissingPanelView(panel_id.clone()))?;
                let button = ButtonView::new(panel.title.clone())
                    .small()
                    .action_id(dock_action_id(
                        state_binding,
                        on_change_action,
                        "activate",
                        id,
                    ))
                    .action_value(panel_id.clone());
                let button = if panel_id == active {
                    button.primary()
                } else {
                    button.ghost()
                };
                let tab_button = if show_close_buttons {
                    let close_button = ButtonView::new("×")
                        .small()
                        .ghost()
                        .action_id(dock_action_id(state_binding, on_change_action, "close", id))
                        .action_value(panel_id.clone());
                    View::HStack(vec![
                        View::Button(button),
                        View::accessible(
                            View::Button(close_button),
                            crate::view::AccessibilityRole::Button,
                            format!("Close {}", panel.title),
                        ),
                    ])
                } else {
                    View::Button(button)
                };
                tabs.push((
                    panel_id.clone(),
                    View::drag_source(
                        format!("ame.dock.panel.{panel_id}"),
                        // The target can reject other app-internal drags by
                        // checking this namespace before decoding a panel ID.
                        format!("ame.dock.panel.{panel_id}"),
                        tab_button,
                    ),
                ));
            }
            if !closed_panels.is_empty() {
                let sentinel = open_panel_sentinel(closed_panels);
                let options = std::iter::once(SelectOption::new(&sentinel, "＋")).chain(
                    closed_panels
                        .iter()
                        .map(|(panel, title)| SelectOption::new(panel, title)),
                );
                tabs.push((
                    sentinel.clone(),
                    View::Select(SelectView::new(sentinel, options).action_id(dock_action_id(
                        state_binding,
                        on_change_action,
                        "open",
                        id,
                    ))),
                ));
            }
            if show_maximize_button {
                let label = if is_maximized { "❐" } else { "□" };
                let a11y_label = if is_maximized {
                    format!("Restore {active}")
                } else {
                    format!("Maximize {active}")
                };
                let max_button = ButtonView::new(label)
                    .small()
                    .ghost()
                    .action_id(dock_action_id(
                        state_binding,
                        on_change_action,
                        "maximize",
                        id,
                    ))
                    .action_value(active.clone());
                tabs.push((
                    format!("__ame_maximize__{id}"),
                    View::accessible(
                        View::Button(max_button),
                        crate::view::AccessibilityRole::Button,
                        a11y_label,
                    ),
                ));
            }
            let active_content = panels
                .remove(active)
                .map(|panel| panel.content)
                .ok_or_else(|| DockError::MissingActivePanel {
                    group: id.clone(),
                    panel: active.clone(),
                })?;
            let content = View::VStack(vec![
                View::HStack(tabs.into_iter().map(|(_, button)| button).collect()),
                active_content,
            ]);
            Ok(View::drop_target_with_options(
                dock_action_id(state_binding, on_change_action, "drop", id),
                vec![crate::view::DropAccept::DockPanel],
                crate::view::DropPreview::Dock,
                content,
            ))
        }
        DockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = build_action_node(
                first,
                panels,
                state_binding,
                on_change_action,
                show_close_buttons,
                show_maximize_button,
                is_maximized,
                closed_panels,
            )?;
            let second = build_action_node(
                second,
                panels,
                state_binding,
                on_change_action,
                show_close_buttons,
                show_maximize_button,
                is_maximized,
                closed_panels,
            )?;
            Ok(SplitPaneView::new(*axis, *ratio, first, second)
                .action_id(dock_action_id(
                    state_binding,
                    on_change_action,
                    "resize",
                    id,
                ))
                .into())
        }
    }
}

fn build_node<F: FnMut(DockAction) + 'static>(
    node: &DockNode,
    panels: &mut HashMap<String, DockPanel>,
    callback: &std::rc::Rc<std::cell::RefCell<F>>,
    show_close_buttons: bool,
    show_maximize_button: bool,
    is_maximized: bool,
    closed_panels: &[(String, String)],
) -> Result<View, DockError> {
    match node {
        DockNode::Tabs {
            id,
            panels: panel_ids,
            active,
        } => {
            let mut tabs = Vec::with_capacity(panel_ids.len());
            for panel_id in panel_ids {
                let panel = panels
                    .get(panel_id)
                    .ok_or_else(|| DockError::MissingPanelView(panel_id.clone()))?;
                let activate_callback = std::rc::Rc::clone(callback);
                let group = id.clone();
                let panel_key = panel_id.clone();
                let mut button = ButtonView::new(panel.title.clone())
                    .small()
                    .on_press(move |_| {
                        (activate_callback.borrow_mut())(DockAction::ActivatePanel {
                            tab_group: group.clone(),
                            panel: panel_key.clone(),
                        });
                    });
                button = if panel_id == active {
                    button.primary()
                } else {
                    button.ghost()
                };
                let tab_button = if show_close_buttons {
                    let close_callback = std::rc::Rc::clone(callback);
                    let close_panel = panel_id.clone();
                    let close_button = ButtonView::new("×").small().ghost().on_press(move |_| {
                        (close_callback.borrow_mut())(DockAction::ClosePanel {
                            panel: close_panel.clone(),
                        });
                    });
                    View::HStack(vec![
                        View::Button(button),
                        View::accessible(
                            View::Button(close_button),
                            crate::view::AccessibilityRole::Button,
                            format!("Close {}", panel.title),
                        ),
                    ])
                } else {
                    View::Button(button)
                };
                tabs.push((
                    panel_id.clone(),
                    View::drag_source(
                        format!("ame.dock.panel.{panel_id}"),
                        format!("ame.dock.panel.{panel_id}"),
                        tab_button,
                    ),
                ));
            }
            if !closed_panels.is_empty() {
                let callback = std::rc::Rc::clone(callback);
                let group = id.clone();
                let sentinel = open_panel_sentinel(closed_panels);
                let sentinel_value = sentinel.clone();
                let options = std::iter::once(SelectOption::new(&sentinel, "＋")).chain(
                    closed_panels
                        .iter()
                        .map(|(panel, title)| SelectOption::new(panel, title)),
                );
                tabs.push((
                    sentinel.clone(),
                    View::Select(SelectView::new(sentinel, options).on_change(move |panel| {
                        if panel != sentinel_value {
                            (callback.borrow_mut())(DockAction::OpenPanel {
                                tab_group: group.clone(),
                                panel,
                            });
                        }
                    })),
                ));
            }
            if show_maximize_button {
                let callback = std::rc::Rc::clone(callback);
                let max_panel = active.clone();
                let label = if is_maximized { "❐" } else { "□" };
                let a11y_label = if is_maximized {
                    format!("Restore {active}")
                } else {
                    format!("Maximize {active}")
                };
                let max_button = ButtonView::new(label).small().ghost().on_press(move |_| {
                    (callback.borrow_mut())(DockAction::ToggleMaximizePanel {
                        panel: max_panel.clone(),
                    });
                });
                tabs.push((
                    format!("__ame_maximize__{id}"),
                    View::accessible(
                        View::Button(max_button),
                        crate::view::AccessibilityRole::Button,
                        a11y_label,
                    ),
                ));
            }
            let active_content = panels
                .remove(active)
                .map(|panel| panel.content)
                .ok_or_else(|| DockError::MissingActivePanel {
                    group: id.clone(),
                    panel: active.clone(),
                })?;
            let content = View::VStack(vec![
                View::HStack(tabs.into_iter().map(|(_, button)| button).collect()),
                active_content,
            ]);
            Ok(View::drop_target_with_options(
                format!("ame.dock.group.{id}"),
                vec![crate::view::DropAccept::DockPanel],
                crate::view::DropPreview::Dock,
                content,
            ))
        }
        DockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = build_node(
                first,
                panels,
                callback,
                show_close_buttons,
                show_maximize_button,
                is_maximized,
                closed_panels,
            )?;
            let second = build_node(
                second,
                panels,
                callback,
                show_close_buttons,
                show_maximize_button,
                is_maximized,
                closed_panels,
            )?;
            let callback = std::rc::Rc::clone(callback);
            let split_id = id.clone();
            Ok(SplitPaneView::new(*axis, *ratio, first, second)
                .on_change(move |ratio| {
                    (callback.borrow_mut())(DockAction::ResizeSplit {
                        split: split_id.clone(),
                        ratio,
                    });
                })
                .into())
        }
    }
}
