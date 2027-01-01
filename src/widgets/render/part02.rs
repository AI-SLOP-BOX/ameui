use super::*;

/// Epoch for the Skeleton shimmer sweep (REQ-477).
static SKELETON_SHIMMER_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// REQ-477: maps an animation instant to a shimmer phase in the same cycle the
/// Skeleton paint uses; exported for headless verification (0..=1).
pub(crate) fn skeleton_shimmer_phase(elapsed_ms: f32, duration_ms: f32) -> f32 {
    if !elapsed_ms.is_finite() || !duration_ms.is_finite() || duration_ms <= 0.0 {
        return 0.0;
    }
    (elapsed_ms % duration_ms) / duration_ms
}

pub(crate) struct PaintNodeRequest<'a> {
    pub scene: &'a mut Scene,
    pub layout: &'a LayoutTree,
    pub node: &'a ViewNode,
    pub cached_bounds: Option<crate::layout::LayoutBox>,
    pub states: &'a mut ViewStateStore,
    pub theme: &'a Theme,
    pub assets: &'a AssetStore,
    pub state_context: &'a StateContext,
    pub parent_x: f32,
    pub parent_y: f32,
    pub canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    /// Recomputes paint-only baseline shifts once Taffy has produced final
    /// layout boxes. This keeps `AlignedStack(align_items: baseline)` stable
    /// on first paint, width/height resizes, and retained layout reuse.
    pub(crate) fn refresh_baseline_offsets(&mut self, layout: &LayoutTree, root: &ViewNode) {
        self.baseline_offsets.clear();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if matches!(
                &node.kind,
                ViewKind::AlignedStack {
                    axis: StackAxis::Horizontal,
                    align_items: crate::view::CrossAlignment::Baseline,
                    ..
                }
            ) {
                let mut metrics = Vec::new();
                let mut children = Vec::new();
                for child in &node.children {
                    let Some((font_size, line_height)) =
                        crate::widgets::baseline::text_layout_metrics(&child.kind)
                    else {
                        continue;
                    };
                    let layout_height = self
                        .layout_nodes
                        .get(&child.id)
                        .and_then(|id| layout.layout(*id).ok())
                        .map_or(0.0, |bounds| bounds.size.height);
                    metrics.push((font_size, line_height, layout_height));
                    children.push(child);
                }
                let offsets =
                    crate::widgets::baseline::baseline_paint_offsets_with_heights(&metrics);
                for (child, offset) in children.into_iter().zip(offsets) {
                    if offset != 0.0 {
                        self.baseline_offsets.insert(child.id, offset);
                    }
                }
            }
            stack.extend(node.children.iter());
        }
    }

    pub(crate) fn paint_node_uncached(
        &mut self,
        mut req: PaintNodeRequest<'_>,
    ) -> Result<(), String> {
        req.cached_bounds = None;
        self.paint_node_uncached_with_bounds(req)
    }

    pub(crate) fn paint_node_uncached_with_bounds(
        &mut self,
        req: PaintNodeRequest<'_>,
    ) -> Result<(), String> {
        let prev_retained_node = self.current_paint_retained_node;
        self.current_paint_retained_node = self.retained_tree.node_for_view(req.node.id);
        let result = self.paint_node_uncached_with_bounds_inner(req);
        self.current_paint_retained_node = prev_retained_node;
        result
    }

    fn paint_node_uncached_with_bounds_inner(
        &mut self,
        req: PaintNodeRequest<'_>,
    ) -> Result<(), String> {
        let PaintNodeRequest {
            scene,
            layout,
            node,
            cached_bounds,
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas,
        } = req;
        let bounds = match cached_bounds {
            Some(bounds) => bounds,
            None => {
                let layout_node = *self
                    .layout_nodes
                    .get(&node.id)
                    .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
                layout.layout(layout_node)?
            }
        };
        // Taffy reports each node's location relative to its parent. Convert
        // once here so paint coordinates and pointer hit regions share the
        // same viewport-space origin.
        let x = parent_x + bounds.location.x;
        // REQ-442: baseline-aligned rows lift smaller text leaves onto the
        // largest run's glyph baseline. The shift is paint-only (layout slots
        // stay where Taffy put them) so hit bounds and recorders follow it.
        let baseline_shift = if self.baseline_offsets.is_empty() {
            0.0
        } else {
            self.baseline_offsets.get(&node.id).copied().unwrap_or(0.0)
        };
        let reflow_shift = self.text_reflow_shift(node);
        let y = parent_y + bounds.location.y + baseline_shift + reflow_shift;
        // Nodes with zero layout size paint nothing and register no hit/focus
        // targets (hidden KeepAlive / Responsive branches are mounted but hidden).
        // `ForEach` inside `Wrap` flattens its items directly into the parent's
        // Taffy children so it has zero own layout size while its items are laid out.
        if (bounds.size.width <= 0.0 || bounds.size.height <= 0.0)
            && !(matches!(node.kind, ViewKind::ForEach) && !node.children.is_empty())
        {
            return Ok(());
        }
        if let Some(rid) = self.current_paint_retained_node {
            self.retained_tree
                .set_node_bounds(rid, [x, y, bounds.size.width, bounds.size.height]);
        }
        self.record_inspector_node(node, &bounds, x, y);
        match &node.kind {
            ViewKind::Knob { .. } => {
                self.paint_knob(crate::widgets::knob_render::KnobPaintArgs {
                    scene,
                    node,
                    bounds,
                    x,
                    y,
                    states,
                    theme,
                })?;
            }
            ViewKind::PieMenu { .. } => {
                self.paint_pie_menu(scene, node, &bounds, x, y, theme)?;
            }
            ViewKind::Canvas { .. }
            | ViewKind::NativeSurface { .. }
            | ViewKind::Overlay { .. } => {
                self.paint_viewport_container(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::HorizontalScrollView { .. }
            | ViewKind::ScrollView { .. }
            | ViewKind::VirtualList { .. }
            | ViewKind::HorizontalVirtualList { .. } => {
                self.paint_scroll_or_virtual_list(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::Ledger { .. }
            | ViewKind::DeckSwitcher { .. }
            | ViewKind::SplitPane { .. }
            | ViewKind::Material { .. }
            | ViewKind::PointerLighting { .. }
            | ViewKind::BackdropBlur { .. }
            // Motion wrappers have real paint arms in viewport_containers/tail.rs
            // and tail2.rs. Routing them through `paint_stack_or_flow` would just
            // paint their children and silently drop the declared effect.
            | ViewKind::Tilt { .. }
            | ViewKind::Orbit { .. }
            | ViewKind::MotionBlur { .. }
            | ViewKind::PageCurl { .. }
            | ViewKind::Chain { .. }
            | ViewKind::Collision { .. }
            | ViewKind::Flocking { .. }
            | ViewKind::HeightReveal { .. }
            | ViewKind::Minimize { .. }
            | ViewKind::RollingNumber { .. }
            | ViewKind::ChartLine { .. }
            | ViewKind::ProgressMorph { .. }
            // Audit found these ten motion wrappers also have real paint arms
            // in viewport_containers/tail0.rs, tail.rs and tail2.rs, but were
            // still routed to paint_stack_or_flow => only children painted.
            | ViewKind::Shimmer { .. }
            | ViewKind::Liquid { .. }
            | ViewKind::Pendulum { .. }
            | ViewKind::PressScale { .. }
            | ViewKind::Feel { .. }
            | ViewKind::Ripple { .. }
            | ViewKind::DragInertia { .. }
            | ViewKind::BorderTracer { .. }
            | ViewKind::Reveal { .. }
            | ViewKind::Haze { .. }
            | ViewKind::Glow { .. }
            | ViewKind::Float { .. }
            | ViewKind::Radiate { .. }
            | ViewKind::Typewriter { .. } => {
                self.paint_viewport_container(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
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
            | ViewKind::KeepAlive { .. }
            | ViewKind::AnimatedVisibility
            | ViewKind::Static
            | ViewKind::Offset { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Spin { .. }
            | ViewKind::AutoHide
            | ViewKind::BottomSheetPanel { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::ZoomLod { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::SyncScroll { .. }
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::GestureSurface { .. } => {
                self.paint_stack_or_flow(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::Lottie { .. } | ViewKind::LevelMeter { .. } => {
                self.painted_effect_media_bounds.insert(
                    node.identity.clone(),
                    (
                        Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                        ),
                        self.active_clips.clone(),
                        self.paint_transform,
                    ),
                );
                self.paint_stack_or_flow(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::PaintEffect { spec } => {
                let effect_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                self.painted_effect_media_bounds.insert(
                    node.identity.clone(),
                    (
                        effect_rect,
                        self.active_clips.clone(),
                        self.paint_transform,
                    ),
                );
                self.paint_declarative_effect_background(
                    scene,
                    &node.identity,
                    spec,
                    effect_rect,
                );
                self.paint_stack_or_flow(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::AccessibleHitArea { .. }
            | ViewKind::Conditional { .. } => {
                self.paint_stack_or_flow(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::Markdown { .. }
            | ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::ProgressBar { .. } => {
                self.paint_text_or_progress(scene, node, &bounds, [x, y], states, theme)?;
            }
            ViewKind::DatePicker { .. }
            | ViewKind::Badge { .. }
            | ViewKind::Stepper { .. }
            | ViewKind::Pagination { .. }
            | ViewKind::Accordion { .. }
            | ViewKind::ColorPicker { .. } => {
                self.paint_interactive_indicators(indicators::IndicatorPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::Slider { .. }
            | ViewKind::GradientPicker { .. }
            | ViewKind::CurveEditor { .. }
            | ViewKind::FontPicker { .. } => {
                self.paint_pickers_and_sliders(scene, node, &bounds, x, y, theme)?;
            }
            ViewKind::Diff { rows, mode } => {
                self.paint_diff_node(scene, &bounds, [x, y], theme, rows, mode);
            }
            ViewKind::Timeline { .. } => {
                self.paint_timeline_node(timeline::TimelinePaintArgs {
                    scene,
                    node,
                    bounds,
                    x,
                    y,
                    states,
                    theme,
                });
            }
            ViewKind::Select { .. } | ViewKind::CommandPalette { .. } => {
                self.paint_select_or_palette(scene, node, &bounds, [x, y], states, theme)?;
            }
            ViewKind::Skeleton { radius, .. } => {
                self.active_time_animations.set(true);
                // REQ-477: tinted placeholder with a subtle animated shimmer
                // sweep (mirrors the .shimmer() modifier's diagonal band).
                let half = (bounds.size.width.min(bounds.size.height) * 0.5) as f64;
                let r = f64::from(*radius).min(half);
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    r,
                );
                let tint = Color::from_rgba8(148, 156, 168, 88);
                scene.fill(Fill::NonZero, Affine::IDENTITY, tint, None, &rect);
                const SKELETON_SHIMMER_MS: f32 = 1400.0;
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*SKELETON_SHIMMER_EPOCH.get_or_init(Instant::now))
                    .as_millis() as f32;
                let phase = skeleton_shimmer_phase(elapsed, SKELETON_SHIMMER_MS);
                let cx = x + bounds.size.width * (phase * 1.6 - 0.3);
                let band = bounds.size.width * 0.34;
                let gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(cx - band), f64::from(y)),
                    (f64::from(cx + band), f64::from(y + bounds.size.height)),
                )
                .with_stops([
                    (0.0, Color::from_rgba8(255, 255, 255, 0)),
                    (0.5, Color::from_rgba8(255, 255, 255, 90)),
                    (1.0, Color::from_rgba8(255, 255, 255, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &rect);
            }
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                self.paint_image_or_svg(images::ImagePaintArgs {
                    scene,
                    node,
                    x,
                    y,
                    bounds: &bounds,
                    assets,
                    state_context,
                    theme,
                })?;
            }
            ViewKind::Button { .. } => {
                self.paint_button(button::ButtonPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
            ViewKind::Checkbox { .. }
            | ViewKind::Switch { .. }
            | ViewKind::TextField { .. }
            | ViewKind::TextArea { .. } => {
                self.paint_input_controls(input_controls::InputControlPaintArgs {
                    scene,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                })?;
            }
            ViewKind::TableColumnTrack {
                width,
                index,
                header,
            } => {
                if *header
                    && !self.preserve_interaction_metadata
                    && let Some(layout_node) = self.layout_nodes.get(&node.id)
                    && let Ok(track) = layout.layout(*layout_node)
                {
                    // Only the fixed header slot registers a resize bound: the
                    // right edge of the track is the column's divider. Body
                    // rows keep ordinary selection-drag semantics.
                    let width = width
                        .map(|value| value as f32)
                        .filter(|value| value.is_finite() && *value > 0.0)
                        .unwrap_or_else(|| track.size.width.clamp(1.0, 32_768.0));
                    self.table_column_resize_bounds
                        .push(TableColumnResizeBounds {
                            id: node.id,
                            column: *index,
                            x,
                            y,
                            width,
                            height: track.size.height,
                            clips: self.active_clips.clone(),
                            paint_transform: self.paint_transform,
                        });
                }
                self.paint_stack_or_flow(ContainerPaintArgs {
                    scene,
                    layout,
                    node,
                    bounds: &bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod skeleton_shimmer_tests {
    use super::*;

    #[test]
    fn skeleton_shimmer_phase_advances_and_wraps() {
        assert!(skeleton_shimmer_phase(0.0, 1400.0).abs() < f32::EPSILON);
        assert!((skeleton_shimmer_phase(700.0, 1400.0) - 0.5).abs() < 0.001);
        assert!(
            skeleton_shimmer_phase(1400.0, 1400.0) < 0.001,
            "phase wraps"
        );
        assert_eq!(
            skeleton_shimmer_phase(100.0, 0.0),
            0.0,
            "degenerate duration"
        );
        assert_eq!(skeleton_shimmer_phase(f32::NAN, 1400.0), 0.0, "non-finite");
    }
}
