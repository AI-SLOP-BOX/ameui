use super::*;

#[derive(Clone, Copy, Debug)]
struct ScrollbarGeometry {
    horizontal: bool,
    rtl: bool,
    track_start: f32,
    track_len: f32,
    thumb_start: f32,
    thumb_len: f32,
    max_offset: f32,
}

impl ScrollbarGeometry {
    fn from_bounds(
        bounds: &ScrollBounds,
        current_offset: f32,
        direction: crate::rtl_layout::TextDirection,
    ) -> Option<Self> {
        if bounds.scrollbar == crate::view::ScrollbarVisibility::Never
            || !bounds.max_offset.is_finite()
            || bounds.max_offset <= 0.0
        {
            return None;
        }
        let rtl = direction.is_rtl();
        let ratio = (current_offset / bounds.max_offset).clamp(0.0, 1.0);
        if bounds.horizontal {
            if bounds.width <= 32.0 || !bounds.width.is_finite() {
                return None;
            }
            let track_start = bounds.x + 5.0;
            let track_len = bounds.width - 10.0;
            let content_width = bounds.width + bounds.max_offset;
            let thumb_len = (track_len * bounds.width / content_width)
                .clamp(18.0_f32.min(track_len), track_len);
            let visual_ratio = if rtl { 1.0 - ratio } else { ratio };
            let thumb_start = track_start + (track_len - thumb_len) * visual_ratio;
            Some(Self {
                horizontal: true,
                rtl,
                track_start,
                track_len,
                thumb_start,
                thumb_len,
                max_offset: bounds.max_offset,
            })
        } else {
            if bounds.height <= 32.0 || !bounds.height.is_finite() {
                return None;
            }
            let track_start = bounds.y + 5.0;
            let track_len = bounds.height - 10.0;
            let content_height = bounds.height + bounds.max_offset;
            let thumb_len = (track_len * bounds.height / content_height)
                .clamp(18.0_f32.min(track_len), track_len);
            let thumb_start = track_start + (track_len - thumb_len) * ratio;
            Some(Self {
                horizontal: false,
                rtl,
                track_start,
                track_len,
                thumb_start,
                thumb_len,
                max_offset: bounds.max_offset,
            })
        }
    }

    fn contains_hit_strip(&self, bounds: &ScrollBounds, x: f64, y: f64) -> bool {
        if self.horizontal {
            x >= f64::from(bounds.x)
                && x < f64::from(bounds.x + bounds.width)
                && y >= f64::from(bounds.y + bounds.height - 16.0)
                && y <= f64::from(bounds.y + bounds.height)
        } else if self.rtl {
            x >= f64::from(bounds.x)
                && x <= f64::from(bounds.x + 16.0)
                && y >= f64::from(bounds.y)
                && y < f64::from(bounds.y + bounds.height)
        } else {
            x >= f64::from(bounds.x + bounds.width - 16.0)
                && x <= f64::from(bounds.x + bounds.width)
                && y >= f64::from(bounds.y)
                && y < f64::from(bounds.y + bounds.height)
        }
    }

    fn contains_thumb(&self, pointer_axis: f32) -> bool {
        pointer_axis >= self.thumb_start - 4.0
            && pointer_axis <= self.thumb_start + self.thumb_len + 4.0
    }

    fn offset_for_thumb_start(&self, desired_thumb_start: f32) -> f32 {
        let travel = self.track_len - self.thumb_len;
        if travel <= f32::EPSILON {
            return 0.0;
        }
        let mut fraction = ((desired_thumb_start - self.track_start) / travel).clamp(0.0, 1.0);
        if self.horizontal && self.rtl {
            fraction = 1.0 - fraction;
        }
        (fraction * self.max_offset).clamp(0.0, self.max_offset)
    }
}

fn apply_scrollbar_offset(bounds: &ScrollBounds, states: &mut ViewStateStore, offset: f32) {
    let clamped = finite_scroll_offset(offset, bounds.max_offset);
    let mut motion = bounds.motion.get();
    motion.offset = clamped;
    motion.velocity = 0.0;
    motion.overscroll = 0.0;
    motion.spring_velocity = 0.0;
    motion.overscroll_held = false;
    motion.restore_from = 0.0;
    motion.restore_elapsed_ms = 0;
    motion.snap_target = None;
    motion.last_max_offset = bounds.max_offset;
    bounds.motion.set(motion);
    if let Ok(state) = states.state_for(&bounds.identity, ScrollMotion::default()) {
        state.set(motion);
    }
}

