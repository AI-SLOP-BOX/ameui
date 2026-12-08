#![allow(clippy::too_many_arguments)]

use super::super::*;

impl WidgetRenderer {
    pub(super) fn register_stack_or_flow_metadata(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) {
                match &node.kind {
                    ViewKind::GestureSurface {
                        pinch,
                        pan_x,
                        pan_y,
                    } => {
                        self.gesture_surface_bounds
                            .push(super::GestureSurfaceBounds {
                                id: node.id,
                                pinch_binding: pinch.clone(),
                                pan_x_binding: pan_x.clone(),
                                pan_y_binding: pan_y.clone(),
                                x,
                                y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                                clips: self.active_clips.clone(),
                                paint_transform: self.paint_transform,
                            });
                    }
                    ViewKind::DragSource { action_id, payload } => {
                        self.drag_source_bounds.push(super::DragSourceBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            action_id: action_id.clone(),
                            payload: payload.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                            paint_transform: self.paint_transform,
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
                                is_timeline: false,
                                is_pagination: false,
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
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                            scroll_identity: self.active_scroll_paths.last().cloned(),
                            paint_transform: self.paint_transform,
                        });
                    }
                    ViewKind::ContextMenu { items } => {
                        self.context_menu_bounds.push(super::ContextMenuBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            items: items.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                        });
                    }
                    ViewKind::Cursor { name } => {
                        // REQ-560 marker: expose the real tooltip child as a
                        // hover target while keeping the marker's identity,
                        // a11y detail, and cursor bounds untouched.
                        let tooltip = node.children.first().and_then(|child| {
                            match &child.kind {
                                ViewKind::Tooltip { delay_ms, .. } => {
                                    Some(super::TooltipMarker {
                                        id: child.id,
                                        identity: child.identity.clone(),
                                        delay_ms: *delay_ms,
                                    })
                                }
                                _ => None,
                            }
                        });
                        self.cursor_bounds.push(super::CursorBounds {
                            name: name.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            tooltip,
                        });
                    }
                    ViewKind::HoverAction {
                        enter_action_id,
                        exit_action_id,
                        exit_delay_ms,
                        hover_group_id,
                    } => {
                        self.hover_action_bounds.push(HoverActionBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            enter_action_id: enter_action_id.clone(),
                            exit_action_id: exit_action_id.clone(),
                            exit_delay_ms: *exit_delay_ms,
                            hover_group_id: hover_group_id.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                        });
                    }
                    ViewKind::SelectionItem {
                        group,
                        key,
                        selected,
                        ..
                    } => {
                        self.selection_bounds.push(super::SelectionBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            group: group.clone(),
                            key: key.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            clips: self.active_clips.clone(),
                        });
                        if !self.preserve_interaction_metadata {
                            self.focus_order.push(FocusTarget {
                                id: node.id,
                                identity: node.identity.clone(),
                                is_text_field: false,
                                is_slider: false,
                                is_split_pane: false,
                                is_drag_source: false,
                                is_pagination: false,
                                is_timeline: false,
                            });
                        }
                        if *selected {
                            let rect = Rect::new(
                                f64::from(x),
                                f64::from(y),
                                f64::from(x + bounds.size.width),
                                f64::from(y + bounds.size.height),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.secondary_button_hover,
                                None,
                                &rect,
                            );
                            let accent = Rect::new(
                                f64::from(x),
                                f64::from(y),
                                f64::from(x + 3.0),
                                f64::from(y + bounds.size.height),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.accent,
                                None,
                                &accent,
                            );
                        }
                    }
                    _ => {}
                }
    }

    pub(super) fn paint_stack_overlays(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) {
            // REQ-560/audit: a real `.tooltip()` node paints the *same*
            // bubble as `Button.tooltip`, gated on the hover machine. The
            // marker registered this node's identity as the hover target.
            if let ViewKind::Tooltip { text, shortcut, .. } = &node.kind
                && self.machines.hover.shown_target() == Some(&node.identity)
            {
                let label = match shortcut.as_deref() {
                    Some(shortcut) if !shortcut.is_empty() => {
                        std::borrow::Cow::Owned(format!("{text}  {shortcut}"))
                    }
                    _ => std::borrow::Cow::Borrowed(text.as_str()),
                };
                crate::widgets::tooltip::paint_tooltip_bubble(
                    self,
                    scene,
                    theme,
                    &label,
                    [x, y, bounds.size.width, bounds.size.height],
                );
            }
            if matches!(node.kind, ViewKind::DragSource { .. })
                && self.focused_drag_source.as_ref() == Some(&node.identity)
            {
                let source_focus = RoundedRect::new(
                    f64::from(x + 1.0),
                    f64::from(y + 1.0),
                    f64::from(x + bounds.size.width - 1.0),
                    f64::from(y + bounds.size.height - 1.0),
                    theme.control_radius,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    theme.accent,
                    None,
                    &source_focus,
                );
            }
            if let ViewKind::DropTarget {
                accepts, preview, ..
            } = &node.kind
            {
                let target_bounds = super::DropTargetBounds {
                    id: node.id,
                    identity: node.identity.clone(),
                    action_id: String::new(),
                    accepts: accepts.clone(),
                    preview: *preview,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    clips: self.active_clips.clone(),
                    scroll_identity: self.active_scroll_paths.last().cloned(),
                    paint_transform: self.paint_transform,
                };
                let preview_rect = [x, y, bounds.size.width, bounds.size.height];
                let pointer_position = self
                    .machines
                    .drag
                    .active_ref()
                    .filter(|drag| {
                        drag.payload().is_some_and(|payload| {
                            drop_target_accepts_internal(accepts, payload)
                        }) && contains_drop_target(
                            &target_bounds,
                            drag.current_x(),
                            drag.current_y(),
                        )
                    })
                    .map(|drag| {
                        super::drop_position_for_rect(
                            *preview,
                            preview_rect,
                            drag.current_x(),
                            drag.current_y(),
                        )
                    });
                let file_position = self
                    .external_file_drag
                    .as_ref()
                    .filter(|drag| {
                        !drag.path.is_empty()
                            && drop_target_accepts_file(accepts, &drag.path)
                            && contains_drop_target(&target_bounds, drag.x, drag.y)
                    })
                    .map(|drag| {
                        super::drop_position_for_rect(*preview, preview_rect, drag.x, drag.y)
                    });
                let position = self
                    .keyboard_drop_position(&node.identity)
                    .or(pointer_position)
                    .or(file_position);
                if bounds.size.width >= 2.0
                    && bounds.size.height >= 2.0
                    && let Some(position) = position
                {
                    paint_drop_preview(
                        scene,
                        target_bounds.preview,
                        position,
                        [x, y, bounds.size.width, bounds.size.height],
                        theme,
                    );
                }
            }
    }
}
