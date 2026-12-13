//! Declarative `DockWorkspace` / `DockPane` declarations and their lowering
//! into the real `docking::DockLayout` state model (REQ-545 Phase 1).
//!
//! The declaration is only syntax; it never invents a second topology model.
//! Lowering resolves binding expressions and builds a [`DockLayout`], which is
//! the same state `DockWorkspace`, `DockSpace` and the native docking API use.

use std::collections::{HashMap, HashSet};

use crate::docking::{DockError, DockLayout, DockNode};
use crate::lang::lower::{lower_widget, resolve_action_id};
use crate::lang::widget::{DockNodeDecl, DockPaneDecl, DockWorkspaceDecl};
use crate::lang::*;
use crate::view::StackAxis;

/// A declaration with all binding expressions resolved to literal values.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum ResolvedDockNode {
    Pane(ResolvedPane),
    Tabs {
        id: String,
        active: String,
        panes: Vec<ResolvedPane>,
    },
    Split {
        id: String,
        axis: StackAxis,
        ratio: f32,
        first: Box<ResolvedDockNode>,
        second: Box<ResolvedDockNode>,
    },
}

/// One resolved panel and its `.ame` content widget (lowered when the view is built).
#[derive(Debug, Clone)]
pub(crate) struct ResolvedPane {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) content: Widget,
}

impl ResolvedDockNode {
    /// Panel ids in tree order, deduplicated.
    pub(crate) fn panel_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        self.collect_panel_ids(&mut ids);
        ids
    }

    fn collect_panel_ids(&self, out: &mut Vec<String>) {
        match self {
            Self::Pane(pane) => push_unique(out, &pane.id),
            Self::Tabs { panes, .. } => {
                for pane in panes {
                    push_unique(out, &pane.id);
                }
            }
            Self::Split { first, second, .. } => {
                first.collect_panel_ids(out);
                second.collect_panel_ids(out);
            }
        }
    }

    /// Group id generated for a bare `DockPane`, made unique against every
    /// explicit node id in the declaration.
    fn group_id_for(panel: &str, used: &mut HashSet<String>) -> String {
        let base = format!("tabs_{panel}");
        if used.insert(base.clone()) {
            return base;
        }
        let mut ordinal = 2u32;
        loop {
            let candidate = format!("{base}_{ordinal}");
            if used.insert(candidate.clone()) {
                return candidate;
            }
            ordinal = ordinal.saturating_add(1);
        }
    }

    /// Reserves every explicit split/tab-group id so generated pane ids cannot
    /// collide with them.
    fn reserve_ids(&self, used: &mut HashSet<String>) {
        match self {
            Self::Pane(_) => {}
            Self::Tabs { id, .. } => {
                used.insert(id.clone());
            }
            Self::Split {
                id, first, second, ..
            } => {
                used.insert(id.clone());
                first.reserve_ids(used);
                second.reserve_ids(used);
            }
        }
    }
}

fn push_unique(out: &mut Vec<String>, id: &str) {
    if !out.iter().any(|existing| existing == id) {
        out.push(id.to_owned());
    }
}

/// Lowers a resolved declaration into the docking state model.
pub(crate) fn build_dock_layout(node: &ResolvedDockNode) -> Result<DockLayout, DockError> {
    let mut used = HashSet::new();
    node.reserve_ids(&mut used);
    build_node(node, &mut used).and_then(DockLayout::from_root)
}

fn build_node(node: &ResolvedDockNode, used: &mut HashSet<String>) -> Result<DockNode, DockError> {
    match node {
        ResolvedDockNode::Pane(pane) => Ok(DockNode::Tabs {
            id: ResolvedDockNode::group_id_for(&pane.id, used),
            panels: vec![pane.id.clone()],
            active: pane.id.clone(),
        }),
        ResolvedDockNode::Tabs { id, active, panes } => {
            if panes.is_empty() {
                return Err(DockError::EmptyTabGroup(id.clone()));
            }
            Ok(DockNode::Tabs {
                id: id.clone(),
                panels: panes.iter().map(|pane| pane.id.clone()).collect(),
                active: active.clone(),
            })
        }
        ResolvedDockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            if id.is_empty() {
                return Err(DockError::InvalidId(id.clone()));
            }
            Ok(DockNode::Split {
                id: id.clone(),
                axis: *axis,
                ratio: *ratio,
                first: Box::new(build_node(first, used)?),
                second: Box::new(build_node(second, used)?),
            })
        }
    }
}