impl WidgetRenderer {
    /// Returns `(center_x, center_y, step)` for each scrollable vertical viewport.
    pub(crate) fn scroll_viewport_centers(&self) -> Vec<(f64, f64, f64)> {
        self.scroll_bounds
            .iter()
            .filter(|b| !b.horizontal && b.max_offset > 0.5 && b.width > 0.0 && b.height > 0.0)
            .map(|b| {
                let cx = f64::from(b.x + b.width * 0.5);
                let cy = f64::from(b.y + b.height * 0.5);
                let step = f64::from((b.height * 0.75).max(48.0));
                (cx, cy, step)
            })
            .collect()
    }

    pub(crate) fn scrollbar_hovered_at(&self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let direction = self.text_direction;
        self.scroll_bounds.iter().rev().any(|bounds| {
            let (lx, ly) =
                crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
            self.overlay_allows_identity(&bounds.identity)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
                && ScrollbarGeometry::from_bounds(bounds, bounds.motion.get().offset, direction)
                    .is_some_and(|geom| geom.contains_hit_strip(bounds, lx, ly))
        })
    }

    pub(crate) fn begin_scrollbar_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let direction = self.text_direction;
        let Some((identity, geom, pointer_axis, hit_thumb)) =
            self.scroll_bounds.iter().rev().find_map(|bounds| {
                if !self.overlay_allows_identity(&bounds.identity)
                    || !bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
                {
                    return None;
                }
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                let geom =
                    ScrollbarGeometry::from_bounds(bounds, bounds.motion.get().offset, direction)?;
                if !geom.contains_hit_strip(bounds, lx, ly) {
                    return None;
                }
                let pointer_axis = if geom.horizontal {
                    lx as f32
                } else {
                    ly as f32
                };
                Some((
                    bounds.identity.clone(),
                    geom,
                    pointer_axis,
                    geom.contains_thumb(pointer_axis),
                ))
            })
        else {
            return false;
        };

        let grab_offset = if hit_thumb {
            (pointer_axis - geom.thumb_start).clamp(0.0, geom.thumb_len)
        } else {
            let centered = geom.thumb_len * 0.5;
            let next_offset = geom.offset_for_thumb_start(pointer_axis - centered);
            if let Some(bounds) = self
                .scroll_bounds
                .iter()
                .rev()
                .find(|bounds| bounds.identity == identity)
            {
                apply_scrollbar_offset(bounds, states, next_offset);
            }
            centered
        };

