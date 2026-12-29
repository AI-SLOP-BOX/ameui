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
        Widget::NativeSurface(surface_id) => View::native_surface(surface_id.clone()),
        Widget::Slot { name, required } => {
            let Some((slot, slot_states)) = states.slot_binding_named(name) else {
                if !required {
                    return Ok(Some(View::VStack(Vec::new())));
                }
                return Err(format!(
                    "slot `{name}` is only valid inside a component that declares it"
                ));
            };
            let lowered = lower_widget(slot, slot_states, components, component_stack)?;
            // Resolve the real caller content through the shared slot model,
            // then expose its accessible name on the built view node without
            // changing the tree shape or structural identities.
            let resolved =
                crate::lang::parser::component_slots::resolve_slot_use(name, Some(slot))?;
            match resolved.get(name) {
                Some(exposed) if !exposed.a11y_name.is_empty() => {
                    let rendered = render_template(&exposed.a11y_name, slot_states)
                        .unwrap_or_else(|_| exposed.a11y_name.clone());
                    if matches!(lowered, View::Accessible { .. })
                        || rendered.trim().is_empty()
                        || (rendered.contains('{') && rendered.contains('}'))
                    {
                        lowered
                    } else {
                        View::Accessible {
                            child: Box::new(lowered),
                            properties: AccessibilityProperties {
                                name: Some(rendered),
                                ..Default::default()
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
            let Some(ratio) = numeric_value(states.get(binding)) else {
                return Err(format!(
                    "SplitPane ratio binding `{binding}` must be Float or Int"
                ));
            };
            // Sanitize the value handed to the view tree; the bound `Float`
            // itself stays exactly as the host wrote it (REQ-474).
            View::SplitPane {
                axis: *axis,
                ratio: clamp_split_pane_ratio(ratio),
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
                        let resolved_title = render_template(title, states)?;
                        let lowered = lower_widget(child, states, components, component_stack)?;
                        panels.insert(
                            id.clone(),
                            crate::docking::DockPanel::new(resolved_title, lowered),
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
        Widget::ZoomLod {
            min_scale,
            max_scale,
            detailed_child,
            simple_child,
        } => {
            // Defence in depth: the parser rejects bad bands, but a hand-built
            // Widget (component expansion, AOT path) must not bypass it.
            if !min_scale.is_finite()
                || !max_scale.is_finite()
                || *min_scale < 0.0
                || *min_scale >= *max_scale
            {
                return Err(format!(
                    "ZoomLod bounds must be finite with 0 <= min_scale < max_scale (got {min_scale}, {max_scale})"
                ));
            }
            // Both branches stay mounted: the renderer picks slot 0 (detail) or
            // slot 1 (simplified) from its current zoom scale via `lod_allows`.
            View::ZoomLod {
                min_scale: *min_scale as f32,
                max_scale: *max_scale as f32,
                detail: Box::new(lower_widget(
                    detailed_child,
                    states,
                    components,
                    component_stack,
                )?),
                simplified: Box::new(lower_widget(
                    simple_child,
                    states,
                    components,
                    component_stack,
                )?),
            }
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
                let Some(ratio) = numeric_value(states.get(binding)) else {
                    return Err(format!(
                        "MultiSplit divider binding `{binding}` must be Float or Int"
                    ));
                };
                if !ratio.is_finite() || !(0.05..=0.95).contains(&ratio) {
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

#[cfg(test)]
mod zoom_lod_dsl_tests {
    use crate::view::{ViewKind, ViewNode};

    fn app(body: &str) -> String {
        format!(
            r#"
app ZoomLodDsl {{
  window {{ title: "LOD" size: 640, 480 min_size: 400, 300 }}
  view {{
    {body}
  }}
}}
"#
        )
    }

    fn find_zoom_lod(node: &ViewNode) -> Option<&ViewNode> {
        if matches!(node.kind, ViewKind::ZoomLod { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_zoom_lod)
    }

    fn first_text(node: &ViewNode) -> Option<&str> {
        if let ViewKind::Text(text) = &node.kind {
            return Some(text);
        }
        node.children.iter().find_map(first_text)
    }

    /// The declared band and both branch subtrees survive parse + validation
    /// + lowering into the real renderer `ViewKind::ZoomLod`.
    #[test]
    fn named_branches_lower_to_zoom_lod_with_two_slots() {
        let src = app(r#"
ZoomLod(min_scale: 0.5, max_scale: 2.0) {
  detail: Card { Text("fine-detail") }
  simplified: Card { Text("placeholder") }
}
"#);
        let runtime = crate::lang::compile("zoom_lod_named.ame", &src).expect("compiles");
        let tree = runtime.view_tree().expect("lowers");
        let node = find_zoom_lod(&tree.root).expect("ZoomLod node exists");
        match &node.kind {
            ViewKind::ZoomLod {
                min_scale,
                max_scale,
            } => {
                assert!((min_scale - 0.5).abs() < 1e-6);
                assert!((max_scale - 2.0).abs() < 1e-6);
            }
            _ => unreachable!(),
        }
        assert_eq!(node.children.len(), 2, "detail + simplified slots");
        assert_eq!(first_text(&node.children[0]), Some("fine-detail"));
        assert_eq!(first_text(&node.children[1]), Some("placeholder"));
    }

    /// Positional children work too, and the documented defaults apply when
    /// no `(...)` clause is present.
    #[test]
    fn positional_children_and_default_band_lower() {
        let src = app(r#"
ZoomLod {
  Card { Text("slot-zero") }
  Card { Text("slot-one") }
}
"#);
        let runtime = crate::lang::compile("zoom_lod_positional.ame", &src).expect("compiles");
        let tree = runtime.view_tree().expect("lowers");
        let node = find_zoom_lod(&tree.root).expect("ZoomLod node exists");
        match &node.kind {
            ViewKind::ZoomLod {
                min_scale,
                max_scale,
            } => {
                assert!((min_scale - 0.5).abs() < 1e-6);
                assert!((max_scale - 2.0).abs() < 1e-6);
            }
            _ => unreachable!(),
        }
        assert_eq!(node.children.len(), 2);
        assert_eq!(first_text(&node.children[0]), Some("slot-zero"));
        assert_eq!(first_text(&node.children[1]), Some("slot-one"));
    }

    /// Invalid bands are rejected at the DSL boundary before any tree is built.
    #[test]
    fn zoom_lod_rejects_invalid_bounds() {
        for (min, max) in [
            ("2.0", "0.5"),  // min > max
            ("1.0", "1.0"),  // min == max is not a band
            ("-0.5", "2.0"), // negative floor
        ] {
            let src = app(&format!(
                r#"
ZoomLod(min_scale: {min}, max_scale: {max}) {{
  detail: Text("d")
  simplified: Text("s")
}}
"#
            ));
            let error = crate::lang::compile("zoom_lod_bad.ame", &src)
                .expect_err("invalid band must be rejected");
            assert!(
                error.message.contains("ZoomLod"),
                "unexpected diagnostic: {}",
                error.message
            );
        }
    }

    /// Both branch slots are mandatory; a lone child is a DSL error.
    #[test]
    fn zoom_lod_requires_both_branches() {
        let src = app(r#"
ZoomLod {
  detail: Text("only-detail")
}
"#);
        let error = crate::lang::compile("zoom_lod_one_child.ame", &src)
            .expect_err("a missing branch must be rejected");
        assert!(error.message.contains("simplified"), "{}", error.message);
    }
}
