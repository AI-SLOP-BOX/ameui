//! Renderer-side integration for the iOS-style `DeckSwitcher` widget.
//!
//! Painting applies the pure layout/gesture state from [`crate::deck_switcher`]
//! as Vello transforms around each card, while pointer methods capture paging
//! and swipe-to-dismiss gestures for the host window loop.

use super::*;
use crate::deck_switcher::{DeckConfig, DeckRelease, DeckState};

#[derive(Clone)]
pub(crate) struct DeckSwitcherBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) config: DeckConfig,
    pub(crate) count: usize,
    pub(crate) dismiss_action: Option<String>,
    pub(crate) change_action: Option<String>,
    pub(crate) clips: Vec<ClipBounds>,
}

/// A completed deck gesture returned to the host loop.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeckSwitcherRelease {
    pub(crate) id: ViewId,
    pub(crate) moved: bool,
    pub(crate) dismiss_action: Option<String>,
    pub(crate) dismiss_index: Option<usize>,
    pub(crate) change_action: Option<String>,
    pub(crate) active_index: Option<usize>,
}

impl WidgetRenderer {
    pub(crate) fn paint_deck_switcher(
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
    ) -> Result<(), String> {
        let ViewKind::DeckSwitcher {
            config,
            header,
            dots,
            dismiss_action,
            change_action,
        } = &node.kind
        else {
            return Ok(());
        };
        let source_count = node.children.len();
        if source_count == 0 {
            return Ok(());
        }

        let previous_source = self.deck_source_counts.get(&node.identity).copied();
        let mut deck = self
            .deck_switcher_states
            .remove(&node.identity)
            .unwrap_or_else(|| DeckState::new(source_count, *config));
        deck.config = *config;
        if previous_source != Some(source_count) {
            deck.sync_count(source_count);
            self.deck_source_indices
                .insert(node.identity.clone(), (0..source_count).collect());
        }
        self.deck_source_counts
            .insert(node.identity.clone(), source_count);

        let now = self.animation_now();
        if let Some(last) = self.deck_animation_clock.get(&node.identity).copied() {
            let dt = now.saturating_duration_since(last).as_secs_f32();
            if dt > 0.0 {
                deck.advance(dt);
            }
        }
        self.deck_animation_clock.insert(node.identity.clone(), now);
        if deck.is_animating() {
            self.active_time_animations.set(true);
            self.followup_redraw_requested = true;
        }
        if let Some(removed) = deck.pending_removal.take()
            && let Some(indices) = self.deck_source_indices.get_mut(&node.identity)
            && removed < indices.len()
        {
            indices.remove(removed);
        }

        let source_indices = self
            .deck_source_indices
            .get(&node.identity)
            .cloned()
            .unwrap_or_else(|| (0..source_count).collect());
        let poses = deck.card_poses();
        let display_count = deck.count.min(poses.len()).min(source_indices.len());
        let previous_transform = self.paint_transform;
        let base_transform = previous_transform;

        if !self.preserve_interaction_metadata {
            self.deck_switcher_bounds.push(DeckSwitcherBounds {
                id: node.id,
                identity: node.identity.clone(),
                x,
                y,
                width: bounds.size.width,
                height: bounds.size.height,
                config: *config,
                count: deck.count,
                dismiss_action: dismiss_action.clone(),
                change_action: change_action.clone(),
                clips: self.active_clips.clone(),
            });
        }

        let cx = f64::from(x + bounds.size.width * 0.5);
        let cy = f64::from(y + bounds.size.height * 0.5);
        let mut order: Vec<usize> = (0..display_count).collect();
        order.sort_by_key(|&index| poses.get(index).map_or(0, |pose| pose.z_index));

        for index in order {
            let Some(pose) = poses.get(index).copied() else {
                continue;
            };
            let Some(&source_index) = source_indices.get(index) else {
                continue;
            };
            let Some(child) = node.children.get(source_index) else {
                continue;
            };
            let scale = f64::from(pose.scale.max(0.01));
            let affine = base_transform
                * Affine::translate((cx + f64::from(pose.x), cy + f64::from(pose.y)))
                * Affine::scale(scale)
                * Affine::translate((-cx, -cy));
            let mut child_scene = Scene::new();
            self.paint_transform = previous_transform * affine;
            let result = self.paint_node(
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
            );
            self.paint_transform = previous_transform;
            result?;
            scene.append(&child_scene, Some(affine));
            if pose.dim > 0.0 {
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    24.0,
                );
                scene.fill(
                    Fill::NonZero,
                    affine,
                    Color::from_rgba8(0, 0, 0, (pose.dim.clamp(0.0, 1.0) * 255.0) as u8),
                    None,
                    &rect,
                );
            }
            if *header {
                let title = child
                    .accessibility
                    .as_ref()
                    .and_then(|accessibility| accessibility.name.as_deref())
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Card {}", source_index + 1));
                self.paint_deck_card_header(
                    scene,
                    &title,
                    (x, y, bounds.size.width, bounds.size.height),
                    (pose.x, pose.y, pose.scale),
                    affine,
                    theme,
                );
            }
        }

