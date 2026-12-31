use super::widget_misc::WidgetMisc;
use super::*;

fn resolve_surface_color(
    property: &str,
    value: &Option<String>,
    states: &dyn StateLookup,
) -> Result<Option<String>, String> {
    let Some(raw) = value.as_deref() else {
        return Ok(None);
    };
    if raw.contains('{') && raw.contains('}') {
        let resolved = render_template(raw, states)?;
        let trimmed = resolved.trim();
        let valid_hex = matches!(trimmed.len(), 7 | 9)
            && trimmed.starts_with('#')
            && trimmed[1..].bytes().all(|byte| byte.is_ascii_hexdigit());
        let valid_rgba = trimmed
            .strip_prefix("rgba(")
            .and_then(|s| s.strip_suffix(')'))
            .is_some_and(|inner| {
                let mut parts = inner.split(',');
                let ok_rgb = (0..3).all(|_| {
                    parts
                        .next()
                        .and_then(|p| p.trim().parse::<u8>().ok())
                        .is_some()
                });
                let ok_a = parts
                    .next()
                    .and_then(|p| p.trim().parse::<f32>().ok())
                    .is_some_and(|a| a.is_finite() && (0.0..=1.0).contains(&a));
                ok_rgb && ok_a && parts.next().is_none()
            });
        if !valid_hex && !valid_rgba {
            return Err(format!(
                "Card {property} `{resolved}` must be a #RRGGBB, #RRGGBBAA, or rgba(r, g, b, a) string"
            ));
        }
        Ok(Some(resolved))
    } else {
        Ok(Some(raw.to_owned()))
    }
}

/// REQ-450: bounds a `SettingsRow` label track. Kept in sync with the parser's
/// `label_width` range so an auto-derived width is always a legal row width.
const ALIGN_GROUP_MIN_LABEL_WIDTH: u32 = 48;
const ALIGN_GROUP_MAX_LABEL_WIDTH: u32 = 640;

/// Lowering-time estimate of a label's intrinsic width. The renderer measures
/// real glyph advances, which is not available while lowering, so use a
/// deliberately generous character-count heuristic. Only the *maximum* across
/// sibling rows matters: every row receives the same width, which is what pins
/// the value-side X to a single column.
fn align_group_label_width_hint(label: &str) -> u32 {
    let estimate = (label.chars().count() as u32)
        .saturating_mul(9)
        .saturating_add(24);
    estimate.clamp(ALIGN_GROUP_MIN_LABEL_WIDTH, ALIGN_GROUP_MAX_LABEL_WIDTH)
}

/// Lowers one settings row with an explicit label-track width. Shared by the
/// plain `SettingsRow` arm and by `AlignGroup` so both produce the exact same
/// `HStack[Text(label).frame(width), HStack(controls).grow(1)]` shape.
fn lower_settings_row_with_width(
    label: &str,
    label_width: u32,
    children: &[Widget],
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    let controls = children
        .iter()
        .map(|child| lower_widget(child, states, components, component_stack))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(View::HStack(vec![
        View::Text(label.to_owned()).frame(Some(label_width), None),
        View::HStack(controls)
            .grow(1)
            .with_accessibility_name(label),
    ]))
}