        self.active_scrollbar = Some(ActiveScrollbarDrag {
            identity,
            horizontal: geom.horizontal,
            grab_offset,
        });
        self.last_scroll_event = Some(Instant::now());
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn drag_scrollbar(&mut self, states: &mut ViewStateStore, x: f64, y: f64) -> bool {
        let Some(active) = self.active_scrollbar.clone() else {
            return false;
        };
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| {
                bounds.identity == active.identity && bounds.horizontal == active.horizontal
            })
            .cloned()
        else {
            self.active_scrollbar = None;
            self.invalidate_paint_cache();
            return false;
        };
        let Some(geom) = ScrollbarGeometry::from_bounds(
            &bounds,
            bounds.motion.get().offset,
            self.text_direction,
        ) else {
            self.active_scrollbar = None;
            self.invalidate_paint_cache();
            return false;
        };
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let pointer_axis = if geom.horizontal {
            lx as f32
        } else {
            ly as f32
        };
        let next_offset = geom.offset_for_thumb_start(pointer_axis - active.grab_offset);
        apply_scrollbar_offset(&bounds, states, next_offset);
        self.last_scroll_event = Some(Instant::now());
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn scroll_page(&mut self, states: &mut ViewStateStore, upward: bool) -> bool {
        let focused_id = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref());
        let pointer = self.pointer_position;
        let target = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.horizontal
                    && bounds.max_offset > 0.0
                    && self.overlay_allows_identity(&bounds.identity)
                    && focused_id.is_some_and(|id| {
                        crate::dsl_runtime_parity::scope_contains(id, &bounds.identity)
                    })
            })
            .or_else(|| {
                pointer.and_then(|(px, py)| {
                    self.scroll_bounds.iter().rev().find(|bounds| {
                        let (lx, ly) = crate::widgets::hit_test::paint_local_point(
                            bounds.paint_transform,
                            px,
                            py,
                        );
                        !bounds.horizontal
                            && bounds.max_offset > 0.0
                            && self.overlay_allows_identity(&bounds.identity)
                            && lx >= f64::from(bounds.x)
                            && ly >= f64::from(bounds.y)
                            && lx < f64::from(bounds.x + bounds.width)
                            && ly < f64::from(bounds.y + bounds.height)
                            && bounds.clips.iter().all(|clip| contains_clip(clip, px, py))
                    })
                })
            })
            .or_else(|| {
                self.scroll_bounds.iter().find(|bounds| {
                    !bounds.horizontal
                        && bounds.max_offset > 0.0
                        && self.overlay_allows_identity(&bounds.identity)
                })
            })
            .cloned();
        let Some(bounds) = target else {
            return false;
        };
        let step = (bounds.height * 0.9).max(32.0);
        let current = bounds.motion.get().offset;
        let next = finite_scroll_offset(
            if upward {
                current - step
            } else {
                current + step
            },
            bounds.max_offset,
        );
        if (next - current).abs() <= f32::EPSILON {
            return false;
        }
        apply_scrollbar_offset(&bounds, states, next);
        self.last_scroll_event = Some(Instant::now());
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn end_scrollbar_drag(&mut self) -> bool {
        if self.active_scrollbar.take().is_some() {
            self.last_scroll_event = Some(Instant::now());
            self.invalidate_paint_cache();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_scroll_bounds(
        states: &mut ViewStateStore,
        horizontal: bool,
        max_offset: f32,
    ) -> ScrollBounds {
        let identity = crate::view::NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(1)],
        };
        let motion = states
            .state_for(&identity, ScrollMotion::default())
            .expect("scroll state");
        ScrollBounds {
            identity,
            motion,
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
            max_offset,
            horizontal,
            scrollbar: crate::view::ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        }
    }

    #[test]
    fn vertical_scrollbar_thumb_drag_and_track_jump_update_offset() {
        let mut renderer = WidgetRenderer::new();
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let bounds = sample_scroll_bounds(&mut states, false, 800.0);
        renderer.scroll_bounds.push(bounds.clone());

        // Press on the vertical thumb (at y=10) and drag down to the bottom.
        assert!(renderer.scrollbar_hovered_at(194.0, 10.0));
        assert!(renderer.begin_scrollbar_drag(&mut states, 194.0, 10.0));
        assert!(renderer.drag_scrollbar(&mut states, 194.0, 190.0));
        let dragged = bounds.motion.get().offset;
        assert!(dragged > 600.0 && dragged <= 800.0, "dragged={dragged}");
        assert!(renderer.end_scrollbar_drag());

        // Click on the track near the top to jump back toward 0.
        assert!(renderer.begin_scrollbar_drag(&mut states, 194.0, 20.0));
        let jumped = bounds.motion.get().offset;
        assert!(jumped < 100.0, "jumped={jumped}");
        assert!(renderer.end_scrollbar_drag());
    }

    #[test]
    fn horizontal_scrollbar_thumb_drag_updates_offset_and_respects_clips() {
        let mut renderer = WidgetRenderer::new();
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let mut bounds = sample_scroll_bounds(&mut states, true, 600.0);
        bounds.clips.push(ClipBounds {
            x: 0.0,
            y: 0.0,
            width: 150.0,
            height: 200.0,
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        renderer.scroll_bounds.push(bounds.clone());

        // Outside clip rect is ignored.
        assert!(!renderer.begin_scrollbar_drag(&mut states, 180.0, 194.0));

        // Inside clip rect on horizontal scrollbar track/thumb updates offset.
        assert!(renderer.begin_scrollbar_drag(&mut states, 20.0, 194.0));
        assert!(renderer.drag_scrollbar(&mut states, 140.0, 194.0));
        let dragged = bounds.motion.get().offset;
        assert!(dragged > 300.0 && dragged <= 600.0, "dragged={dragged}");
        assert!(renderer.end_scrollbar_drag());
    }

    #[test]
    fn cursor_icon_at_reports_ew_resize_and_pointer_for_controls_and_dividers() {
        let mut renderer = WidgetRenderer::new();
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let bounds = sample_scroll_bounds(&mut states, false, 400.0);
        renderer.scroll_bounds.push(bounds);
        renderer
            .table_column_resize_bounds
            .push(TableColumnResizeBounds {
                id: ViewId(1),
                column: 0,
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 28.0,
                clips: Vec::new(),
                paint_transform: vello::kurbo::Affine::IDENTITY,
            });
        renderer.stepper_bounds.push(StepperBounds {
            id: ViewId(2),
            x: 20.0,
            y: 60.0,
            width: 100.0,
            height: 32.0,
            value: 1.0,
            min: 0.0,
            max: 10.0,
            step: 1.0,
            disabled: false,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

        assert_eq!(
            renderer.cursor_icon_at(90.0, 20.0),
            winit::window::CursorIcon::EwResize
        );
        assert_eq!(
            renderer.cursor_icon_at(50.0, 75.0),
            winit::window::CursorIcon::Pointer
        );
        assert_eq!(
            renderer.cursor_icon_at(194.0, 20.0),
            winit::window::CursorIcon::Default
        );
    }

    #[test]
    fn overlay_backdrop_blocks_background_focus_and_scroll() {
        let mut renderer = WidgetRenderer::new();
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let scroll = sample_scroll_bounds(&mut states, false, 400.0);
        renderer.scroll_bounds.push(scroll.clone());
        renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
            id: ViewId(99),
            identity: crate::view::NodePath {
                segments: vec![crate::view::NodePathSegment::Slot(99)],
            },
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
            content_x: 200.0,
            content_y: 150.0,
            content_width: 400.0,
            content_height: 300.0,
        });

        assert!(renderer.pointer_blocked_by_overlay(50.0, 50.0));
        assert!(!renderer.pointer_blocked_by_overlay(300.0, 250.0));
        assert!(!renderer.scroll_at(50.0, 50.0, -120.0));
        assert_eq!(scroll.motion.get().offset, 0.0);
        assert!(!renderer.set_focus_at_with_modifiers(50.0, 50.0, false));
        // A modal backdrop also owns the scrollbar hit strip: hovering or
        // pressing the covered background scrollbar must not start a drag.
        let scrollbar_x = f64::from(scroll.x + scroll.width - 4.0);
        assert!(!renderer.scrollbar_hovered_at(scrollbar_x, 10.0));
        assert!(!renderer.begin_scrollbar_drag(&mut states, scrollbar_x, 10.0));
        assert_eq!(scroll.motion.get().offset, 0.0);
    }

    #[test]
    fn shift_click_extends_selection_without_collapsing_anchor() {
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let built =
            crate::view::View::TextField(crate::view::TextFieldView::new("hello world", "Input"))
                .build()
                .expect("builds");
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 240,
                    height: 64,
                },
                &mut states,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        let field = renderer.focused_field().expect("focused").clone();
        field.editor.update(|editor| {
            editor.cursor = 0;
            editor.anchor = 0;
        });
        let click_x = f64::from(field.x + 60.0);
        let click_y = f64::from(field.y + field.height * 0.5);
        assert!(!renderer.set_focus_at_with_modifiers(click_x, click_y, true));
        let ed = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(ed.anchor, 0, "Shift+Click must preserve selection anchor");
        assert!(
            ed.cursor > 0,
            "Shift+Click must advance cursor to clicked position"
        );
    }

    #[test]
    fn word_and_line_granularity_drag_selection_extends_by_word_and_line() {
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let built = crate::view::View::TextArea(crate::view::TextAreaView::new(
            "alpha beta gamma\nsecond line here",
            "Body",
        ))
        .build()
        .expect("builds");
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 320,
                    height: 120,
                },
                &mut states,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        let field = renderer.focused_field().expect("focused").clone();
        let origin = (f64::from(field.x + 14.0), f64::from(field.y + 14.0));
        let next_word = (f64::from(field.x + 70.0), f64::from(field.y + 14.0));
        assert!(renderer.select_to_point_with_granularity(next_word.0, next_word.1, origin, 2));
        let ed = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(ed.anchor, 0);
        assert!(
            ed.cursor >= 10,
            "word-drag must snap to word end, got {}",
            ed.cursor
        );

        let line2 = (f64::from(field.x + 14.0), f64::from(field.y + 36.0));
        assert!(renderer.select_to_point_with_granularity(line2.0, line2.1, origin, 3));
        let ed_line = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(ed_line.anchor, 0);
        assert_eq!(ed_line.cursor, "alpha beta gamma\nsecond line here".len());
    }

    #[test]
    fn read_only_text_area_can_be_focused_and_selected_for_copy() {
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let view = crate::view::TextAreaView::new("rustc error: E0308", "Log").read_only(true);
        let built = crate::view::View::TextArea(view).build().expect("builds");
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                crate::app::Viewport {
                    width: 320,
                    height: 100,
                },
                &mut states,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        let field = renderer.text_field_bounds[0].clone();
        let x = f64::from(field.x + 14.0);
        let y = f64::from(field.y + 14.0);
        assert!(renderer.set_focus_at(x, y));
        assert!(renderer.select_word_at(x, y));
        assert_eq!(renderer.selected_text().as_deref(), Some("rustc"));
        assert_eq!(
            renderer.cursor_icon_at(x, y),
            winit::window::CursorIcon::Text
        );
    }

    #[test]
    fn scroll_page_advances_and_rewinds_vertical_scroll_view() {
        let ctx = crate::state::StateContext::default();
        let mut states = ctx.view_state_store();
        let bounds = sample_scroll_bounds(&mut states, false, 600.0);
        let mut renderer = WidgetRenderer::new();
        renderer.scroll_bounds.push(bounds.clone());

        assert!(renderer.scroll_page(&mut states, false));
        let after_down = bounds.motion.get().offset;
        assert!(
            (160.0..=200.0).contains(&after_down),
            "after_down={after_down}"
        );

        assert!(renderer.scroll_page(&mut states, true));
        assert_eq!(bounds.motion.get().offset, 0.0);
        assert!(!renderer.scroll_page(&mut states, true));
    }
}