        if *dots && display_count > 1 {
            let spacing = 14.0;
            let dot_y = y + bounds.size.height - 12.0;
            let center_x = x + bounds.size.width * 0.5;
            let active_dot = deck.active.min(display_count - 1);
            for (index, offset) in crate::deck_switcher::deck_dot_positions(display_count, spacing)
                .into_iter()
                .enumerate()
            {
                let active = index == active_dot;
                let radius = if active { 4.0 } else { 3.0 };
                let color = if active {
                    theme.accent
                } else {
                    Color::from_rgba8(120, 126, 140, 150)
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    color,
                    None,
                    &vello::kurbo::Circle::new(
                        (f64::from(center_x + offset), f64::from(dot_y)),
                        f64::from(radius),
                    ),
                );
            }
        }

        self.deck_switcher_states
            .insert(node.identity.clone(), deck);
        Ok(())
    }

    fn paint_deck_card_header(
        &mut self,
        scene: &mut Scene,
        title: &str,
        card: (f32, f32, f32, f32),
        pose: (f32, f32, f32),
        affine: Affine,
        theme: &Theme,
    ) {
        let (card_x, card_y, card_w, _) = card;
        let (_, _, pose_scale) = pose;
        let top_left = affine * vello::kurbo::Point::new(f64::from(card_x), f64::from(card_y));
        let width = (card_w * pose_scale).max(80.0);
        let hx = top_left.x;
        let hy = top_left.y - 26.0;
        let (text_w, _) = self.measure_text(title, 11.0);
        let pill_w = (f64::from(text_w) + 34.0)
            .min(f64::from(width) - 12.0)
            .max(56.0);
        let rect = RoundedRect::new(hx, hy, hx + pill_w, hy + 24.0, 12.0);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(18, 21, 28, 205),
            None,
            &rect,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.accent,
            None,
            &vello::kurbo::Circle::new((hx + 11.0, hy + 12.0), 4.0),
        );
        self.draw_text_with_scroll(
            scene,
            title,
            hx as f32 + 21.0,
            hy as f32 + 5.0,
            (pill_w - 26.0).max(20.0) as f32,
            16.0,
            11.0,
            Color::from_rgb8(244, 247, 252),
            Wrap::None,
            Scroll::default(),
        );
    }

    fn deck_bounds_at(&self, x: f64, y: f64) -> Option<DeckSwitcherBounds> {
        self.deck_switcher_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && x <= f64::from(bounds.x + bounds.width)
                    && y >= f64::from(bounds.y)
                    && y <= f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| {
                        x >= f64::from(clip.x)
                            && x <= f64::from(clip.x + clip.width)
                            && y >= f64::from(clip.y)
                            && y <= f64::from(clip.y + clip.height)
                    })
            })
            .cloned()
    }

    /// Captures a press inside a painted deck. The axis is decided on the
    /// first pointer move using the deck's rubber-band/axis-lock configuration.
    pub(crate) fn begin_deck_switcher_drag(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let bounds = self.deck_bounds_at(x, y)?;
        let mut deck = self
            .deck_switcher_states
            .remove(&bounds.identity)
            .unwrap_or_else(|| DeckState::new(bounds.count, bounds.config));
        deck.config = bounds.config;
        deck.sync_count(bounds.count);
        deck.begin_drag(x as f32, y as f32);
        self.deck_switcher_states
            .insert(bounds.identity.clone(), deck);
        self.active_deck_drag = Some(bounds.identity);
        self.deck_pointer_samples.clear();
        self.deck_pointer_samples.push((Instant::now(), x, y));
        Some(bounds.id)
    }

    /// Updates the active deck drag. Returns `true` once the gesture has
    /// locked to an axis and repainting is required.
    pub(crate) fn update_deck_switcher_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(identity) = self.active_deck_drag.clone() else {
            return false;
        };
        let Some(deck) = self.deck_switcher_states.get_mut(&identity) else {
            return false;
        };
        deck.update_drag(x as f32, y as f32);
        let locked = deck.drag.as_ref().and_then(|drag| drag.axis).is_some();
        self.deck_pointer_samples.push((Instant::now(), x, y));
        if self.deck_pointer_samples.len() > 16 {
            self.deck_pointer_samples.remove(0);
        }
        if locked {
            self.invalidate_paint_cache();
        }
        locked
    }

    /// Ends the active deck drag, commits a page/dismiss release, and returns
    /// the app-facing action payload when one was declared.
    pub(crate) fn end_deck_switcher_drag(&mut self, x: f64, y: f64) -> Option<DeckSwitcherRelease> {
        let identity = self.active_deck_drag.take()?;
        let bounds = self
            .deck_switcher_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.identity == identity)
            .cloned();
        let (velocity_x, velocity_y) = self.deck_release_velocity(x, y);
        let mut deck = self.deck_switcher_states.remove(&identity)?;
        let axis_locked = deck.drag.as_ref().and_then(|drag| drag.axis).is_some();
        let release = deck.end_drag(velocity_x, velocity_y);
        if axis_locked {
            self.invalidate_paint_cache();
        }
        let active_index =
            matches!(release, DeckRelease::Page(_) | DeckRelease::Snap(_)).then_some(deck.active);
        let dismiss_index = match release {
            DeckRelease::Dismiss(index) => Some(index),
            _ => None,
        };
        self.deck_switcher_states.insert(identity, deck);
        let (dismiss_action, change_action, id) = bounds
            .map(|bounds| (bounds.dismiss_action, bounds.change_action, bounds.id))
            .unwrap_or((None, None, ViewId(0)));
        Some(DeckSwitcherRelease {
            id,
            moved: axis_locked,
            dismiss_action: dismiss_index.and(dismiss_action),
            dismiss_index,
            change_action: active_index.and(change_action),
            active_index,
        })
    }

    fn deck_release_velocity(&self, x: f64, y: f64) -> (f32, f32) {
        let Some((start, sx, sy)) = self.deck_pointer_samples.first().copied() else {
            return (0.0, 0.0);
        };
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(start).as_secs_f64();
        if elapsed < 0.001 {
            return (0.0, 0.0);
        }
        let vx = ((x - sx) / elapsed) as f32;
        let vy = ((y - sy) / elapsed) as f32;
        (
            if vx.is_finite() { vx } else { 0.0 },
            if vy.is_finite() { vy } else { 0.0 },
        )
    }

    /// Cancels a pointer gesture without committing a page or dismissal.
    pub(crate) fn cancel_deck_switcher_drag(&mut self) {
        let Some(identity) = self.active_deck_drag.take() else {
            return;
        };
        if let Some(deck) = self.deck_switcher_states.get_mut(&identity) {
            deck.cancel_drag();
        }
        self.deck_pointer_samples.clear();
        self.invalidate_paint_cache();
    }

    pub(crate) fn deck_switcher_bounds(&self) -> &[DeckSwitcherBounds] {
        &self.deck_switcher_bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Viewport;
    use crate::deck_switcher::DeckConfig;
    use crate::theme::Theme;
    use crate::view::View;
    use crate::widgets::WidgetRenderer;

    fn deck_tree() -> crate::view::ViewTree {
        View::deck_switcher(
            DeckConfig {
                card_width: 220.0,
                card_height: 300.0,
                stack_offset: 40.0,
                axis_lock_threshold: 8.0,
                dismiss_distance: 100.0,
                dismiss_velocity: 900.0,
                ..DeckConfig::default()
            },
            [View::Text("Home".to_owned()), View::Text("Docs".to_owned())],
        )
        .deck_header(true)
        .deck_dots(true)
        .deck_dismiss_action("close_tab")
        .deck_change_action("page_changed")
        .build()
        .expect("deck builds")
        .tree
    }

    fn drawn_renderer() -> (
        WidgetRenderer,
        crate::state::ViewStateStore,
        crate::view::ViewTree,
    ) {
        let tree = deck_tree();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 360,
                    height: 480,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws deck");
        (renderer, states, tree)
    }

    #[test]
    fn deck_paint_registers_bounds_and_horizontal_drag_changes_page() {
        let (mut renderer, mut states, tree) = drawn_renderer();
        let bounds = renderer
            .deck_switcher_bounds()
            .first()
            .cloned()
            .expect("deck bounds registered");
        let start_x = f64::from(bounds.x + bounds.width * 0.5);
        let start_y = f64::from(bounds.y + bounds.height * 0.5);
        assert!(
            renderer
                .begin_deck_switcher_drag(start_x, start_y)
                .is_some()
        );
        assert!(renderer.update_deck_switcher_drag(start_x - 260.0, start_y));
        let release = renderer
            .end_deck_switcher_drag(start_x - 260.0, start_y)
            .expect("release");
        assert!(release.moved);
        assert_eq!(release.active_index, Some(1));
        assert_eq!(release.change_action.as_deref(), Some("page_changed"));
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 360,
                    height: 480,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws page two");
    }

    #[test]
    fn deck_vertical_swipe_reports_dismiss_action() {
        let (mut renderer, _states, _tree) = drawn_renderer();
        let bounds = renderer.deck_switcher_bounds()[0].clone();
        let start_x = f64::from(bounds.x + bounds.width * 0.5);
        let start_y = f64::from(bounds.y + bounds.height * 0.5);
        renderer.begin_deck_switcher_drag(start_x, start_y);
        renderer.update_deck_switcher_drag(start_x, start_y - 140.0);
        let release = renderer
            .end_deck_switcher_drag(start_x, start_y - 140.0)
            .expect("release");
        assert_eq!(release.dismiss_index, Some(0));
        assert_eq!(release.dismiss_action.as_deref(), Some("close_tab"));
    }
}

#[cfg(test)]
mod native_surface_tests {
    use super::*;
    use crate::app::Viewport;
    use crate::state::StateContext;
    use crate::theme::Theme;
    use crate::view::View;

    #[test]
    fn native_surface_publishes_layout_bounds() {
        let tree = View::native_surface("webview")
            .build()
            .expect("builds")
            .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 360,
                    height: 640,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws");
        let surfaces = renderer.native_surface_bounds();
        assert_eq!(surfaces.len(), 1);
        assert_eq!(surfaces[0].0, "webview");
        assert!(surfaces[0].1.width > 0.0 && surfaces[0].1.height > 0.0);
    }
}
