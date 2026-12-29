use super::*;

impl WidgetRenderer {
    pub fn adjust_focused_timeline(
        &mut self,
        states: &mut ViewStateStore,
        direction: f64,
        coarse: bool,
    ) -> Option<(ViewId, f64)> {
        let identity = self.focused_timeline.as_ref()?.clone();
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let (id, duration, width, playhead, bounds_zoom, bounds_offset, header_indent, bounds_axis) = {
            let bounds = self.timeline_bounds.get(index)?;
            if bounds.disabled {
                return None;
            }
            (
                bounds.id,
                bounds.duration,
                bounds.width,
                bounds.playhead,
                bounds.zoom,
                bounds.offset,
                bounds.header_indent,
                bounds.axis,
            )
        };
        let timeline_w = (width - header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &identity,
            duration,
            timeline_w,
            bounds_zoom,
            bounds_offset,
        );
        // One keyboard step is one rendered ruler subdivision, or a whole major
        // bar/tick with the coarse modifier.
        let (_, min_major_px) = self.timeline_ruler_metrics_for_axis(&bounds_axis);
        let (major, minor) = match bounds_axis {
            crate::view::TimelineTimeAxis::Beats {
                bpm,
                numerator,
                denominator,
            } => {
                let sec_per_beat = 60.0 / bpm.max(1.0);
                let sec_per_measure =
                    sec_per_beat * (numerator as f64) * (4.0 / denominator as f64);
                let px_per_measure = sec_per_measure * f64::from(navigation.zoom);
                let measures_step = if px_per_measure >= min_major_px {
                    1.0
                } else {
                    (min_major_px / px_per_measure.max(1.0)).ceil()
                };
                let major_step = sec_per_measure * measures_step;
                let beat_step = if px_per_measure >= min_major_px * 2.0 {
                    sec_per_beat
                } else {
                    major_step
                };
                (major_step, beat_step)
            }
            crate::view::TimelineTimeAxis::BeatsDomain {
                numerator,
                denominator,
            } => timeline_beat_domain_steps(navigation.zoom, min_major_px, numerator, denominator),
            crate::view::TimelineTimeAxis::Seconds => {
                let step = timeline_major_tick_step(navigation.zoom, min_major_px);
                (step, step / 5.0)
            }
        };
        let step = if coarse { major } else { minor };
        if !playhead.is_finite()
            || !duration.is_finite()
            || !step.is_finite()
            || !direction.is_finite()
        {
            return None;
        }
        let max_dur = duration.max(0.0);
        let next = (playhead + direction.signum() * step).clamp(0.0, max_dur);
        if next == playhead {
            return None;
        }
        // Keep the playhead inside the visible window: scroll minimally when
        // a step crosses an edge, leaving the offset alone otherwise.
        let visible = f64::from(timeline_w) / f64::from(navigation.zoom);
        let max_offset = (duration - visible).max(0.0);
        let offset = if next < navigation.offset {
            next
        } else if next > navigation.offset + visible {
            next - visible
        } else {
            navigation.offset
        }
        .clamp(0.0, max_offset);
        if offset != navigation.offset
            && let Ok(motion) = states
                .state_for(&identity, crate::view::TimelineNavigation::default())
                .map_err(|error| error.to_string())
        {
            motion.set(crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset,
            });
        }
        if let Some(bounds) = self.timeline_bounds.get_mut(index) {
            bounds.playhead = next;
        }
        self.invalidate_paint_cache();
        Some((id, next))
    }

    /// Adjusts the focused pagination by `direction` pages. Left = -1, Right = +1.
    /// Page bounds clamp to 1..=total; returns the new page when it changed.
    pub fn adjust_focused_pagination(&mut self, direction: i64) -> Option<(ViewId, i64)> {
        let identity = self.focused_pagination.clone()?;
        let index = self.pagination_identity_index.index_of(
            self.pagination_bounds.len(),
            |index| self.pagination_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.pagination_bounds.get_mut(index)?;
        let total = bounds.total_pages.max(1);
        let next = bounds.page.saturating_add(direction).clamp(1, total);
        if next == bounds.page {
            return None;
        }
        bounds.page = next;
        Some((bounds.id, next))
    }

    pub fn adjust_focused_slider(&mut self, direction: f32, coarse: bool) -> Option<(ViewId, f32)> {
        // REQ-578: focused knobs use their declared step/fine-step through the
        // rotary model; ordinary sliders keep the fraction-of-range math below.
        if let Some(knob) = self.adjust_focused_knob(direction, coarse) {
            return Some(knob);
        }
        let identity = self.focused_slider.as_ref()?;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self
            .slider_bounds
            .get_mut(index)
            .filter(|bounds| !bounds.disabled)?;
        if !bounds.value.is_finite()
            || !bounds.min.is_finite()
            || !bounds.max.is_finite()
            || !direction.is_finite()
        {
            return None;
        }
        let (lo, hi) = (bounds.min.min(bounds.max), bounds.min.max(bounds.max));
        let step = (hi - lo) * if coarse { 0.1 } else { 0.01 };
        let value = (bounds.value + step * direction.signum()).clamp(lo, hi);
        if value == bounds.value {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }

    /// Returns the topmost button containing a point in logical pixels.
    /// The mutable borrow is needed because the first query after a rendered
    /// layout lazily prepares the spatial index.
    pub fn button_at(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds.get(*index).is_some_and(|bounds| {
                    // REQ-463: the hit-test path consults the ZoomLOD branch
                    // recorded by paint. A detail button under a hidden detail
                    // branch is not a hit target even if stale bounds survive.
                    !bounds.disabled
                        && !self.zoom_lod_detail_hidden(&bounds.identity)
                        && contains(bounds, x, y)
                })
            })?;
        self.button_bounds.get(index).map(|bounds| bounds.id)
    }

    /// Returns a text field's logical-pixel rectangle from the most recent layout.
    pub fn text_field_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.text_field_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Returns the slider track rectangle from the most recent frame, with any
    /// active paint-time transforms applied as an axis-aligned bounding box.
    pub fn slider_paint_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        let bounds = self.slider_bounds.iter().find(|bounds| bounds.id == id)?;
        if bounds.paint_transform == vello::kurbo::Affine::IDENTITY {
            return Some([bounds.x, bounds.y, bounds.width, bounds.height]);
        }
        let corners = [
            vello::kurbo::Point::new(bounds.x.into(), bounds.y.into()),
            vello::kurbo::Point::new((bounds.x + bounds.width).into(), bounds.y.into()),
            vello::kurbo::Point::new(bounds.x.into(), (bounds.y + bounds.height).into()),
            vello::kurbo::Point::new(
                (bounds.x + bounds.width).into(),
                (bounds.y + bounds.height).into(),
            ),
        ];
        let mapped = corners.map(|point| bounds.paint_transform * point);
        if mapped
            .iter()
            .any(|point| !point.x.is_finite() || !point.y.is_finite())
        {
            return None;
        }
        let min_x = mapped
            .iter()
            .map(|point| point.x)
            .fold(f64::INFINITY, f64::min);
        let min_y = mapped
            .iter()
            .map(|point| point.y)
            .fold(f64::INFINITY, f64::min);
        let max_x = mapped
            .iter()
            .map(|point| point.x)
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = mapped
            .iter()
            .map(|point| point.y)
            .fold(f64::NEG_INFINITY, f64::max);
        Some([
            min_x as f32,
            min_y as f32,
            (max_x - min_x) as f32,
            (max_y - min_y) as f32,
        ])
    }

    /// Effective painted corner radius of a card from the most recent frame.
    /// Exposed for the REQ-440 concentric-radius pin; `None` when the id is not
    /// a card that was painted in that frame.
    #[doc(hidden)]
    pub fn painted_card_radius(&self, id: ViewId) -> Option<f32> {
        self.card_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| bounds.radius)
    }

    /// Returns a button's logical-pixel rectangle from the most recent layout.
    pub fn button_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Returns the clip-intersected visible center of a button/checkbox/switch
    /// from the most recent layout (#126).
    pub fn button_visible_center(&self, id: ViewId) -> Option<(f64, f64)> {
        let bounds = self.button_bounds.iter().find(|bounds| bounds.id == id)?;
        visible_interaction_center(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            &bounds.clips,
            bounds.paint_transform,
        )
    }

    /// Returns the focused built-in button and its logical-pixel rectangle.
    /// Focused button identity, if any (test diagnostics).
    #[doc(hidden)]
    pub fn focused_selection_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_button.as_ref()
    }

    /// Returns the focused SelectionItem (Table row / list row) geometry, if any.
    pub fn focused_selection_bounds(&mut self) -> Option<(ViewId, [f32; 4])> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .selection_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
        Some((bounds.id, [bounds.x, bounds.y, bounds.width, bounds.height]))
    }

    /// Returns focused button geometry using the lazy identity index.
    /// A mutable borrow is needed when this frame has not built the index yet.
    pub fn focused_button_bounds(&mut self) -> Option<(ViewId, [f32; 4])> {
        let identity = self.focused_button.as_ref()?;
        let index = self
            .button_hit_index
            .index_of(&self.button_bounds, identity)?;
        let bounds = self.button_bounds.get(index)?;
        Some((bounds.id, [bounds.x, bounds.y, bounds.width, bounds.height]))
    }

    /// Builds a portable selection intent for a selectable button at a point.
    pub fn selection_action_at(
        &mut self,
        x: f64,
        y: f64,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let selection_index = if self
            .selection_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            self.selection_hit_index.candidates_transformed(
                self.selection_bounds.len(),
                |index| {
                    let bounds = &self.selection_bounds[index];
                    (
                        [bounds.x, bounds.y, bounds.width, bounds.height],
                        bounds.paint_transform,
                    )
                },
                x,
                y,
            )
        } else {
            self.selection_hit_index.candidates(
                self.selection_bounds.len(),
                |index| {
                    let bounds = &self.selection_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
        }
        .into_iter()
        .rev()
        .find(|index| {
            self.selection_bounds
                .get(*index)
                .is_some_and(|bounds| contains_selection(bounds, x, y))
        });
        if let Some(bounds) = selection_index.and_then(|index| self.selection_bounds.get(index)) {
            let id = bounds.id;
            let group = bounds.group.clone();
            let key = bounds.key.clone();
            return self.selection_action_for_data(id, group, key, modifiers, platform);
        }
        let id = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(index))
            .find(|bounds| {
                !bounds.disabled
                    && bounds.selection_group.is_some()
                    && bounds.selection_key.is_some()
                    && contains(bounds, x, y)
            })?
            .id;
        self.selection_action_for(id, modifiers, platform)
    }

    pub fn selection_action_for(
        &mut self,
        id: ViewId,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let index = self
            .button_hit_index
            .index_for_id(&self.button_bounds, id)?;
        let bounds = self.button_bounds.get(index)?;
        if bounds.disabled || bounds.selection_group.is_none() {
            return None;
        }
        let group = bounds.selection_group.clone()?;
        let key = bounds.selection_key.clone()?;
        self.selection_action_for_data(id, group, key, modifiers, platform)
    }

    pub(crate) fn selection_action_for_data(
        &mut self,
        id: ViewId,
        group: String,
        key: String,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let (mode, anchor_key) = if modifiers.shift {
            (
                crate::event::SelectionMode::Extend,
                self.selection_anchors
                    .get(&group)
                    .cloned()
                    .or_else(|| Some(key.clone())),
            )
        } else if platform.is_primary_modifier(modifiers) {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Toggle, None)
        } else {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Replace, None)
        };
        Some((
            id,
            crate::event::ActionValue::Selection {
                group,
                key,
                mode,
                anchor_key,
            },
        ))
    }

    /// Returns a slider's logical-pixel rectangle from the latest layout.
    /// A color picker's bounds in logical coordinates: `[x, y, width, height]`.
    pub fn color_picker_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.color_picker_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| {
                [
                    bounds.area_x,
                    bounds.area_y,
                    bounds.area_width,
                    bounds.area_height,
                ]
            })
    }

    pub fn slider_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.slider_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Whether a declarative `.pointer_lock(true)` marker is under the point.
    /// Hosts can also opt in through `App::canvas_pointer_lock_requested`.
    pub fn pointer_lock_marker_at(&self, x: f64, y: f64) -> bool {
        if self.pointer_blocked_by_overlay(x, y) {
            return false;
        }
        self.cursor_bounds.iter().any(|bounds| {
            let (local_x, local_y) = paint_local_point(bounds.paint_transform, x, y);
            bounds.name == crate::app::CANVAS_POINTER_LOCK_MARKER
                && local_x >= f64::from(bounds.x)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y >= f64::from(bounds.y)
                && local_y < f64::from(bounds.y + bounds.height)
        })
    }

    pub fn last_frame_stages(&self) -> FrameStages {
        self.last_frame_stages
    }

    pub fn interactive_center(&mut self, id: ViewId) -> Option<(f64, f64)> {
        let mut is_text_target = false;
        let mut is_accordion_target = false;
        let center = if let Some(bounds) = self.selection_bounds.iter().find(|b| b.id == id) {
            visible_interaction_center(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                &bounds.clips,
                bounds.paint_transform,
            )
            .map(|(cx, cy)| {
                let point = bounds.paint_transform * vello::kurbo::Point::new(cx, cy);
                (point.x, point.y)
            })
        } else if let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.id == id && !bounds.disabled)
        {
            visible_interaction_center(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                &bounds.clips,
                bounds.paint_transform,
            )
            .map(|(cx, cy)| {
                let point = bounds.paint_transform * vello::kurbo::Point::new(cx, cy);
                (point.x, point.y)
            })
        } else if let Some(bounds) = self.accordion_bounds.iter().find(|b| b.id == id) {
            is_accordion_target = true;
            visible_interaction_center(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.header_height,
                &bounds.clips,
                bounds.paint_transform,
            )
            .map(|(cx, cy)| {
                let point = bounds.paint_transform * vello::kurbo::Point::new(cx, cy);
                (point.x, point.y)
            })
        } else if let Some(bounds) = self.text_field_bounds(id) {
            is_text_target = true;
            (bounds[2] > 0.0 && bounds[3] > 0.0).then_some((
                f64::from(bounds[0] + bounds[2] * 0.5),
                f64::from(bounds[1] + bounds[3] * 0.5),
            ))
        } else {
            let bounds = self.layout_bounds(id)?;
            is_text_target = true;
            (bounds[2] > 0.0 && bounds[3] > 0.0).then_some((
                f64::from(bounds[0] + bounds[2] * 0.5),
                f64::from(bounds[1] + bounds[3] * 0.5),
            ))
        }?;

        let topmost_selection = self
            .selection_bounds
            .iter()
            .rev()
            .find(|bounds| contains_selection(bounds, center.0, center.1))
            .map(|bounds| bounds.id);
        if topmost_selection == Some(id) {
            return Some(center);
        }
        if topmost_selection.is_none() {
            if is_accordion_target {
                let topmost_accordion = self
                    .accordion_bounds
                    .iter()
                    .rev()
                    .find(|bounds| {
                        let (rect_x, rect_y) =
                            super::paint_local_point(bounds.paint_transform, center.0, center.1);
                        rect_x >= f64::from(bounds.x)
                            && rect_y >= f64::from(bounds.y)
                            && rect_x < f64::from(bounds.x + bounds.width)
                            && rect_y < f64::from(bounds.y + bounds.header_height)
                            && bounds
                                .clips
                                .iter()
                                .all(|clip| contains_clip(clip, center.0, center.1))
                    })
                    .map(|bounds| bounds.id);
                if topmost_accordion == Some(id) && self.button_at(center.0, center.1).is_none() {
                    return Some(center);
                }
            } else if is_text_target {
                if self.button_at(center.0, center.1).is_none() {
                    return Some(center);
                }
            } else if self.button_at(center.0, center.1) == Some(id) {
                return Some(center);
            }
        }
        None
    }
}