/// Layout, container, and miscellaneous widget arms split from `containers_effects`.
pub(crate) fn lower_containers_layout(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
            children,
        } => {
            let spacing = match evaluate(spacing, states)? {
                Value::Int(value) if (0..=256).contains(&value) => value as u32,
                Value::Float(value) if value.is_finite() && (0.0..=256.0).contains(&value) => {
                    value as u32
                }
                _ => return Err("AdaptiveGrid spacing must be a number 0-256".to_owned()),
            };
            let spec = crate::view::AdaptiveGridSpec {
                min_item_width: *min_item_width,
                max_item_width: *max_item_width,
                max_columns: *max_columns,
                spacing,
            };
            if !spec.is_valid() {
                return Err("AdaptiveGrid parameters are outside the supported ranges".to_owned());
            }
            View::adaptive_grid(
                spec,
                children
                    .iter()
                    .map(|child| lower_widget(child, states, components, component_stack))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        Widget::Grid {
            columns,
            spacing,
            children,
        } => View::grid(
            *columns,
            *spacing,
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Widget::AlignGroup(children) => {
            // REQ-450: pick the widest label among the direct rows once, then
            // give every row that same label track so the controls column
            // starts at an identical X. Rows that are not SettingsRows lower
            // normally (the name is a declaration-time grouping hint).
            let shared_width = children
                .iter()
                .filter_map(|child| match child {
                    Widget::SettingsRow { label, .. } => Some(align_group_label_width_hint(label)),
                    _ => None,
                })
                .max()
                .unwrap_or(ALIGN_GROUP_MIN_LABEL_WIDTH);
            View::VStack(
                children
                    .iter()
                    .map(|child| match child {
                        Widget::SettingsRow {
                            label, children, ..
                        } => lower_settings_row_with_width(
                            label,
                            shared_width,
                            children,
                            states,
                            components,
                            component_stack,
                        ),
                        _ => lower_widget(child, states, components, component_stack),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        Widget::SettingsRow {
            label,
            label_width,
            children,
        } => {
            // One shared label track aligns controls across sibling settings
            // rows, while Grow lets each control area use the remaining width.
            lower_settings_row_with_width(
                label,
                *label_width,
                children,
                states,
                components,
                component_stack,
            )?
        }
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            let input = lower_widget(child, states, components, component_stack)?.grow(1);
            let button = View::Button(
                ButtonView::new(render_template(label, states)?)
                    .action_id(resolve_action_id(states, action))
                    .secondary(),
            );
            // A zero-gap horizontal group keeps the trailing browse action
            // adjacent to its field while preserving normal focus and input nodes.
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 0,
                children: vec![input, button],
            }
        }
        Widget::NavigationItem {
            label,
            width,
            selected_expr,
            group,
            key,
            action,
            compact_expr,
            child,
        } => {
            let selected = match evaluate(selected_expr, states)? {
                Value::Bool(value) => value,
                _ => {
                    return Err(
                        "NavigationItem selected condition must evaluate to Bool".to_owned()
                    );
                }
            };
            let _compact = compact_expr
                .as_ref()
                .map(|expr| -> Result<bool, String> {
                    match evaluate(expr, states)? {
                        Value::Bool(value) => Ok(value),
                        _ => {
                            Err("NavigationItem compact condition must evaluate to Bool".to_owned())
                        }
                    }
                })
                .transpose()?;
            if _compact == Some(true) {
                return Err(
                    "NavigationItem(compact: true) is not supported: the row layout has no compact variant"
                        .to_owned(),
                );
            }
            let icon = lower_widget(child, states, components, component_stack)?;
            View::navigation_item(label, icon, *width, selected, group, key, action)
        }
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => View::grid_item(
            *column,
            *row,
            *columns,
            *rows,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Center(children) => View::Center(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::Card(children) => View::Card(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::CardStyled {
            children,
            padding,
            spacing,
            hover_color,
            hover_border_color,
            hover_duration_ms,
            hover_easing,
            hover_elevation,
            hover_strength,
            hover_scale,
            background_color,
            border_color,
            radius,
            corner_radii,
            border,
            border_width,
            on_tap,
            backdrop_blur,
            on_swipe_down,
        } => {
            let card = View::CardStyled {
                children: children
                    .iter()
                    .map(|child| lower_widget(child, states, components, component_stack))
                    .collect::<Result<_, _>>()?,
                padding: *padding,
                spacing: *spacing,
                hover_color: hover_color.clone(),
                hover_border_color: hover_border_color.clone(),
                hover_duration_ms: *hover_duration_ms,
                hover_easing: *hover_easing,
                hover_elevation: *hover_elevation,
                hover_strength: *hover_strength,
                hover_scale: *hover_scale,
                background_color: resolve_surface_color("background", background_color, states)?,
                border_color: resolve_surface_color("border_color", border_color, states)?,
                radius: *radius,
                corner_radii: *corner_radii,
                border: *border,
                border_width: *border_width,
                corner_smoothing: None,
                shadows: None,
            };
            let view = match on_tap {
                Some(action) => View::accessible_hit_area(
                    card,
                    crate::view::AccessibilityRole::Button,
                    "Tappable surface",
                    resolve_action_id(states, action).into_owned(),
                ),
                None => card,
            };
            let view = match on_swipe_down {
                Some(action) => View::BottomSheetPanel {
                    dismiss_action: Some(resolve_action_id(states, action).into_owned()),
                    child: Box::new(view),
                },
                None => view,
            };
            match backdrop_blur {
                Some(radius) => View::backdrop_blur(*radius, view),
                None => view,
            }
        }
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            let base = lower_widget(&children[0], states, components, component_stack)?;
            let foreground = lower_widget(&children[1], states, components, component_stack)?;
            match dismiss_action {
                Some(action) => View::overlay_with_dismissal(base, foreground, action),
                None => View::overlay(base, foreground),
            }
        }
        Widget::AutoHide { child } => View::AutoHide {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::BottomSheet {
            id,
            dismiss_action,
            base,
            content,
        } => {
            let is_active = match states.get(id) {
                Some(Value::Bool(open)) => *open,
                _ => match states.get(&format!("show_{id}")) {
                    Some(Value::Bool(open)) => *open,
                    _ => false,
                },
            };
            let base_view = lower_widget(base, states, components, component_stack)?;
            if !is_active {
                base_view
            } else {
                let content_view = lower_widget(content, states, components, component_stack)?;
                let safe_bottom = match states.get("safe_area_bottom") {
                    Some(Value::Float(value)) if value.is_finite() => *value as f32,
                    _ => 0.0,
                };
                let ime = match states.get("ime_height") {
                    Some(Value::Float(value)) if value.is_finite() => *value as f32,
                    _ => 0.0,
                };
                let bottom = crate::bottom_sheet::effective_bottom_inset(safe_bottom, ime)
                    .round()
                    .clamp(0.0, 4096.0) as u32;
                let padded = View::Padding {
                    insets: crate::view::EdgeInsets {
                        bottom,
                        ..Default::default()
                    },
                    child: Box::new(content_view),
                };
                let action_id = resolve_action_id(states, dismiss_action).into_owned();
                let panel = View::BottomSheetPanel {
                    dismiss_action: Some(action_id),
                    child: Box::new(padded),
                };
                let foreground = View::VStack(vec![View::Spacer, panel]);
                View::Overlay {
                    base: Box::new(base_view),
                    foreground: Box::new(foreground),
                    dismiss_action_id: None,
                }
            }
        }
        Widget::Ledger {
            kind,
            title,
            children,
        } => View::Ledger {
            kind: *kind,
            title: title.clone(),
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        },
        Widget::DeckSwitcher {
            config,
            header,
            dots,
            dismiss_action,
            change_action,
            children,
        } => View::DeckSwitcher {
            config: *config,
            header: *header,
            dots: *dots,
            dismiss_action: dismiss_action
                .as_ref()
                .map(|action| resolve_action_id(states, action).into_owned()),
            change_action: change_action
                .as_ref()
                .map(|action| resolve_action_id(states, action).into_owned()),
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        },
        Widget::AnimatedVisibility { child } => {
            View::animated_visibility(lower_widget(child, states, components, component_stack)?)
        }
        Widget::Static { child } => {
            View::static_subtree(lower_widget(child, states, components, component_stack)?)
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
        } => View::Padding {
            insets: EdgeInsets::vertical_horizontal(*vertical, *horizontal),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::SafeArea {
            top,
            right,
            bottom,
            left,
            child,
        } => {
            let inset = |name: &str| match states.get(name) {
                Some(Value::Float(value)) if value.is_finite() => {
                    value.round().clamp(0.0, 4096.0) as u32
                }
                Some(Value::Int(value)) => (*value).clamp(0, 4096) as u32,
                _ => 0,
            };
            View::Padding {
                insets: EdgeInsets {
                    top: if *top { inset("safe_area_top") } else { 0 },
                    right: if *right { inset("safe_area_right") } else { 0 },
                    bottom: if *bottom {
                        inset("safe_area_bottom")
                    } else {
                        0
                    },
                    left: if *left { inset("safe_area_left") } else { 0 },
                },
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Indent { depth, child } => {
            let Value::Int(depth) = evaluate(depth, states)? else {
                return Err("Indent depth must evaluate to Int".to_owned());
            };
            let left = depth.clamp(0, 64) as u32 * 16;
            View::Padding {
                insets: EdgeInsets {
                    left,
                    ..EdgeInsets::default()
                },
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::MaxWidth { width, child } => View::MaxWidth {
            width: *width,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Frame {
            width,
            height,
            animation,
            child,
        } => View::Frame {
            width: *width,
            height: *height,
            animation: animation.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            let height = match evaluate(height, states)? {
                Value::Int(value) => value as f32,
                Value::Float(value) => value as f32,
                _ => return Err("RelativeFrame height must evaluate to a number".to_owned()),
            };
            if !height.is_finite() || !(0.0..=4.0).contains(&height) {
                return Err("RelativeFrame height must be a finite fraction from 0 to 4".to_owned());
            }
            View::relative_height(
                lower_widget(child, states, components, component_stack)?,
                height,
                *min_height,
                *max_height,
            )
        }
        Widget::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => {
            let width = match evaluate(width, states)? {
                Value::Int(value) => value as f32,
                Value::Float(value) => value as f32,
                _ => return Err("RelativeWidth width must evaluate to a number".to_owned()),
            };
            if !width.is_finite() || !(0.0..=4.0).contains(&width) {
                return Err("RelativeWidth width must be a finite fraction from 0 to 4".to_owned());
            }
            View::relative_width(
                lower_widget(child, states, components, component_stack)?,
                width,
                *min_width,
                *max_width,
            )
        }
        Widget::MinWidth { width, child } => View::LayoutLimits {
            min_width: Some(*width),
            max_width: None,
            min_height: None,
            max_height: None,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Grow { weight, child } => View::Grow {
            weight: *weight,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::FillAvailable {
            min_width,
            max_width,
            min_height,
            max_height,
            priority,
            child,
        } => View::fill_available(
            lower_widget(child, states, components, component_stack)?,
            *min_width,
            *max_width,
            *min_height,
            *max_height,
            *priority,
        ),
        Widget::Align { alignment, child } => View::Aligned {
            alignment: *alignment,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            let base = lower_widget(base, states, components, component_stack)?;
            match evaluate(open, states)? {
                Value::Bool(false) => base,
                Value::Bool(true) => {
                    let content = lower_widget(content, states, components, component_stack)?;
                    View::overlay_with_dismissal(base, content, action)
                }
                _ => return Err("Dialog open condition must evaluate to Bool".to_owned()),
            }
        }
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            scrollbar,
            scroll_observer,
            children,
        } => {
            let follow_bottom = match follow_binding.as_ref().and_then(|name| states.get(name)) {
                Some(Value::Bool(value)) => *value,
                Some(_) => return Err("ScrollView follow binding must be Bool".to_owned()),
                None if follow_binding.is_some() => {
                    return Err("ScrollView follow binding is missing".to_owned());
                }
                None => false,
            };
            let scroll_to = match scroll_binding.as_ref().and_then(|name| states.get(name)) {
                Some(Value::Int(value)) => Some(*value),
                Some(_) => return Err("ScrollView scroll_to binding must be Int".to_owned()),
                None if scroll_binding.is_some() => {
                    return Err("ScrollView scroll_to binding is missing".to_owned());
                }
                None => None,
            };
            let lowered_children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            let view = crate::view::controlled_scroll_view(
                *height,
                follow_bottom,
                scroll_to,
                lowered_children,
            )
            .scrollbar(*scrollbar);
            if let Some(obs) = scroll_observer {
                view.scroll_observer(obs.clone())
            } else {
                view
            }
        }
        Widget::HorizontalScrollView {
            width,
            scroll_binding,
            scrollbar,
            scroll_observer,
            children,
        } => {
            let scroll_to = match scroll_binding.as_ref().and_then(|name| states.get(name)) {
                Some(Value::Int(value)) => Some(*value),
                Some(_) => {
                    return Err("HorizontalScrollView scroll_to binding must be Int".to_owned());
                }
                None if scroll_binding.is_some() => {
                    return Err("HorizontalScrollView scroll_to binding is missing".to_owned());
                }
                None => None,
            };
            let lowered_children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            let view =
                crate::view::controlled_horizontal_scroll_view(*width, scroll_to, lowered_children)
                    .scrollbar(*scrollbar);
            if let Some(obs) = scroll_observer {
                view.scroll_observer(obs.clone())
            } else {
                view
            }
        }
        Widget::Spacer => View::Spacer,
        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::Breadcrumb { action, items } => {
                let entries = items
                    .iter()
                    .map(|item| {
                        crate::view::BreadcrumbItem::new(
                            item.label.clone(),
                            item.target.clone().unwrap_or_default(),
                        )
                    })
                    .collect::<Vec<_>>();
                crate::view::Breadcrumb(entries, action.clone())
            }
            WidgetMisc::Divider { thickness } => crate::view::DividerWithThickness(*thickness),

            WidgetMisc::AccessibleHitArea {
                role,
                name,
                action_id,
                child,
            } => View::accessible_hit_area(
                lower_widget(child, states, components, component_stack)?,
                *role,
                name.clone(),
                action_id.clone(),
            ),
            WidgetMisc::AccessibilityLabel { name, child } => {
                let resolved = render_template(name, states)?;
                lower_widget(child, states, components, component_stack)?
                    .with_accessibility_name(resolved)
            }
            WidgetMisc::SettingsSection { title, children } => {
                let mut section = vec![View::Caption(title.clone())];
                for child in children {
                    section.push(
                        lower_widget(child, states, components, component_stack)?.padding_insets(
                            crate::view::EdgeInsets {
                                top: 0,
                                right: 0,
                                bottom: 0,
                                left: 12,
                            },
                        ),
                    );
                }
                View::VStack(section)
            }
            WidgetMisc::SettingsCard { title, children } => {
                let mut content = Vec::with_capacity(children.len() + 1);
                content.push(View::Caption(title.clone()));
                for child in children {
                    content.push(lower_widget(child, states, components, component_stack)?);
                }
                View::CardStyled {
                    children: vec![View::Stack {
                        axis: StackAxis::Vertical,
                        spacing: 12,
                        children: content,
                    }],
                    padding: Some(16),
                    spacing: Some(12),
                    hover_color: None,
                    hover_border_color: None,
                    hover_duration_ms: None,
                    hover_easing: None,
                    hover_elevation: None,
                    hover_strength: None,
                    hover_scale: None,
                    background_color: None,
                    border_color: None,
                    radius: None,
                    corner_radii: None,
                    border: None,
                    border_width: None,
                    corner_smoothing: None,
                    shadows: None,
                }
            }
            WidgetMisc::NamedGrid {
                rows,
                columns,
                areas,
                spacing,
                children,
            } => {
                let row_refs: Vec<(&str, f64)> =
                    rows.iter().map(|(n, w)| (n.as_str(), *w)).collect();
                let col_refs: Vec<(&str, f64)> =
                    columns.iter().map(|(n, w)| (n.as_str(), *w)).collect();
                let area_refs: Vec<(&str, &str, &str, &str, &str)> = areas
                    .iter()
                    .map(|a| {
                        (
                            a.name.as_str(),
                            a.row_start.as_str(),
                            a.row_end.as_str(),
                            a.col_start.as_str(),
                            a.col_end.as_str(),
                        )
                    })
                    .collect();
                let mut lowered_children = Vec::with_capacity(children.len());
                for child in children {
                    let Widget::Misc(misc) = child else {
                        return Err(
                            "every direct child of NamedGrid must use `.grid_area(\"...\")`"
                                .to_owned(),
                        );
                    };
                    let WidgetMisc::GridArea { area, child: inner } = misc.as_ref() else {
                        return Err(
                            "every direct child of NamedGrid must use `.grid_area(\"...\")`"
                                .to_owned(),
                        );
                    };
                    let view = lower_widget(inner, states, components, component_stack)?;
                    lowered_children.push((area.as_str(), view));
                }
                View::named_grid_with_spacing(
                    &row_refs,
                    &col_refs,
                    &area_refs,
                    *spacing,
                    lowered_children,
                )?
            }
            WidgetMisc::GridArea { .. } => {
                return Err(
                    "`.grid_area(...)` can only be used on direct children of NamedGrid".to_owned(),
                );
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(view))
}
