// Paint helpers receive the explicit scene and frame context they operate on.
#![allow(clippy::too_many_arguments)]

use super::*;

/// REQ-default squircle: a plain `View::Card` gets a subtle G2-continuous
/// corner by default. `CardStyled.corner_smoothing` still wins, including an
/// explicit `0.0` that restores the circular control path.
const DEFAULT_CARD_CORNER_SMOOTHING: f32 = 0.35;

impl WidgetRenderer {
    pub(super) fn paint_stack_or_flow(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        // SyncScroll is a layout/paint pass-through, but its named viewports
        // must be resolved to structural identities before any scroll event
        // arrives. Register the group here, alongside the scroll bounds that
        // are rebuilt in this same frame.
        if !self.preserve_interaction_metadata
            && let ViewKind::SyncScroll { views, proportional } = &node.kind
        {
            self.register_sync_group(views, *proportional, node);
        }
        match &node.kind {
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::ZStack
            | ViewKind::Positioned { .. }
            | ViewKind::Grid { .. }
            | ViewKind::GridSpan { .. }
            | ViewKind::Responsive { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::Spacer
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::RelativeWidth { .. }
            | ViewKind::Grow { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::Cursor { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::Offset { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::SyncScroll { .. }
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::BackdropBlur { .. }
            | ViewKind::PaintEffect { .. }
            | ViewKind::Lottie { .. }
            | ViewKind::LevelMeter { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::GestureSurface { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::KeepAlive { .. }
            | ViewKind::AnimatedVisibility
            | ViewKind::Conditional { .. } => {
                if !self.preserve_interaction_metadata {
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
                // A `.transformable(...)` marker paints its declared corners
                // and persists the clamped state under its identity. A drag
                // produces a non-identity affine for the wrapped child only;
                // unmarked trees skip this branch entirely.
                let mut transformable_affine = None;
                if let Some((spec, seed)) = crate::dsl_runtime_parity::transformable_marker(
                    node,
                    [x, y, bounds.size.width, bounds.size.height],
                ) {
                    let marker_bounds = [x, y, bounds.size.width, bounds.size.height];
                    let state = self.sync_transform_marker(
                        node.id,
                        &node.identity,
                        spec,
                        seed,
                        marker_bounds,
                    );
                    crate::widgets::inspector_helpers::transform_handle_paint::paint_transform_handles_with_transform(
                        scene,
                        &state.spec,
                        marker_bounds,
                        theme.accent,
                        Some(state.affine()),
                    );
                    if !state.is_default() {
                        transformable_affine = Some(state.affine());
                    }
                }
                // REQ-440: set only by a card that declared an explicit radius;
                // carried past the paint block so children can be pushed/popped
                // around their paint loops.
                let mut concentric_context: Option<(f32, f32)> = None;
                let mut card_clip_shape: Option<vello::kurbo::BezPath> = None;
                if matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. }) {
                    let declared_radius: Option<f32> = match &node.kind {
                        ViewKind::CardStyled { radius, .. } => *radius,
                        _ => None,
                    };
                    let mut effective_radius: f32 =
                        declared_radius.unwrap_or(theme.panel_radius as f32);
                    // A nested card whose ancestor declared an explicit radius
                    // shrinks its corners by that ancestor's padding so the two
                    // stay concentric. Gate on the *parent* context being present
                    // (we only push for explicit-radius cards) so default-themed
                    // nested cards keep their original radius.
                    if declared_radius.is_none() {
                        if let Some(&(parent_radius, parent_padding)) =
                            self.concentric_parents.last()
                        {
                            effective_radius = super::concentric::concentric_child_radius(
                                parent_radius,
                                parent_padding,
                            );
                        }
                    }
                    if declared_radius.is_some() {
                        let this_card_padding: f32 = match &node.kind {
                            ViewKind::CardStyled {
                                padding: Some(padding),
                                ..
                            } => *padding as f32,
                            _ => theme.panel_padding_x as f32,
                        };
                        concentric_context = Some((effective_radius, this_card_padding));
                    }
                    self.card_bounds.push(CardBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        radius: effective_radius,
                        hover_duration_ms: match &node.kind {
                            ViewKind::CardStyled {
                                hover_duration_ms, ..
                            } => hover_duration_ms.unwrap_or(140),
                            _ => 140,
                        },
                        hover_easing: match &node.kind {
                            ViewKind::CardStyled { hover_easing, .. } => {
                                hover_easing.unwrap_or(crate::view::Easing::EaseOut)
                            }
                            _ => crate::view::Easing::EaseOut,
                        },
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    // Paint the hover cue between the surface and children so
                    // it cannot tint text, icons, or other card content.
                    let (
                        hover_color_override,
                        hover_border_color_override,
                        hover_strength,
                        background,
                        border_color,
                        radius,
                        border_enabled,
                        hover_elevation,
                    ) = match &node.kind {
                        ViewKind::CardStyled {
                            hover_color,
                            hover_border_color,
                            hover_elevation,
                            hover_strength,
                            background_color,
                            border_color,
                            border,
                            ..
                        } => (
                            card_hover_color(hover_color.as_deref()),
                            card_hover_color(hover_border_color.as_deref()),
                            // Kagari-style quiet default (see the pinned
                            // constant): a plain `View::Card` is a static
                            // container, so focusing a child cannot flood the
                            // whole panel with the selection color.
                            hover_strength
                                .unwrap_or(super::DEFAULT_CARD_HOVER_STRENGTH)
                                .clamp(0.0, 1.0),
                            card_hover_color(background_color.as_deref()).unwrap_or(theme.surface),
                            card_hover_color(border_color.as_deref())
                                .unwrap_or(theme.surface_border),
                            effective_radius as f64,
                            border.unwrap_or(true),
                            hover_elevation.unwrap_or(3.0).clamp(0.0, 64.0),
                        ),
                        _ => (
                            None,
                            None,
                            1.0,
                            theme.surface,
                            theme.surface_border,
                            effective_radius as f64,
                            true,
                            3.0,
                        ),
                    };
                    // Apply one multiplier to all three hover cues so a softer
                    // setting does not leave a disproportionately strong rim.
                    let hover_alpha = self.sample_card_hover(&node.identity) * hover_strength;
                    // Cards are layout containers, not tab stops. Reflect focus
                    // from an interactive descendant on the containing surface —
                    // but a static surface (strength and elevation both zero,
                    // matching the `.ame` `Surface` default) stays quiet.
                    let static_surface = hover_strength <= 0.0 && hover_elevation <= 0.0;
                    let focused_within = !static_surface
                        && [
                            self.focused_text_field.as_ref(),
                            self.focused_button.as_ref(),
                            self.focused_slider.as_ref(),
                            self.focused_split_pane.as_ref(),
                            self.focused_drag_source.as_ref(),
                            self.focused_pagination.as_ref(),
                        ]
                        .into_iter()
                        .flatten()
                        .any(|focused| {
                            focused.segments.len() > node.identity.segments.len()
                                && focused.segments.starts_with(&node.identity.segments)
                        });
                    let feedback_alpha = if focused_within { 1.0 } else { hover_alpha };
                    // Surface overrides only the base paint; Card and Surface share layout and hover behavior.
                    let inset: f32 = if border_enabled { 1.0 } else { 0.0 };
                    // REQ-441 + default squircle: a smoothing factor of 0
                    // reproduces the circular corner exactly (same kappa cubic
                    // vello uses for a RoundedRect); larger values interpolate
                    // the corner toward a G2-continuous superellipse-like shape.
                    // A plain `View::Card` now defaults to a subtle smoothing so
                    // its corners are gently continuous; an explicit
                    // `CardStyled.corner_smoothing` always overrides it.
                    // The generated BezPath feeds every fill/stroke of this
                    // surface so the border, fill, hover glow and focus ring
                    // stay aligned.
                    let corner_smoothing: f32 = match &node.kind {
                        ViewKind::CardStyled {
                            corner_smoothing, ..
                        } => corner_smoothing.unwrap_or(0.0),
                        ViewKind::Card => DEFAULT_CARD_CORNER_SMOOTHING,
                        _ => 0.0,
                    };
                    let border_shape = super::squircle::smooth_rounded_rect_path(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        radius + 1.0,
                        corner_smoothing,
                    );
                    let card = super::squircle::smooth_rounded_rect_path(
                        f64::from(x + inset),
                        f64::from(y + inset),
                        f64::from(x + bounds.size.width - inset),
                        f64::from(y + bounds.size.height - inset),
                        (radius - f64::from(inset)).max(0.0),
                        corner_smoothing,
                    );
                    card_clip_shape = Some(card.clone());
                    // REQ-449: shadow effects are an optional Rust view option
                    // on CardStyled; absent means the original paint path.
                    let shadows = match &node.kind {
                        ViewKind::CardStyled { shadows, .. } => shadows.as_ref(),
                        _ => None,
                    };
                    // The key/ambient layers go behind the surface so only
                    // their blurred halo is visible outside the border.
                    let default_card_shadow = if shadows.is_none() && matches!(&node.kind, ViewKind::Card) {
                        let bg = theme.background.to_rgba8();
                        let dark_mode = bg.r < 64 && bg.g < 64 && bg.b < 64;
                        Some(crate::view::SoftShadowSpec::new(
                            [0.0, 2.0],
                            10.0,
                            if dark_mode { 52 } else { 14 },
                            20.0,
                            if dark_mode { 26 } else { 8 },
                        ))
                    } else {
                        None
                    };
                    if let Some(soft) = shadows.and_then(|e| e.soft.as_ref()).or(default_card_shadow.as_ref()) {
                        shadow_paint::paint_soft_shadow(scene, soft, x, y, bounds.size.width, bounds.size.height, radius as f32);
                    }
                    if border_enabled {
                        // Fill ONLY the rim. Painting the whole border_shape
                        // first would leave an opaque plate under the inset
                        // background, so a translucent `#RRGGBBAA` fill would
                        // blend against that plate instead of the real scene
                        // behind the card — the panel would look opaque even
                        // though its alpha reached `scene.fill`. Concatenating
                        // the two closed paths and filling EvenOdd cancels the
                        // interior (winding 2) and paints only the 1px frame
                        // (winding 1), pixel-identical to the old fill+inset
                        // for opaque cards but transparent in the middle.
                        let mut rim = border_shape.clone();
                        rim.extend(card.elements().iter().copied());
                        scene.fill(Fill::EvenOdd, Affine::IDENTITY, border_color, None, &rim);
                    }
                    scene.fill(Fill::NonZero, Affine::IDENTITY, background, None, &card);
                    // REQ-449: the inset shadow darkens pixels just inside the
                    // border. It is painted before children so content stays
                    // untouched, and the luminance falloff is observable in
                    // the border band of the rendered frame.
                    if let Some(effects) = shadows
                        && let Some(inner) = &effects.inner
                    {
                        shadow_paint::paint_inner_shadow(
                            scene,
                            inner,
                            x,
                            y,
                            bounds.size.width,
                            bounds.size.height,
                            radius as f32,
                            corner_smoothing,
                        );
                    }
                    if feedback_alpha > 0.0 && hover_elevation > 0.0 {
                        // Keep the old 3px shadow as the omitted-value default;
                        // scale offset, opacity, and blur together for explicit elevations.
                        let shadow_offset = f64::from(hover_elevation * 0.5);
                        let shadow_alpha =
                            (36.0 * (hover_elevation / 3.0).min(2.0) * feedback_alpha).round()
                                as u8;
                        let shadow = Rect::new(
                            f64::from(x),
                            f64::from(y) + shadow_offset,
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height) + shadow_offset,
                        );
                        scene.draw_blurred_rounded_rect(
                            Affine::IDENTITY,
                            shadow,
                            Color::from_rgba8(0, 0, 0, shadow_alpha),
                            theme.panel_radius,
                            f64::from(hover_elevation),
                        );
                        let selection = if focused_within {
                            theme.focus_ring
                        } else {
                            hover_color_override.unwrap_or(theme.selection)
                        }
                        .to_rgba8();
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgba8(
                                selection.r,
                                selection.g,
                                selection.b,
                                (f32::from(selection.a) * feedback_alpha * 0.35).round() as u8,
                            ),
                            None,
                            &card,
                        );
                        let outline = if focused_within {
                            theme.focus_ring
                        } else {
                            hover_border_color_override.unwrap_or(theme.accent)
                        }
                        .to_rgba8();
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if focused_within { 2.0 } else { 1.25 }),
                            Affine::IDENTITY,
                            Color::from_rgba8(
                                outline.r,
                                outline.g,
                                outline.b,
                                (f32::from(outline.a)
                                    * if focused_within { 1.0 } else { 150.0 / 255.0 }
                                    * feedback_alpha)
                                    .round() as u8,
                            ),
                            None,
                            &border_shape,
                        );
                    }
                }
                // REQ-199/203: Cards bound their subtree to the rounded
                // surface; children that exceed the declared box — and any
                // siblings that would collide with them — are clipped in the
                // scene and hidden from hit testing via `active_clips`.
                // Explicit-size Frames are deliberately NOT clipped: declared
                // presentation transforms (`.scale(2.0)`) intentionally bleed
                // beyond their layout bounds, and the REQ-358 contract taps
                // in that painted-but-not-laid-out region must keep working.
                // Ordinary stacks/ZStacks are not clipped either.
                let forced_clip = match &node.kind {
                    ViewKind::Card | ViewKind::CardStyled { .. } => Some(ClipBounds {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                    }),
                    _ => None,
                };
                // REQ-440: publish this card's concentric geometry to nested
                // cards for the duration of their paint, then unwind it. The
                // context is present only for explicit-radius cards.
                if let Some(context) = concentric_context {
                    self.concentric_parents.push(context);
                }
                if let Some(clip) = forced_clip {
                    if let Some(shape) = card_clip_shape.as_ref() {
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, shape);
                    } else {
                        let clip_rect = Rect::new(
                            f64::from(clip.x),
                            f64::from(clip.y),
                            f64::from(clip.x + clip.width),
                            f64::from(clip.y + clip.height),
                        );
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    }
                    self.active_clips.push(clip);
                    let result = self.paint_transformable_children(
                        scene,
                        transformable_affine,
                        layout,
                        node,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    );
                    self.active_clips.pop();
                    scene.pop_layer();
                    if concentric_context.is_some() {
                        self.concentric_parents.pop();
                    }
                    result?;
                } else {
                    self.paint_transformable_children(
                        scene,
                        transformable_affine,
                        layout,
                        node,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    )?;
                    if concentric_context.is_some() {
                        self.concentric_parents.pop();
                    }
                }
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
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
#[path = "tooltip_marker_tests.rs"]
mod tooltip_marker_tests;