impl WidgetRenderer {
    /// Returns `(identity, current_offset, max_offset)` for every painted
    /// `HorizontalScrollView` / `HorizontalVirtualList` in the current frame.
    pub fn horizontal_scroll_offsets(&self) -> Vec<(crate::view::NodePath, f32, f32)> {
        self.scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .map(|bounds| {
                (
                    bounds.identity.clone(),
                    bounds.motion.get().offset,
                    bounds.max_offset,
                )
            })
            .collect()
    }

    /// Returns `(current_offset, max_offset)` for a painted scroll region by
    /// `NodePath`, regardless of axis.
    pub fn scroll_offset(&self, identity: &crate::view::NodePath) -> Option<(f32, f32)> {
        self.scroll_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| (bounds.motion.get().offset, bounds.max_offset))
    }

    /// Returns `(current_offset, max_offset)` for the innermost painted
    /// vertical scroll region covering `(x, y)`.
    pub fn scroll_offset_at(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        self.scroll_bounds
            .iter()
            .rev()
            .find(|bounds| {
                if bounds.horizontal {
                    return false;
                }
                let (local_x, local_y) = paint_local_point(bounds.paint_transform, x, y);
                local_x >= f64::from(bounds.x)
                    && local_y >= f64::from(bounds.y)
                    && local_x < f64::from(bounds.x + bounds.width)
                    && local_y < f64::from(bounds.y + bounds.height)
            })
            .map(|bounds| (bounds.motion.get().offset, bounds.max_offset))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollContainerSnapshot {
    pub identity: crate::view::NodePath,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub offset: f32,
    pub max_offset: f32,
    pub horizontal: bool,
}

impl ScrollContainerSnapshot {
    /// Returns the viewport extent along the container's active scroll axis.
    pub fn viewport(&self) -> f32 {
        if self.horizontal {
            self.width
        } else {
            self.height
        }
    }

    /// Returns `true` when the clamped offset is within 1px of the end.
    pub fn at_end(&self) -> bool {
        self.offset + 1.0 >= self.max_offset
    }
}

impl WidgetRenderer {
    pub fn scroll_containers(&self) -> Vec<ScrollContainerSnapshot> {
        self.scroll_bounds
            .iter()
            .map(|bounds| ScrollContainerSnapshot {
                identity: bounds.identity.clone(),
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
                offset: bounds.motion.get().offset,
                max_offset: bounds.max_offset,
                horizontal: bounds.horizontal,
            })
            .collect()
    }

    pub fn set_scroll_offset(
        &mut self,
        identity: &crate::view::NodePath,
        offset: f32,
    ) -> Option<(f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?
            .clone();
        let max_offset = if bounds.max_offset.is_finite() {
            bounds.max_offset.max(0.0)
        } else {
            0.0
        };
        let target = if offset.is_finite() {
            offset.clamp(0.0, max_offset)
        } else {
            0.0
        };
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: max_offset,
            ..previous
        });
        self.invalidate_paint_cache();
        Some((target, max_offset))
    }
}