/// Lowers a `DockWorkspace` widget into the existing docking state model.
///
/// With a saved serialized layout the view is built by the same
/// [`DockLayout::to_action_view`] path `DockSpace` uses, so tab activation,
/// close/reopen, drag-to-edge and divider resize all update the shared
/// docking state and the `String` binding. With an empty layout binding the
/// inline topology is used instead and tab/ratio bindings are wired directly
/// to the standard implicit binding-update actions, so a pure `.ame`
/// workspace stays fully interactive in headless harnesses.
pub(super) fn lower_dock_workspace(
    decl: &DockWorkspaceDecl,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let mut active_bindings = HashMap::new();
    let mut ratio_bindings = HashMap::new();
    let resolved = resolve_node(
        &decl.root,
        states,
        components,
        component_stack,
        &mut active_bindings,
        &mut ratio_bindings,
    )?;
    let declared = build_dock_layout(&resolved).map_err(|error| error.to_string())?;

    let saved = match &decl.layout_binding {
        Some(binding) => match states.get(binding) {
            Some(Value::String(json)) if json.trim().is_empty() => None,
            Some(Value::String(json)) => {
                let layout = DockLayout::from_json(json).map_err(|error| {
                    format!("DockWorkspace layout `{binding}` is invalid: {error}")
                })?;
                let declared_ids = resolved.panel_ids();
                for panel in layout.panel_ids() {
                    if !declared_ids.iter().any(|id| id == &panel) {
                        return Err(format!(
                            "DockWorkspace layout `{binding}` references undeclared panel `{panel}`"
                        ));
                    }
                }
                Some(layout)
            }
            Some(_) => {
                return Err(format!(
                    "DockWorkspace layout `{binding}` must be a String (serialized DockLayout JSON)"
                ));
            }
            None => {
                return Err(format!(
                    "DockWorkspace layout binding `{binding}` is not declared"
                ));
            }
        },
        None => None,
    };

    let panels = collect_panels(&resolved, states, components, component_stack)?;
    // REQ-632: resolve an `Action`-typed component parameter before the dock
    // views embed the id.
    let workspace_action = resolve_action_id(states, &decl.action).into_owned();
    let view = match saved {
        Some(layout) => layout
            .to_action_view(
                panels,
                decl.layout_binding.as_deref().unwrap_or(""),
                &workspace_action,
            )
            .map_err(|error| format!("DockWorkspace view build failed: {error}"))?,
        None => crate::docking::dock_binding_action_view(
            &declared,
            panels,
            &active_bindings,
            &ratio_bindings,
        )
        .map_err(|error| format!("DockWorkspace view build failed: {error}"))?,
    };
    Ok(Some(view))
}

#[allow(clippy::only_used_in_recursion)]
fn resolve_node(
    node: &DockNodeDecl,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    active_bindings: &mut HashMap<String, String>,
    ratio_bindings: &mut HashMap<String, String>,
) -> Result<ResolvedDockNode, String> {
    match node {
        DockNodeDecl::Pane(pane) => Ok(ResolvedDockNode::Pane(resolve_pane(pane))),
        DockNodeDecl::Tabs { id, active, panes } => {
            if let Expr::Variable(binding) = active {
                active_bindings.insert(id.clone(), binding.clone());
            }
            let active = resolve_string(active, states)?;
            let panes = panes.iter().map(resolve_pane).collect::<Vec<_>>();
            if !panes.iter().any(|pane| pane.id == active) {
                return Err(format!(
                    "DockTabs `{id}` active panel `{active}` is not one of its panes"
                ));
            }
            Ok(ResolvedDockNode::Tabs {
                id: id.clone(),
                active,
                panes,
            })
        }
        DockNodeDecl::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            if let Expr::Variable(binding) = ratio {
                ratio_bindings.insert(id.clone(), binding.clone());
            }
            let ratio = resolve_ratio(ratio, states)?;
            Ok(ResolvedDockNode::Split {
                id: id.clone(),
                axis: *axis,
                ratio,
                first: Box::new(resolve_node(
                    first,
                    states,
                    components,
                    component_stack,
                    active_bindings,
                    ratio_bindings,
                )?),
                second: Box::new(resolve_node(
                    second,
                    states,
                    components,
                    component_stack,
                    active_bindings,
                    ratio_bindings,
                )?),
            })
        }
    }
}

fn resolve_pane(pane: &DockPaneDecl) -> ResolvedPane {
    ResolvedPane {
        id: pane.id.clone(),
        title: pane.title.clone(),
        content: pane.content.clone(),
    }
}

fn resolve_string(expr: &Expr, states: &dyn StateLookup) -> Result<String, String> {
    match evaluate(expr, states).map_err(|error| error.to_string())? {
        Value::String(value) => Ok(value),
        other => Err(format!(
            "DockTabs active must be a String, got {}",
            other.type_name()
        )),
    }
}

fn resolve_ratio(expr: &Expr, states: &dyn StateLookup) -> Result<f32, String> {
    match evaluate(expr, states).map_err(|error| error.to_string())? {
        Value::Float(value) => Ok(value as f32),
        Value::Int(value) => Ok(value as f32),
        other => Err(format!(
            "DockSplit ratio must be a Float, got {}",
            other.type_name()
        )),
    }
}

fn collect_panels(
    node: &ResolvedDockNode,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<HashMap<String, crate::docking::DockPanel>, String> {
    let mut panels = HashMap::new();
    fn visit(
        node: &ResolvedDockNode,
        states: &dyn StateLookup,
        components: &HashMap<String, Component>,
        component_stack: &mut Vec<String>,
        panels: &mut HashMap<String, crate::docking::DockPanel>,
    ) -> Result<(), String> {
        match node {
            ResolvedDockNode::Pane(pane) => {
                insert(pane, states, components, component_stack, panels)
            }
            ResolvedDockNode::Tabs { panes, .. } => {
                for pane in panes {
                    insert(pane, states, components, component_stack, panels)?;
                }
                Ok(())
            }
            ResolvedDockNode::Split { first, second, .. } => {
                visit(first, states, components, component_stack, panels)?;
                visit(second, states, components, component_stack, panels)
            }
        }
    }
    fn insert(
        pane: &ResolvedPane,
        states: &dyn StateLookup,
        components: &HashMap<String, Component>,
        component_stack: &mut Vec<String>,
        panels: &mut HashMap<String, crate::docking::DockPanel>,
    ) -> Result<(), String> {
        let resolved_title = render_template(&pane.title, states)?;
        let content = lower_widget(&pane.content, states, components, component_stack)?;
        if panels
            .insert(
                pane.id.clone(),
                crate::docking::DockPanel::new(resolved_title, content),
            )
            .is_some()
        {
            return Err(format!("duplicate dock pane id `{}`", pane.id));
        }
        Ok(())
    }
    visit(node, states, components, component_stack, &mut panels)?;
    Ok(panels)
}

#[cfg(test)]
#[path = "dock_tests.rs"]
mod dock_tests;
