//! Renderer integration for the spring bottom sheet panel.

use super::*;
use crate::bottom_sheet::BottomSheetState;

#[derive(Clone)]
pub(crate) struct BottomSheetPanelBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) dismiss_action: Option<String>,
    pub(crate) clips: Vec<ClipBounds>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BottomSheetRelease {
    pub(crate) id: ViewId,
    pub(crate) dismiss_action: Option<String>,
    pub(crate) dismissed: bool,
}

impl WidgetRenderer {
    pub(crate) fn bottom_sheet_offset(&mut self, node: &ViewNode, panel_height: f32) -> f32 {
        let now = self.animation_now();
        let mut state = self
            .bottom_sheet_states
            .remove(&node.identity)
            .unwrap_or_else(|| {
                let mut state = BottomSheetState::new(Default::default());
                state.progress = 0.0;
                state.velocity = 0.0;
                state
            });
        if let Some(last) = self.bottom_sheet_ticks.get(&node.identity).copied() {
            let dt = now.saturating_duration_since(last).as_secs_f32();
            state.advance(dt);
        } else {
            state.advance(0.016);
        }
        self.bottom_sheet_ticks.insert(node.identity.clone(), now);
        if state.is_animating() {
            self.active_time_animations.set(true);
            self.followup_redraw_requested = true;
        }
        let offset = state.offset_y(panel_height);
        self.bottom_sheet_states
            .insert(node.identity.clone(), state);
        offset
    }

    fn bottom_sheet_bounds_at(&self, x: f64, y: f64) -> Option<BottomSheetPanelBounds> {
        self.bottom_sheet_bounds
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

    pub(crate) fn begin_bottom_sheet_drag(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let bounds = self.bottom_sheet_bounds_at(x, y)?;
        let state = self
            .bottom_sheet_states
            .entry(bounds.identity.clone())
            .or_insert_with(|| {
                let mut state = BottomSheetState::new(Default::default());
                state.progress = 1.0;
                state
            });
        state.begin_drag();
        self.active_bottom_sheet = Some((bounds.identity, x, y));
        self.bottom_sheet_pointer_samples.clear();
        self.bottom_sheet_pointer_samples
            .push((Instant::now(), x, y));
        Some(bounds.id)
    }

    pub(crate) fn update_bottom_sheet_drag(&mut self, x: f64, y: f64) -> bool {
        let Some((identity, _, start_y)) = self.active_bottom_sheet.clone() else {
            return false;
        };
        let dy = (y - start_y) as f32;
        if let Some(state) = self.bottom_sheet_states.get_mut(&identity) {
            state.update_drag(dy);
        }
        self.bottom_sheet_pointer_samples
            .push((Instant::now(), x, y));
        if self.bottom_sheet_pointer_samples.len() > 16 {
            self.bottom_sheet_pointer_samples.remove(0);
        }
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn end_bottom_sheet_drag(&mut self, x: f64, y: f64) -> Option<BottomSheetRelease> {
        let (identity, _, _) = self.active_bottom_sheet.take()?;
        let bounds = self
            .bottom_sheet_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.identity == identity)
            .cloned();
        let velocity = self.bottom_sheet_release_velocity(x, y);
        let Some(state) = self.bottom_sheet_states.get_mut(&identity) else {
            return None;
        };
        let dismissed = state.end_drag(velocity);
        self.invalidate_paint_cache();
        let (id, dismiss_action) = bounds
            .map(|bounds| (bounds.id, bounds.dismiss_action))
            .unwrap_or((ViewId(0), None));
        Some(BottomSheetRelease {
            id,
            dismiss_action,
            dismissed,
        })
    }

    fn bottom_sheet_release_velocity(&self, x: f64, y: f64) -> f32 {
        let Some((start, sx, sy)) = self.bottom_sheet_pointer_samples.first().copied() else {
            return 0.0;
        };
        let elapsed = Instant::now()
            .saturating_duration_since(start)
            .as_secs_f64();
        if elapsed < 0.001 {
            return 0.0;
        }
        let _ = x;
        let _ = sx;
        let vy = ((y - sy) / elapsed) as f32;
        if vy.is_finite() { vy } else { 0.0 }
    }

    pub(crate) fn bottom_sheet_bounds(&self) -> &[BottomSheetPanelBounds] {
        &self.bottom_sheet_bounds
    }

    pub(crate) fn cancel_bottom_sheet_drag(&mut self) {
        let Some((identity, _, _)) = self.active_bottom_sheet.take() else {
            return;
        };
        if let Some(state) = self.bottom_sheet_states.get_mut(&identity) {
            state.dragging = false;
            state.drag = 0.0;
        }
        self.invalidate_paint_cache();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Viewport;
    use crate::state::StateContext;
    use crate::theme::Theme;
    use crate::view::View;

    #[test]
    fn bottom_sheet_swipe_down_reports_dismissal() {
        let tree = View::BottomSheetPanel {
            dismiss_action: Some("close_sheet".to_owned()),
            child: Box::new(View::Text("Sheet".to_owned())),
        }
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
            .expect("draws sheet");
        let bounds = renderer
            .bottom_sheet_bounds
            .first()
            .cloned()
            .expect("sheet bounds recorded");
        let x = f64::from(bounds.x + bounds.width * 0.5);
        let y = f64::from(bounds.y + bounds.height * 0.5);
        assert!(renderer.begin_bottom_sheet_drag(x, y).is_some());
        assert!(renderer.update_bottom_sheet_drag(x, y + 140.0));
        let release = renderer
            .end_bottom_sheet_drag(x, y + 140.0)
            .expect("release");
        assert!(release.dismissed);
        assert_eq!(release.dismiss_action.as_deref(), Some("close_sheet"));
    }

    #[test]
    fn remounted_sheet_after_dismissal_opens_fresh() {
        let sheet = |mounted: bool| {
            View::If {
                condition: mounted,
                then_view: Box::new(View::BottomSheetPanel {
                    dismiss_action: Some("close_sheet".to_owned()),
                    child: Box::new(View::Text("Sheet".to_owned())),
                }),
                else_view: None,
            }
            .build()
            .expect("builds")
            .tree
        };
        let viewport = Viewport {
            width: 360,
            height: 640,
        };
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer
            .draw(
                &mut Scene::new(),
                &sheet(true),
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws sheet");
        let bounds = renderer
            .bottom_sheet_bounds
            .first()
            .cloned()
            .expect("sheet bounds recorded");
        let x = f64::from(bounds.x + bounds.width * 0.5);
        let y = f64::from(bounds.y + bounds.height * 0.5);
        assert!(renderer.begin_bottom_sheet_drag(x, y).is_some());
        assert!(renderer.update_bottom_sheet_drag(x, y + 140.0));
        assert!(
            renderer
                .end_bottom_sheet_drag(x, y + 140.0)
                .is_some_and(|release| release.dismissed)
        );

        renderer
            .draw(
                &mut Scene::new(),
                &sheet(false),
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws without the sheet");
        assert!(
            renderer.bottom_sheet_states.is_empty(),
            "unmounted sheet state must be pruned"
        );

        renderer
            .draw(
                &mut Scene::new(),
                &sheet(true),
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws remounted sheet");
        let identity = renderer
            .bottom_sheet_bounds
            .first()
            .expect("sheet bounds recorded")
            .identity
            .clone();
        let state = renderer
            .bottom_sheet_states
            .get(&identity)
            .expect("sheet state exists");
        assert!(
            state.progress > 0.0,
            "re-mounted sheet must animate open, got progress {}",
            state.progress
        );
    }
}