#[cfg(test)]
mod timeline_zoom_regression_tests {
    use super::*;

    #[test]
    fn scroll_timeline_at_zoom_clamps_offset_to_new_zoom_bounds() {
        let mut renderer = WidgetRenderer::new();
        let state_context = crate::state::StateContext::default();
        let mut store = state_context.view_state_store();
        let tree = crate::view::View::Timeline(
            crate::view::TimelineView::new(0.0, 10.0, 80)
                .zoom(100.0)
                .offset(8.0),
        )
        .build()
        .expect("builds")
        .tree;
        let mut scene = vello::Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                crate::app::Viewport {
                    width: 200,
                    height: 80,
                },
                &mut store,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("draws");
        let tb = renderer
            .timeline_bounds
            .first()
            .expect("timeline bounds")
            .clone();
        let cx = f64::from(tb.x + tb.header_indent + 10.0);
        let cy = f64::from(tb.y + tb.height * 0.5);
        let timeline_w = f64::from((tb.width - tb.header_indent).max(1.0));
        let expected_max_offset = (10.0 - timeline_w / 50.0).max(0.0);
        // Zoom out: delta_y = 200 -> factor = 0.5 -> new zoom = 50 px/s
        let (changed, info) = renderer.scroll_timeline_at(&mut store, cx, cy, 0.0, 200.0, true);
        assert!(changed);
        let (_, new_zoom, new_offset) = info.expect("info");
        assert!((new_zoom - 50.0).abs() < 0.01);
        assert!(
            new_offset <= expected_max_offset + 1e-6,
            "offset {new_offset} must clamp to new max_offset {expected_max_offset}"
        );
    }
}
