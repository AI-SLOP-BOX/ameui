use super::*;

#[path = "stacks/card.rs"]
mod card;
#[path = "stacks/metadata.rs"]
mod metadata;

/// REQ-default squircle: a plain `View::Card` gets a subtle G2-continuous
/// corner by default. `CardStyled.corner_smoothing` still wins, including an
/// explicit `0.0` that restores the circular control path.
const DEFAULT_CARD_CORNER_SMOOTHING: f32 = 0.35;

impl WidgetRenderer {
    pub(super) fn paint_stack_or_flow(
        &mut self,
        args: ContainerPaintArgs<'_>,
    ) -> Result<bool, String> {
        let ContainerPaintArgs {
            scene,
            layout,
            node,
            bounds,
            x,
            y,
            states,
            theme,
            assets,
            state_context,
            canvas,
        } = args;
        // SyncScroll is a layout/paint pass-through, but its named viewports
        // must be resolved to structural identities before any scroll event
        // arrives. Register the group here, alongside the scroll bounds that
        // are rebuilt in this same frame.
        if !self.preserve_interaction_metadata
            && let ViewKind::SyncScroll {
                views,
                proportional,
            } = &node.kind
        {
            self.register_sync_group(views, *proportional, node);
        }
        let x = x
            + match self.sample_property_transition(
                &node.identity,
                crate::design_tokens::TransitionProperty::PositionX,
            ) {
                Some(crate::design_tokens::PropertyValue::Number(offset)) => offset,
                _ => 0.0,
            };
        let y = y
            + match self.sample_property_transition(
                &node.identity,
                crate::design_tokens::TransitionProperty::PositionY,
            ) {
                Some(crate::design_tokens::PropertyValue::Number(offset)) => offset,
                _ => 0.0,
            };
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
            | ViewKind::Spin { .. }
            | ViewKind::AutoHide
            | ViewKind::BottomSheetPanel { .. }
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
                    self.register_stack_or_flow_metadata(scene, node, bounds, x, y, theme);
                }
                // A `.transformable(...)` marker paints its declared corners
                // and persists the clamped state under its identity. A drag
                // produces a non-identity affine for the wrapped child only;
                // unmarked trees skip this branch entirely.
                let mut transformable_affine = None;
                if (node
                    .modifiers
                    .as_deref()
                    .is_some_and(|m| m.transformable.is_some())
                    || matches!(&node.kind, ViewKind::Cursor { .. }))
                    && let Some((spec, seed)) = crate::dsl_runtime_parity::transformable_marker(
                        node,
                        [x, y, bounds.size.width, bounds.size.height],
                    )
                {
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
                let (concentric_context, card_clip_shape) =
                    if matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. }) {
                        self.paint_card_surface(scene, node, bounds, x, y, theme)
                    } else {
                        (None, None)
                    };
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
                        paint_transform: self.paint_transform,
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
                        crate::widgets::transform_drag::TransformableChildrenArgs {
                            scene,
                            transform: transformable_affine,
                            layout,
                            node,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        },
                    );
                    self.active_clips.pop();
                    scene.pop_layer();
                    if concentric_context.is_some() {
                        self.concentric_parents.pop();
                    }
                    result?;
                } else {
                    self.paint_transformable_children(
                        crate::widgets::transform_drag::TransformableChildrenArgs {
                            scene,
                            transform: transformable_affine,
                            layout,
                            node,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        },
                    )?;
                    if concentric_context.is_some() {
                        self.concentric_parents.pop();
                    }
                }
                if matches!(
                    &node.kind,
                    ViewKind::Tooltip { .. }
                        | ViewKind::DragSource { .. }
                        | ViewKind::DropTarget { .. }
                ) {
                    self.paint_stack_overlays(scene, node, bounds, x, y, theme);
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
