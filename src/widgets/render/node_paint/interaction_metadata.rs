use super::*;

pub(super) struct StructuralPaintContext<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl WidgetRenderer {
    pub(super) fn paint_structural_interactions(
        &mut self,
        context: StructuralPaintContext<'_>,
    ) -> Result<(), String> {
        let StructuralPaintContext {
            scene,
            node,
            states,
            theme,
            x,
            y,
            width,
            height,
        } = context;
        // Selection decoration is part of the pixels, not interaction
        // metadata. Keep it visible through IgnorePointer and retained-scene
        // bookkeeping modes; only the bounds/focus registration below is gated.
        if let ViewKind::SelectionItem { selected, .. } = &node.kind {
            let selected_alpha = self.sample_selection_alpha(&node.identity, *selected);
            if selected_alpha > 0.0 {
                let row_radius = theme.control_radius.min(f64::from(height.max(0.0)) * 0.5);
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    row_radius,
                );
                let background = theme.secondary_button_hover.to_rgba8();
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(
                        background.r,
                        background.g,
                        background.b,
                        (f32::from(background.a) * selected_alpha)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ),
                    None,
                    &rect,
                );
                let accent_width = 3.5_f32.min(width.max(0.0));
                let accent_height = 18.0_f32.min(height.max(0.0));
                let accent_left = x + 5.0_f32.min((width - accent_width).max(0.0) * 0.5);
                let accent_top = y + (height - accent_height) * 0.5;
                let accent = RoundedRect::new(
                    f64::from(accent_left),
                    f64::from(accent_top),
                    f64::from(accent_left + accent_width),
                    f64::from(accent_top + accent_height),
                    f64::from((accent_width.min(accent_height) * 0.5).min(2.0)),
                );
                let accent_color = theme.accent.to_rgba8();
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(
                        accent_color.r,
                        accent_color.g,
                        accent_color.b,
                        (f32::from(accent_color.a) * selected_alpha)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ),
                    None,
                    &accent,
                );
            }
            if self.focused_button.as_ref() == Some(&node.identity) && width > 0.0 && height > 0.0 {
                let row_radius = theme.control_radius.min(f64::from(height) * 0.5);
                paint_focus_ring(scene, x, y, width, height, row_radius, theme.focus_ring);
            }
        }
        if self.should_record_interaction_metadata() {
            match &node.kind {
                ViewKind::HoverAction {
                    enter_action_id,
                    exit_action_id,
                    exit_delay_ms,
                    hover_group_id,
                } => {
                    self.hover_action_bounds.push(super::HoverActionBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        enter_action_id: enter_action_id.clone(),
                        exit_action_id: exit_action_id.clone(),
                        exit_delay_ms: *exit_delay_ms,
                        hover_group_id: hover_group_id.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
                ViewKind::FocusAction {
                    enter_action_id,
                    exit_action_id,
                } => {
                    self.focus_action_bounds.push(super::FocusActionBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        enter_action_id: enter_action_id.clone(),
                        exit_action_id: exit_action_id.clone(),
                    });
                }
                ViewKind::ActionCard { .. } => {
                    let hovered = states
                        .state_for(&node.identity, false)
                        .map_err(|error| error.to_string())?;
                    let pressed = states
                        .state_for(&button_pressed_path(&node.identity), false)
                        .map_err(|error| error.to_string())?;
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: false,
                        tooltip: None,
                        selection_group: None,
                        selection_key: None,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                ViewKind::ActionArea { disabled, .. } => {
                    let hovered = states
                        .state_for(&node.identity, false)
                        .map_err(|error| error.to_string())?;
                    let pressed = states
                        .state_for(&button_pressed_path(&node.identity), false)
                        .map_err(|error| error.to_string())?;
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: *disabled,
                        tooltip: None,
                        selection_group: None,
                        selection_key: None,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: false,
                            is_split_pane: false,
                            is_drag_source: false,
                        });
                    }
                }
                ViewKind::DragSource { action_id, payload } => {
                    self.drag_source_bounds.push(super::DragSourceBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        action_id: action_id.clone(),
                        payload: payload.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    if self
                        .drag_source_bounds
                        .last()
                        .is_some_and(super::drag_source_visible)
                    {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: false,
                            is_split_pane: false,
                            is_drag_source: true,
                        });
                    }
                }
                ViewKind::DropTarget {
                    action_id,
                    accepts,
                    preview,
                } => {
                    self.drop_target_bounds.push(super::DropTargetBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        action_id: action_id.clone(),
                        accepts: accepts.clone(),
                        preview: *preview,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                        scroll_identity: self.active_scroll_paths.last().cloned(),
                    });
                }
                ViewKind::ContextMenu { items } => {
                    self.context_menu_bounds.push(super::ContextMenuBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        items: items.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
                ViewKind::Tooltip { text, delay_ms } => {
                    self.tooltip_bounds.push(super::TooltipBounds {
                        identity: node.identity.clone(),
                        text: text.clone(),
                        delay_ms: *delay_ms,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
                ViewKind::CursorRegion { cursor } => {
                    self.cursor_region_bounds.push(super::CursorRegionBounds {
                        cursor: *cursor,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
                ViewKind::NotificationToast {
                    status,
                    message,
                    duration_ms,
                } => {
                    self.seen_toast_nodes.insert(node.identity.clone());
                    let previous = self
                        .toast_statuses
                        .insert(node.identity.clone(), status.clone());
                    if previous.as_ref().is_some_and(|previous| previous != status) {
                        if message.is_some() {
                            self.active_toasts.insert(
                                node.identity.clone(),
                                super::ActiveToast {
                                    status: status.clone(),
                                    expires_at: Instant::now()
                                        + std::time::Duration::from_millis(u64::from(*duration_ms)),
                                },
                            );
                        } else {
                            self.active_toasts.remove(&node.identity);
                        }
                    }
                    if self
                        .active_toasts
                        .get(&node.identity)
                        .is_some_and(|active| active.status == *status)
                        && let Some(message) = message
                    {
                        self.toast_bounds.push(super::ToastBounds {
                            identity: node.identity.clone(),
                            message: message.clone(),
                            is_error: matches!(status.as_str(), "error" | "cancelled" | "timeout"),
                        });
                    }
                }
                ViewKind::FocusScope { trap } => {
                    self.focus_scope_bounds.push(super::FocusScopeBounds {
                        identity: node.identity.clone(),
                        trap: *trap,
                    });
                }
                ViewKind::SelectionItem { group, key, .. } => {
                    self.selection_bounds.push(super::SelectionBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        group: group.clone(),
                        key: key.clone(),
                        exclusive: false,
                        disabled: false,
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }
}
