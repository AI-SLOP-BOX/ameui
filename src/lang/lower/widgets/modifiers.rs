use super::widget_misc::WidgetMisc;
use super::*;

#[cfg(test)]
#[path = "../reorder_tests.rs"]
mod reorder_tests;

pub(super) fn lower_modifiers(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::DragSource {
            payload,
            action,
            child,
        } => {
            let payload = super::evaluate(payload, states)?;
            if !matches!(payload, Value::String(_) | Value::Int(_)) {
                return Err("DragSource payload must be String or Int".to_owned());
            }
            View::drag_source(
                action.clone(),
                payload.display(),
                lower_widget(child, states, components, component_stack)?,
            )
        }
        Widget::GestureSurface {
            pinch,
            pan_x,
            pan_y,
            child,
        } => {
            let pinch = pinch
                .as_ref()
                .map(|name| -> Result<String, String> {
                    match states.get(name) {
                        Some(Value::Float(_)) => Ok(name.clone()),
                        Some(_) => Err(format!(
                            "GestureSurface `pinch` binding `{name}` must be Float"
                        )),
                        None => Err(format!(
                            "GestureSurface `pinch` binding `{name}` is not declared"
                        )),
                    }
                })
                .transpose()?;
            let pan_x = pan_x
                .as_ref()
                .map(|name| -> Result<String, String> {
                    match states.get(name) {
                        Some(Value::Float(_)) => Ok(name.clone()),
                        Some(_) => Err(format!(
                            "GestureSurface `pan_x` binding `{name}` must be Float"
                        )),
                        None => Err(format!(
                            "GestureSurface `pan_x` binding `{name}` is not declared"
                        )),
                    }
                })
                .transpose()?;
            let pan_y = pan_y
                .as_ref()
                .map(|name| -> Result<String, String> {
                    match states.get(name) {
                        Some(Value::Float(_)) => Ok(name.clone()),
                        Some(_) => Err(format!(
                            "GestureSurface `pan_y` binding `{name}` must be Float"
                        )),
                        None => Err(format!(
                            "GestureSurface `pan_y` binding `{name}` is not declared"
                        )),
                    }
                })
                .transpose()?;
            crate::view::View::gesture_surface(
                pinch,
                pan_x,
                pan_y,
                lower_widget(child, states, components, component_stack)?,
            )
        }
        Widget::DropTarget {
            action,
            accepts,
            preview,
            bind,
            key,
            group,
            selected,
            insertion,
            child,
        } => {
            let mut accepted = Vec::new();
            for name in accepts {
                let category = match name.as_str() {
                    "file" | "File" => crate::view::DropAccept::File,
                    "image" | "Image" => crate::view::DropAccept::Image,
                    "audio" | "Audio" => crate::view::DropAccept::Audio,
                    "video" | "Video" => crate::view::DropAccept::Video,
                    "text" | "Text" => crate::view::DropAccept::Text,
                    "internal" | "Internal" => crate::view::DropAccept::Internal,
                    "dock_panel" | "DockPanel" => crate::view::DropAccept::DockPanel,
                    other => {
                        return Err(format!(
                            "unknown DropTarget accept category `{other}`; expected file, image, audio, video, text, internal, or dock_panel"
                        ));
                    }
                };
                if !accepted.contains(&category) {
                    accepted.push(category);
                }
            }
            let preview_style = match insertion.as_deref() {
                // An explicit hierarchy drop hint overrides the default row
                // insertion marker so the editor paints an inside highlight.
                Some("inside") => crate::view::DropPreview::Highlight,
                _ => match preview.as_deref() {
                    None | Some("") => crate::view::DropPreview::default(),
                    Some("insertion_marker") => crate::view::DropPreview::InsertionMarker,
                    Some("dock") => crate::view::DropPreview::Dock,
                    Some("outline") => crate::view::DropPreview::Outline,
                    Some("highlight") => crate::view::DropPreview::Highlight,
                    Some("ghost") => crate::view::DropPreview::Ghost,
                    Some("none") => crate::view::DropPreview::None,
                    Some(other) => {
                        return Err(format!(
                            "unknown DropTarget preview `{other}`; expected insertion_marker, dock, outline, highlight, ghost, or none"
                        ));
                    }
                },
            };
            let action = match bind {
                Some(binding) => {
                    format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}")
                }
                None => action.clone(),
            };
            let child = lower_widget(child, states, components, component_stack)?;
            let drop_target = View::drop_target_for(action.clone(), accepted, preview_style, child);
            // REQ-544: a keyed reorder target is also a real `SelectionItem`
            // View property, so the stable key, selection group and selected
            // state survive into the tree for hit testing / headless checks.
            match key {
                Some(key) => {
                    let key_text = match super::evaluate(key, states)? {
                        Value::String(text) => text,
                        Value::Int(value) => value.to_string(),
                        _ => return Err("DropTarget key must be String or Int".to_owned()),
                    };
                    let is_selected = match selected {
                        Some(expr) => match super::evaluate(expr, states)? {
                            Value::Bool(value) => value,
                            _ => return Err("DropTarget selected must be Bool".to_owned()),
                        },
                        None => false,
                    };
                    let group = group
                        .clone()
                        .unwrap_or_else(|| format!("ame_reorder_{action}"));
                    View::selection_item(drop_target, group, key_text, action.clone(), is_selected)
                }
                None => drop_target,
            }
        }
        // REQ-469: delegate to the existing Rust MenuBar API so the DSL gets
        // the same access-key, popup and accessibility behaviour as host code.
        Widget::MenuBar { menus } => crate::view::MenuBar(
            menus
                .iter()
                .map(|(label, items)| {
                    Ok(crate::view::MenuBarMenu::new(
                        render_template(label, states)?,
                        items
                            .iter()
                            .map(|(item_label, action)| {
                                Ok(crate::view::MenuBarItem::new(
                                    render_template(item_label, states)?,
                                    action.clone(),
                                ))
                            })
                            .collect::<Result<Vec<_>, String>>()?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Widget::ContextMenu { items, child } => View::context_menu(
            lower_widget(child, states, components, component_stack)?,
            items
                .iter()
                .map(|(label, action)| {
                    Ok(crate::view::ContextMenuItem::new(
                        action,
                        render_template(label, states)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Widget::SyncScroll {
            views,
            proportional,
            child,
        } => View::sync_scroll(
            views.clone(),
            *proportional,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Offset { x, y, child } => {
            let offset_x = match evaluate(x, states)? {
                Value::Int(value) => value as i32,
                Value::Float(value) => value as i32,
                _ => return Err("Offset x must evaluate to a number".to_owned()),
            };
            let offset_y = match evaluate(y, states)? {
                Value::Int(value) => value as i32,
                Value::Float(value) => value as i32,
                _ => return Err("Offset y must evaluate to a number".to_owned()),
            };
            View::Offset {
                x: offset_x.clamp(-32_768, 32_768),
                y: offset_y.clamp(-32_768, 32_768),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::HoverAction {
            enter_action,
            exit_action,
            exit_delay_ms,
            hover_group,
            child,
        } => {
            let child_view = lower_widget(child, states, components, component_stack)?;
            if enter_action.is_none() && exit_action.is_none() {
                return Err("HoverAction requires an `enter` or `exit` action".to_owned());
            }
            child_view.on_hover(
                enter_action.clone(),
                exit_action.clone(),
                *exit_delay_ms,
                hover_group.clone(),
            )
        }
        Widget::Material { material, child } => {
            let Some(spec) = states.material(material) else {
                return Err(format!("unknown material `{material}`"));
            };
            View::Material {
                spec: spec.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        // REQ-560/audit: `.tooltip()` now lowers to a real, single-child
        // `ViewKind::Tooltip` that carries the declared options as typed
        // properties and paints the shared hover bubble. The reserved cursor
        // marker is kept *outside* it for `dsl_runtime_parity::query` pins and
        // to expose the marker identity to the hover machine.
        Widget::Tooltip {
            text,
            shortcut,
            delay_ms,
            child,
        } => {
            let child = lower_widget(child, states, components, component_stack)?;
            let detail = crate::widget_markers::encode(&crate::widget_markers::TooltipMarkerSpec {
                text: text.clone(),
                shortcut: shortcut.clone(),
                delay_ms: *delay_ms,
            });
            let tooltip = View::Tooltip {
                text: text.clone(),
                shortcut: shortcut.clone(),
                delay_ms: *delay_ms,
                child: Box::new(child),
            };
            View::accessible(
                tooltip.cursor(crate::dsl_runtime_parity::TOOLTIP_MARKER),
                crate::view::AccessibilityRole::Status,
                detail,
            )
        }
        Widget::FocusScope { trap, child } => {
            let child = lower_widget(child, states, components, component_stack)?;
            View::accessible(
                child.cursor(crate::dsl_runtime_parity::FOCUS_SCOPE_MARKER),
                crate::view::AccessibilityRole::Group,
                crate::widget_markers::encode(&crate::widget_markers::FocusScopeMarker { trap: *trap }),
            )
        }
        // REQ-363: the stable key now survives into the tree on a reserved
        // cursor marker (like the other REQ-560 wrappers), so the hero scene
        // matcher can register the node by id. `hero_transition` consumes the
        // binding; no dedicated ViewKind/wire change is needed.
        Widget::SharedElement { key, child } => {
            let child = lower_widget(child, states, components, component_stack)?;
            View::accessible(
                child.cursor(crate::dsl_runtime_parity::SHARED_ELEMENT_MARKER),
                crate::view::AccessibilityRole::Group,
                crate::widget_markers::encode(&crate::widget_markers::SharedElementMarker { key: key.clone() }),
            )
        }
        Widget::CanvasCursor { name, child } => lower_widget(child, states, components, component_stack)?
            .cursor(name.clone()),
        Widget::CanvasPointerLock { enabled, child } => {
            let child = lower_widget(child, states, components, component_stack)?;
            if *enabled {
                child.cursor(crate::app::CANVAS_POINTER_LOCK_MARKER)
            } else {
                child
            }
        }
        Widget::PointerLighting { enabled, child } => View::PointerLighting {
            enabled: *enabled,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Transformable {
            handles,
            preserve_aspect,
            snap_grid,
            child,
        } => {
            let child = lower_widget(child, states, components, component_stack)?;
            let detail = crate::widget_markers::encode(&crate::widget_markers::TransformableMarker {
                handles: handles.clone(),
                preserve_aspect: *preserve_aspect,
                snap_grid: *snap_grid,
            });
            View::accessible(
                child.cursor(crate::dsl_runtime_parity::TRANSFORMABLE_MARKER),
                crate::view::AccessibilityRole::Group,
                detail,
            )
        }
        Widget::NotificationToast { child, .. } => {
            // The toast binding itself is collected by `collect_toast_proposals`
            // at parse end and routed through `AmeRuntime::invoke_action_*` —
            // the widget tree lowers transparently to the interactive child.
            lower_widget(child, states, components, component_stack)?
        }
        Widget::CompositeInput { label, children } => {
            let mut views = Vec::with_capacity(children.len() + 1);
            if !label.is_empty() {
                views.push(View::Text(label.clone()));
            }
            for c in children {
                views.push(lower_widget(c, states, components, component_stack)?);
            }
            View::HStack(views)
        }
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => {
            let is_empty = match states.get(collection) {
                Some(Value::List(items)) => items.is_empty(),
                _ => false,
            };
            if is_empty {
                lower_widget(on_empty, states, components, component_stack)?
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }
        Widget::EditableText {
            binding, action, ..
        } => {
            let current = states.get(binding).map(|v| v.display()).unwrap_or_default();
            View::TextField(
                crate::view::TextFieldView::new(binding, current)
                    .change_action_id(resolve_action_id(states, action)),
            )
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            cancelled,
            timeout,
            content,
        } => {
            // Evaluates loading/error/cancelled/timeout/content based on status binding if present
            if let Some(val) = states.get(binding) {
                let status_str = val.display();
                if status_str == "loading" {
                    lower_widget(loading, states, components, component_stack)?
                } else if status_str == "error" && error.is_some() {
                    lower_widget(error.as_ref().unwrap(), states, components, component_stack)?
                } else if (status_str == "cancelled" || status_str == "canceled")
                    && cancelled.is_some()
                {
                    lower_widget(
                        cancelled.as_ref().unwrap(),
                        states,
                        components,
                        component_stack,
                    )?
                } else if status_str == "timeout" && timeout.is_some() {
                    lower_widget(
                        timeout.as_ref().unwrap(),
                        states,
                        components,
                        component_stack,
                    )?
                } else {
                    lower_widget(content, states, components, component_stack)?
                }
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }

        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::DynamicMaterial {
                material,
                intensity,
                drift,
                child,
            } => {
                let Some(declared) = states.material(material) else {
                    return Err(format!("unknown material `{material}`"));
                };
                let mut spec = declared.clone();
                // Reading through `evaluate` records the bindings as view
                // dependencies, so `set_binding` invalidates the tree and the next
                // rebuild paints with the freshly resolved values.
                if let Some(expression) = intensity {
                    let Value::Float(value) = super::evaluate(expression, states)? else {
                        return Err("material_dynamic intensity must evaluate to Float".to_owned());
                    };
                    if !value.is_finite() {
                        return Err("material_dynamic intensity must be finite".to_owned());
                    }
                    spec.intensity = (value as f32).clamp(0.0, 1.0);
                }
                if let Some(expression) = drift {
                    let Value::Float(value) = super::evaluate(expression, states)? else {
                        return Err("material_dynamic drift must evaluate to Float".to_owned());
                    };
                    if !value.is_finite() {
                        return Err("material_dynamic drift must be finite".to_owned());
                    }
                    spec.drift = (value as f32).clamp(0.0, 1.0);
                }
                View::Material {
                    spec,
                    child: Box::new(lower_widget(child, states, components, component_stack)?),
                }
            }
            WidgetMisc::ManagedOverlay {
                id,
                modal,
                escape_dismiss,
                focus_return,
                dismiss_action,
                base,
                overlay,
            } => {
                // Honest diagnostic: the runtime always dismisses on Escape and
                // always returns focus. Reject opt-outs rather than ignore them.
                if !escape_dismiss || !focus_return {
                    return Err(
                        "ManagedOverlay requires escape_dismiss=true and focus_return=true (the runtime always does both)"
                            .to_owned(),
                    );
                }
                let is_active = match states.get(id) {
                    Some(Value::Bool(b)) => *b,
                    _ => match states.get(&format!("show_{id}")) {
                        Some(Value::Bool(b)) => *b,
                        _ => false,
                    },
                };
                let base_view = lower_widget(base, states, components, component_stack)?;
                if is_active {
                    let content = lower_widget(overlay, states, components, component_stack)?;
                    let action_id = dismiss_action
                        .clone()
                        .unwrap_or_else(|| format!("__ame_managed_overlay_dismiss__{id}"));
                    if *modal {
                        View::overlay_with_dismissal(base_view, content, action_id)
                    } else {
                        View::overlay(base_view, content)
                    }
                } else {
                    base_view
                }
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(view))
}

/// Pure lowering-end-to-end checks for the motion modifiers catalogued in
/// `examples/motion_catalog.ame`. These deliberately assert only the *view*
/// contract (a real node with the expected `ViewKind` survives lowering);
/// the pixel contract is exercised by `render_ame` on the demo file.
#[cfg(test)]
mod motion_lowering_tests {
    use crate::view::{ViewKind, ViewNode, ViewTree};

    fn contains(node: &ViewNode, predicate: &dyn Fn(&ViewKind) -> bool) -> bool {
        predicate(&node.kind) || node.children.iter().any(|child| contains(child, predicate))
    }

    fn count(tree: &ViewTree, predicate: &dyn Fn(&ViewKind) -> bool) -> usize {
        fn walk(node: &ViewNode, predicate: &dyn Fn(&ViewKind) -> bool, acc: &mut usize) {
            if predicate(&node.kind) {
                *acc += 1;
            }
            for child in &node.children {
                walk(child, predicate, acc);
            }
        }
        let mut total = 0;
        walk(&tree.root, predicate, &mut total);
        total
    }

    fn lower_probe(modifier: &str) -> ViewTree {
        let source = format!(
            r#"
app MotionLowerProbe {{
  window {{ title: "probe" size: 320, 200 min_size: 200, 160 }}
  theme dark;
  view {{
    Card {{ Text("probe") }}
    .frame(width: 160, height: 48)
    {modifier}
  }}
}}
"#
        );
        let runtime = crate::lang::compile("motion_probe.ame", &source)
            .unwrap_or_else(|error| panic!("source compiles: {error}\n{source}"));
        runtime.view_tree().expect("lowers to a view tree")
    }

    #[test]
    fn each_motion_modifier_lowers_to_a_non_empty_view_tree() {
        let cases: &[(&str, fn(&ViewKind) -> bool)] = &[
            (".tilt()", |kind| matches!(kind, ViewKind::Tilt { .. })),
            (".orbit()", |kind| matches!(kind, ViewKind::Orbit { .. })),
            (".motion_blur()", |kind| {
                matches!(kind, ViewKind::MotionBlur { .. })
            }),
            (".page_curl()", |kind| {
                matches!(kind, ViewKind::PageCurl { .. })
            }),
            (".chain()", |kind| matches!(kind, ViewKind::Chain { .. })),
            (".collide()", |kind| {
                matches!(kind, ViewKind::Collision { .. })
            }),
            (".flock()", |kind| matches!(kind, ViewKind::Flocking { .. })),
            (".height_reveal()", |kind| {
                matches!(kind, ViewKind::HeightReveal { .. })
            }),
            (".minimize()", |kind| matches!(kind, ViewKind::Minimize { .. })),
            // NOTE: the parser currently leaves the closing `)` of
            // `.rolling_number(value: N)` unconsumed, so only the no-arg form
            // is expressible from `.ame` today (pinned here, parser is owned
            // by another agent).
            (".rolling_number()", |kind| {
                matches!(kind, ViewKind::RollingNumber { .. })
            }),
            (".chart_line()", |kind| {
                matches!(kind, ViewKind::ChartLine { .. })
            }),
            (".progress_morph()", |kind| {
                matches!(kind, ViewKind::ProgressMorph { .. })
            }),
            (".pointer_lighting()", |kind| {
                matches!(kind, ViewKind::PointerLighting { .. })
            }),
        ];
        assert_eq!(cases.len(), 13, "the catalog declares thirteen modifiers");
        for (modifier, expected) in cases {
            let tree = lower_probe(modifier);
            assert!(!tree.root.children.is_empty(), "{modifier}: empty tree");
            assert!(
                contains(&tree.root, &expected),
                "{modifier}: lowering dropped the expected ViewKind"
            );
        }
    }

    #[test]
    fn pointer_lighting_enabled_flag_survives_lowering() {
        let tree = lower_probe(".pointer_lighting(false)");
        assert!(contains(
            &tree.root,
            &|kind: &ViewKind| matches!(kind, ViewKind::PointerLighting { enabled: false })
        ));
    }

    #[test]
    fn tooltip_lowers_to_a_real_kind_inside_the_parity_marker() {
        let source = r#"
app TooltipLowerProbe {
  window { title: "probe" size: 400, 300 min_size: 240, 160 }
  view {
    Text("probe").tooltip("Help text", shortcut: "Ctrl+H", delay: 250)
  }
}
"#;
        let runtime = crate::lang::compile("tooltip_probe.ame", source)
            .unwrap_or_else(|error| panic!("source compiles: {error}\n{source}"));
        let tree = runtime.view_tree().expect("lowers to a view tree");

        // The REQ-560 marker/parity surface is unchanged.
        let capability = crate::dsl_runtime_parity::query(
            &tree,
            crate::dsl_runtime_parity::DeclarationKind::Tooltip,
        )
        .expect("tooltip marker survives");
        let tooltip = crate::widget_markers::decode::<crate::widget_markers::TooltipMarkerSpec>(&capability.detail)
            .expect("typed tooltip marker");
        assert_eq!(tooltip.text, "Help text");
        assert_eq!(
            capability.role,
            Some(crate::view::AccessibilityRole::Status)
        );
        let marker = tree.node(capability.id).expect("marker node");
        assert!(matches!(
            marker.kind,
            ViewKind::Cursor { ref name } if name == crate::dsl_runtime_parity::TOOLTIP_MARKER
        ));

        // The audit fix: options live on a real, pinnable wrapper node,
        // immediately inside the marker, not only in an a11y string.
        let tooltip = marker.children.first().expect("marker wraps a tooltip");
        match &tooltip.kind {
            ViewKind::Tooltip {
                text,
                shortcut,
                delay_ms,
            } => {
                assert_eq!(text, "Help text");
                assert_eq!(shortcut.as_deref(), Some("Ctrl+H"));
                assert_eq!(*delay_ms, Some(250));
            }
            other => panic!("expected ViewKind::Tooltip, got {other:?}"),
        }
        assert!(
            tooltip
                .children
                .iter()
                .any(|child| matches!(&child.kind, ViewKind::Text(value) if value == "probe")),
            "wrapped child survived lowering"
        );
    }

    #[test]
    fn motion_catalog_demo_lowers_every_declared_modifier() {
        let source = include_str!("../../../../examples/motion_catalog.ame");
        let runtime = crate::lang::compile("motion_catalog.ame", source).expect("demo compiles");
        let tree = runtime.view_tree().expect("demo lowers");
        assert!(!tree.root.children.is_empty(), "demo produced an empty tree");
        let expected: &[fn(&ViewKind) -> bool] = &[
            |kind| matches!(kind, ViewKind::Tilt { .. }),
            |kind| matches!(kind, ViewKind::MotionBlur { .. }),
            |kind| matches!(kind, ViewKind::PageCurl { .. }),
            |kind| matches!(kind, ViewKind::Chain { .. }),
            |kind| matches!(kind, ViewKind::Collision { .. }),
            |kind| matches!(kind, ViewKind::Flocking { .. }),
            |kind| matches!(kind, ViewKind::HeightReveal { .. }),
            |kind| matches!(kind, ViewKind::Minimize { .. }),
            |kind| matches!(kind, ViewKind::RollingNumber { .. }),
            |kind| matches!(kind, ViewKind::ChartLine { .. }),
            |kind| matches!(kind, ViewKind::ProgressMorph { .. }),
            |kind| matches!(kind, ViewKind::PointerLighting { .. }),
            |kind| matches!(kind, ViewKind::Orbit { .. }),
        ];
        for predicate in expected {
            assert_eq!(
                count(&tree, &predicate),
                1,
                "demo must contain exactly one node per modifier"
            );
        }
    }
}
