use super::containers_effects::lower_containers_effects;
use super::*;
use crate::view::AccessibilityProperties;

#[path = "dock.rs"]
pub(crate) mod dock;

pub(super) fn lower_containers(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    if let Some(view) = lower_containers_effects(widget, states, components, component_stack)? {
        return Ok(Some(view));
    }
    let view = match widget {
        Widget::Canvas(canvas_id) => View::canvas(canvas_id.clone()),
        Widget::Slot => {
            let (slot, slot_states) = states.slot_binding().ok_or_else(|| {
                "`slot` is only valid inside a component with children".to_owned()
            })?;
            let lowered = lower_widget(slot, slot_states, components, component_stack)?;
            // Resolve the real caller content through the shared slot model,
            // then expose its accessible name on the built view node without
            // changing the tree shape or structural identities.
            let resolved = crate::lang::parser::component_slots::resolve_slot_use("slot", Some(slot))?;
            match resolved.get(crate::lang::parser::component_slots::CHILDREN_SLOT) {
                Some(exposed) if !exposed.a11y_name.is_empty() => {
                    if matches!(lowered, View::Accessible { .. }) {
                        lowered
                    } else {
                        View::Accessible {
                            child: Box::new(lowered),
                            properties: AccessibilityProperties {
                                role: None,
                                name: Some(exposed.a11y_name.clone()),
                                description: None,
                                live: None,
                                reading_order: None,
                            },
                        }
                    }
                }
                _ => lowered,
            }
        }
        Widget::Stack {
            axis,
            spacing,
            align_items,
            children,
        } => {
            let children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?;
            if let Some(align_items) = align_items {
                View::AlignedStack {
                    axis: *axis,
                    spacing: *spacing,
                    align_items: *align_items,
                    children,
                }
            } else {
                View::Stack {
                    axis: *axis,
                    spacing: *spacing,
                    children,
                }
            }
        }
        Widget::Wrap {
            item_spacing,
            line_spacing,
            children,
        } => View::Wrap {
            item_spacing: *item_spacing,
            line_spacing: *line_spacing,
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        },
        Widget::ZStack(children) => View::ZStack(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::Positioned {
            top,
            right,
            bottom,
            left,
            child,
        } => View::Positioned {
            top: *top,
            right: *right,
            bottom: *bottom,
            left: *left,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::SplitPane {
            axis,
            binding,
            action,
            animation,
            first,
            second,
        } => {
            let Some(Value::Float(ratio)) = states.get(binding) else {
                return Err(format!("SplitPane ratio binding `{binding}` must be Float"));
            };
            // Sanitize the value handed to the view tree; the bound `Float`
            // itself stays exactly as the host wrote it (REQ-474).
            View::SplitPane {
                axis: *axis,
                ratio: clamp_split_pane_ratio(*ratio),
                animation: animation.clone(),
                action_id: Some(action.clone()),
                on_change: None,
                first: Box::new(lower_widget(first, states, components, component_stack)?),
                second: Box::new(lower_widget(second, states, components, component_stack)?),
            }
        }
        Widget::DockSpace {
            binding,
            action,
            children,
        } => {
            // The layout lives in a host-owned `String` binding as a serialized
            // DockLayout JSON document. Mirror the DockWorkspace flow:
            // de-serialize, validate, lower each panel child, then build the
            // declarative action-view so the host can apply layout changes
            // through the on-change action.
            let action = action.as_deref().unwrap_or("dock_changed");
            let Some(Value::String(layout_str)) = states.get(binding) else {
                return Err(format!(
                    "DockSpace layout `{binding}` must be a String (a serialized docking::DockLayout JSON document)"
                ));
            };
            let layout: crate::docking::DockLayout = serde_json::from_str(layout_str.as_str())
                .map_err(|error| {
                    format!(
                        "DockSpace layout `{binding}` is not a valid DockLayout document: {error}"
                    )
                })?;
            layout
                .validate()
                .map_err(|error| format!("DockSpace layout `{binding}` is invalid: {error}"))?;
            let mut panels = std::collections::HashMap::new();
            for child in children {
                match child {
                    Widget::DockPanel { id, title, child } => {
                        let lowered = lower_widget(child, states, components, component_stack)?;
                        panels.insert(
                            id.clone(),
                            crate::docking::DockPanel::new(title.clone(), lowered),
                        );
                    }
                    other => {
                        return Err(format!(
                            "DockSpace only accepts DockPanel children; got {other:?}"
                        ));
                    }
                }
            }
            // The serialized layout must only reference panels that were declared
            // both in source and in the layout JSON; mismatch is a hard error so
            // stale layouts fail loudly at load time, not later in the window pump.
            for panel_id in layout.panel_ids() {
                if !panels.contains_key(&panel_id) {
                    let missing = panel_id.clone();
                    let declared = panels.keys().cloned().collect::<Vec<_>>();
                    return Err(format!(
                        "DockSpace layout references panel `{missing}` but the source only declares panels {declared:?}"
                    ));
                }
            }
            return layout
                .to_action_view(panels, binding, action)
                .map(Some)
                .map_err(|error| format!("DockSpace view build failed: {error}"));
        }
        Widget::DockWorkspace(decl) => {
            return dock::lower_dock_workspace(decl, states, components, component_stack);
        }
        Widget::MultiSplit {
            axis,
            action,
            ratio_bindings,
            children,
        } => {
            let mut weights = Vec::with_capacity(children.len());
            let mut remaining = 1.0_f64;
            for binding in ratio_bindings {
                let Some(Value::Float(ratio)) = states.get(binding) else {
                    return Err(format!(
                        "MultiSplit divider binding `{binding}` must be Float"
                    ));
                };
                if !ratio.is_finite() || !(0.05..=0.95).contains(ratio) {
                    return Err(format!(
                        "MultiSplit divider binding `{binding}` must be between 0.05 and 0.95"
                    ));
                }
                weights.push((remaining * ratio) as f32);
                remaining *= 1.0 - ratio;
            }
            weights.push(remaining as f32);
            let panes = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            crate::view::multi_split_pane_with_action(
                *axis,
                panes,
                weights.clone(),
                Some(action.clone()),
                |_, _| {},
            )
            .map_err(|error| format!("invalid MultiSplit: {error}"))?
        }
        _ => return Ok(None),
    };
    Ok(Some(view))
}
