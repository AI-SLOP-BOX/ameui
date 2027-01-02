//! Paint arms for `ViewKind::Feel` wrappers (#3172, #3179, #3180, #3177,
//! #3184, #3182) and their overlay/guide drawing.

use super::*;
use crate::feel_modifiers::{DrivenProperty, FeelModifier};
use crate::scroll_driven::{DrivenValue, ScrollProgress};
use crate::widgets::stagger::{eased_progress, phase_progress, stagger_start};

impl WidgetRenderer {
    pub(super) fn paint_feel_children(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        x: f32,
        y: f32,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        for child in &node.children {
            self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_feel(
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
        spec: &FeelModifier,
    ) -> Result<bool, String> {
        match spec {
            FeelModifier::SnapToChildren {
                threshold,
                alignment,
            } => {
                self.pending_scroll_snap.push((*threshold, *alignment));
                let result = self.paint_feel_children(
                    scene,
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
                self.pending_scroll_snap.pop();
                result?;
            }
            FeelModifier::ScrollFling {
                decay_seconds,
                max_velocity,
            } => {
                self.pending_scroll_fling
                    .push((*decay_seconds, *max_velocity));
                let result = self.paint_feel_children(
                    scene,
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
                self.pending_scroll_fling.pop();
                result?;
            }
            FeelModifier::SnapToOthers { threshold } => {
                self.magnetic_snap_threshold = Some(*threshold);
                self.paint_feel_children(
                    scene,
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
            }
            FeelModifier::Marquee { enabled } => {
                self.marquee_enabled = *enabled;
                self.paint_feel_children(
                    scene,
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
            }
            FeelModifier::Nudge {
                step,
                fine_step,
                shift_multiplier,
            } => {
                self.nudge_specs.insert(
                    node.identity.clone(),
                    crate::nudge::NudgeSpec::new(*step, *fine_step, *shift_multiplier),
                );
                self.paint_feel_children(
                    scene,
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
            }
            FeelModifier::CaretMotionDuration { duration_ms } => {
                self.caret_motion_duration_stack.push(*duration_ms);
                let result = self.paint_feel_children(
                    scene,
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
                self.caret_motion_duration_stack.pop();
                result?;
            }
            FeelModifier::Stagger {
                interval_ms,
                duration_ms,
                easing,
                rise_px,
            } => {
                let now = self.animation_now();
                let started = *self
                    .feel_stagger_started
                    .entry(node.identity.clone())
                    .or_insert(now);
                let elapsed_ms = now.saturating_duration_since(started).as_millis() as u64;
                let mut container = node;
                while container.children.len() == 1 {
                    let child = &container.children[0];
                    if child.children.is_empty()
                        || !matches!(
                            child.kind,
                            crate::view::ViewKind::VStack
                                | crate::view::ViewKind::HStack
                                | crate::view::ViewKind::Stack { .. }
                                | crate::view::ViewKind::AlignedStack { .. }
                                | crate::view::ViewKind::Wrap { .. }
                                | crate::view::ViewKind::ZStack
                                | crate::view::ViewKind::Grid { .. }
                                | crate::view::ViewKind::Frame { .. }
                                | crate::view::ViewKind::RelativeFrame { .. }
                                | crate::view::ViewKind::Center
                                | crate::view::ViewKind::Padding { .. }
                        )
                    {
                        break;
                    }
                    container = child;
                }
                let targets: &[crate::view::ViewNode] = &container.children;
                let mut progress_values = Vec::with_capacity(targets.len());
                for (index, child) in targets.iter().enumerate() {
                    let start = stagger_start(index, *interval_ms, 0);
                    let phase = if self.reduced_motion {
                        1.0
                    } else {
                        phase_progress(elapsed_ms, start, *duration_ms)
                    };
                    let eased = eased_progress(phase, easing.as_str());
                    progress_values.push(eased);
                    if eased < 1.0 {
                        self.active_time_animations.set(true);
                    }
                    if eased <= 0.0 {
                        continue;
                    }
                    let rise = ((1.0 - eased) * *rise_px).max(0.0);
                    let rise_transform = Affine::translate((0.0, f64::from(rise)));
                    let previous_transform = self.paint_transform;
                    self.paint_transform = previous_transform * rise_transform;
                    let painted = (|| -> Result<(), String> {
                        let mut child_scene = Scene::new();
                        if eased < 1.0 {
                            let clip = Rect::new(
                                f64::from(x - 64.0),
                                f64::from(y - 64.0),
                                f64::from(x + bounds.size.width + 64.0),
                                f64::from(y + bounds.size.height + 64.0),
                            );
                            scene.push_layer(
                                Fill::NonZero,
                                vello::peniko::BlendMode::default(),
                                eased,
                                Affine::IDENTITY,
                                &clip,
                            );
                            self.paint_node(
                                &mut child_scene,
                                layout,
                                child,
                                states,
                                theme,
                                assets,
                                state_context,
                                x,
                                y,
                                canvas,
                            )?;
                            scene.append(&child_scene, Some(rise_transform));
                            scene.pop_layer();
                        } else {
                            self.paint_node(
                                &mut child_scene,
                                layout,
                                child,
                                states,
                                theme,
                                assets,
                                state_context,
                                x,
                                y,
                                canvas,
                            )?;
                            scene.append(&child_scene, Some(rise_transform));
                        }
                        Ok(())
                    })();
                    self.paint_transform = previous_transform;
                    painted?;
                }
                self.last_stagger_progress = progress_values;
            }
            FeelModifier::TextStagger {
                interval_ms,
                duration_ms,
                slide_px,
            } => {
                let now = self.animation_now();
                let started = *self
                    .feel_text_stagger_started
                    .entry(node.identity.clone())
                    .or_insert(now);
                let elapsed_ms = now.saturating_duration_since(started).as_millis() as u64;
                let previous = self.active_text_stagger.replace(crate::widgets::feel::TextStaggerRun {
                    elapsed_ms: if self.reduced_motion {
                        u64::MAX
                    } else {
                        elapsed_ms
                    },
                    interval_ms: *interval_ms,
                    duration_ms: *duration_ms,
                    slide_px: *slide_px,
                    reduced_motion: self.reduced_motion,
                });
                let result = self.paint_feel_children(
                    scene,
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
                self.active_text_stagger = previous;
                result?;
            }
            FeelModifier::ScrollDriven {
                start,
                end,
                property,
                from,
                to,
            } => {
                let offset = self
                    .active_scroll_paths
                    .last()
                    .cloned()
                    .and_then(|identity| {
                        states
                            .state_for::<ScrollMotion>(&identity, ScrollMotion::default())
                            .ok()
                            .map(|state| state.get().offset)
                    })
                    .unwrap_or(0.0);
                let progress = if self.reduced_motion {
                    0.0
                } else {
                    ScrollProgress::new(*start, *end).at(offset)
                };
                let value = DrivenValue::new(*from, *to).value_at(progress);
                self.driven_scroll_values
                    .insert(node.identity.clone(), value);
                if !value.is_finite() {
                    self.paint_feel_children(
                        scene,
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
                } else {
                    match property {
                        DrivenProperty::Opacity => {
                            let alpha = value.clamp(0.0, 1.0);
                            if alpha <= 0.0 {
                                let mut detached = Scene::new();
                                self.paint_feel_children(
                                    &mut detached,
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
                            } else {
                                let clip = Rect::new(
                                    f64::from(x),
                                    f64::from(y),
                                    f64::from(x + bounds.size.width),
                                    f64::from(y + bounds.size.height),
                                );
                                scene.push_layer(
                                    Fill::NonZero,
                                    vello::peniko::BlendMode::default(),
                                    alpha,
                                    Affine::IDENTITY,
                                    &clip,
                                );
                                let result = self.paint_feel_children(
                                    scene,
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
                                scene.pop_layer();
                                result?;
                            }
                        }
                        DrivenProperty::TranslateX | DrivenProperty::TranslateY => {
                            let tx = if matches!(property, DrivenProperty::TranslateX) {
                                f64::from(value)
                            } else {
                                0.0
                            };
                            let ty = if matches!(property, DrivenProperty::TranslateY) {
                                f64::from(value)
                            } else {
                                0.0
                            };
                            let transform = Affine::translate((tx, ty));
                            let mut child_scene = Scene::new();
                            self.paint_feel_children(
                                &mut child_scene,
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
                            scene.append(&child_scene, Some(transform));
                        }
                        DrivenProperty::Scale => {
                            let scale = f64::from(value.clamp(0.01, 100.0));
                            let cx = f64::from(x + bounds.size.width * 0.5);
                            let cy = f64::from(y + bounds.size.height * 0.5);
                            let transform = Affine::translate((cx, cy))
                                * Affine::scale(scale)
                                * Affine::translate((-cx, -cy));
                            let mut child_scene = Scene::new();
                            self.paint_feel_children(
                                &mut child_scene,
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
                            scene.append(&child_scene, Some(transform));
                        }
                    }
                }
            }
        }
        Ok(true)
    }

    /// Paints magnetic alignment guides and the active marquee rubber band on
    /// top of the widget scene.
    pub(crate) fn paint_feel_overlays(&mut self, scene: &mut Scene, theme: &Theme) {
        let guide_color = Color::from_rgba8(64, 132, 255, 220);
        for &(x1, y1, x2, y2) in &self.active_snap_guides {
            if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
                continue;
            }
            let line = vello::kurbo::Line::new(
                (f64::from(x1), f64::from(y1)),
                (f64::from(x2), f64::from(y2)),
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                &guide_color,
                None,
                &line,
            );
        }
        if let Some(((ax, ay), (bx, by))) = self.marquee_drag
            && ax.is_finite()
            && ay.is_finite()
            && bx.is_finite()
            && by.is_finite()
        {
            let rect =
                crate::widgets::marquee::normalize_rect(ax as f32, ay as f32, bx as f32, by as f32);
            let x = f64::from(rect[0]);
            let y = f64::from(rect[1]);
            let w = f64::from(rect[2]);
            let h = f64::from(rect[3]);
            let shape = vello::kurbo::Rect::new(x, y, x + w, y + h);
            let accent = theme.accent.to_rgba8();
            let fill = Color::from_rgba8(accent.r, accent.g, accent.b, 48);
            scene.fill(Fill::NonZero, Affine::IDENTITY, &fill, None, &shape);
            let stroke = Color::from_rgba8(accent.r, accent.g, accent.b, 220);
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                &stroke,
                None,
                &shape,
            );
        }
    }
}
