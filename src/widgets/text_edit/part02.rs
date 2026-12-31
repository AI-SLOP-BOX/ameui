use super::*;

impl WidgetRenderer {
    pub(crate) fn text_area_cursor_position(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        font_size: f32,
        affinity: Affinity,
    ) -> Option<(f32, f32, f32)> {
        let scale = self.scale_factor;
        let clamped = clamp_boundary(text, index);
        self.with_shaped_layout(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::WordOrGlyph,
            |layout| {
                let cursor = parley::Cursor::from_byte_index(layout, clamped, affinity.to_parley());
                let geom = cursor.geometry(layout, 1.0);
                let cluster = match affinity {
                    Affinity::After => cursor
                        .upstream_cluster(layout)
                        .filter(|c| !c.is_hard_line_break())
                        .or_else(|| cursor.downstream_cluster(layout)),
                    Affinity::Before => cursor
                        .downstream_cluster(layout)
                        .or_else(|| cursor.upstream_cluster(layout)),
                };
                let line_metrics = cluster.map(|c| *c.line().metrics()).or_else(|| {
                    layout
                        .get(layout.len().saturating_sub(1))
                        .map(|l| *l.metrics())
                });
                let (y0, height) = line_metrics
                    .map_or((geom.y0 as f32, (geom.y1 - geom.y0) as f32), |m| {
                        (m.block_min_coord, m.line_height)
                    });
                Some((geom.x0 as f32 / scale, y0 / scale, height / scale))
            },
        )
    }

    pub(crate) fn text_area_vertical_target(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        font_size: f32,
        preferred_x: Option<f32>,
        up: bool,
    ) -> Option<(usize, f32)> {
        let scale = self.scale_factor;
        let clamped = clamp_boundary(text, index);
        self.with_shaped_layout(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::WordOrGlyph,
            |layout| {
                let cursor =
                    parley::Cursor::from_byte_index(layout, clamped, parley::Affinity::Downstream);
                let geom = cursor.geometry(layout, 1.0);
                let x = preferred_x.unwrap_or(geom.x0 as f32 / scale);
                let line_metrics = cursor
                    .downstream_cluster(layout)
                    .or_else(|| cursor.upstream_cluster(layout))
                    .map(|c| *c.line().metrics())
                    .or_else(|| {
                        layout
                            .get(layout.len().saturating_sub(1))
                            .map(|l| *l.metrics())
                    });
                let (cur_y, line_height) = line_metrics.map_or(
                    (
                        geom.y0 as f32,
                        ((geom.y1 - geom.y0) as f32).max(font_size * scale * 1.35),
                    ),
                    |m| {
                        (
                            m.block_min_coord,
                            m.line_height.max(font_size * scale * 1.35),
                        )
                    },
                );
                let target_y = if up {
                    cur_y - line_height * 0.5
                } else {
                    cur_y + line_height * 1.5
                };
                let target = parley::Cursor::from_point(layout, x * scale, target_y);
                Some((clamp_boundary(text, target.index()), x))
            },
        )
    }

    pub(crate) fn text_area_visual_line_edge(
        &mut self,
        text: &str,
        width: f32,
        index: usize,
        font_size: f32,
        end: bool,
    ) -> Option<usize> {
        let scale = self.scale_factor;
        let clamped = clamp_boundary(text, index);
        self.with_shaped_layout(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::WordOrGlyph,
            |layout| {
                let sel = parley::Selection::from_byte_index(
                    layout,
                    clamped,
                    parley::Affinity::Downstream,
                );
                let moved = if end {
                    sel.line_end(layout, false)
                } else {
                    sel.line_start(layout, false)
                };
                Some(clamp_boundary(text, moved.focus().index()))
            },
        )
    }

    pub(crate) fn text_area_selection_spans(
        &mut self,
        text: &str,
        width: f32,
        start: usize,
        end: usize,
        font_size: f32,
    ) -> Vec<(f32, f32, f32, f32)> {
        let scale = self.scale_factor;
        let (start, end) = (
            clamp_boundary(text, start.min(end)),
            clamp_boundary(text, start.max(end)),
        );
        self.with_shaped_layout(
            text,
            font_size,
            Some((width * scale).max(1.0)),
            Wrap::WordOrGlyph,
            |layout| {
                let start_c =
                    parley::Cursor::from_byte_index(layout, start, parley::Affinity::Downstream);
                let end_c =
                    parley::Cursor::from_byte_index(layout, end, parley::Affinity::Downstream);
                let sel = parley::Selection::new(start_c, end_c);
                sel.geometry(layout)
                    .into_iter()
                    .map(|(rect, _)| {
                        (
                            rect.x0 as f32 / scale,
                            rect.y0 as f32 / scale,
                            (rect.x1 - rect.x0) as f32 / scale,
                            (rect.y1 - rect.y0) as f32 / scale,
                        )
                    })
                    .collect()
            },
        )
    }

    /// Layout-based selection spans for single-line text fields, in logical
    /// pixels. BiDi-safe: spans follow Parley `Selection::geometry`.
    pub(crate) fn text_field_selection_spans(
        &mut self,
        text: &str,
        start: usize,
        end: usize,
        font_size: f32,
        width: f32,
    ) -> Vec<(f32, f32)> {
        let scale = self.scale_factor;
        let (start, end) = (
            clamp_boundary(text, start.min(end)),
            clamp_boundary(text, start.max(end)),
        );
        let box_w = (width * scale).max(1.0);
        self.with_shaped_layout(text, font_size, Some(box_w), Wrap::None, |layout| {
            let offset_x = if layout.is_rtl() {
                box_w - layout.width()
            } else {
                0.0
            };
            let start_c =
                parley::Cursor::from_byte_index(layout, start, parley::Affinity::Downstream);
            let end_c = parley::Cursor::from_byte_index(layout, end, parley::Affinity::Downstream);
            let sel = parley::Selection::new(start_c, end_c);
            sel.geometry(layout)
                .into_iter()
                .map(|(rect, _)| {
                    (
                        (rect.x0 as f32 + offset_x) / scale,
                        (rect.x1 - rect.x0) as f32 / scale,
                    )
                })
                .collect()
        })
    }

    pub fn has_text_focus(&self) -> bool {
        self.focused_text_field.is_some()
    }

    /// Whether the focused text control accepts edits; the first lookup builds
    /// the frame's identity index, so this query takes a mutable renderer.
    pub fn focused_text_editable(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.editable)
    }

    /// Whether a focused text control, command palette search box, or
    /// searchable select filter currently accepts typed text input (#186).
    pub fn accepts_text_input(&mut self) -> bool {
        self.focused_text_editable() || self.palette_focused() || self.searchable_select_open()
    }

    /// Whether a text surface owns clipboard shortcuts: the focused text
    /// control (including read-only selections), a focused command palette,
    /// or an open searchable select's filter row.
    pub fn has_clipboard_target(&self) -> bool {
        self.has_text_focus() || self.palette_focused() || self.searchable_select_open()
    }

    pub fn toggle_password_reveal_at(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.text_field_bounds.iter().rev().find(|field| {
            let (lx, ly) = crate::widgets::hit_test::paint_local_point(field.paint_transform, x, y);
            field.allow_reveal
                && lx >= f64::from(field.x + field.width - 38.0)
                && lx <= f64::from(field.x + field.width)
                && ly >= f64::from(field.y)
                && ly <= f64::from(field.y + field.height)
                && field
                    .clips
                    .iter()
                    .all(|clip| super::contains_clip(clip, x, y))
        }) else {
            return false;
        };
        let editor = field.editor.clone();
        editor.update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn toggle_password_reveal_for(&mut self, id: ViewId) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|field| field.id == id && field.allow_reveal)
        else {
            return false;
        };
        field
            .editor
            .update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn focused_field_is_password(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.password)
    }

    pub fn focused_field_input_hint(&mut self) -> crate::platform::InputHint {
        if self.focused_field_is_password() {
            crate::platform::InputHint::Password
        } else {
            crate::platform::InputHint::Normal
        }
    }

    pub fn toggle_focused_password_reveal(&mut self) -> bool {
        let Some(field) = self
            .focused_field()
            .filter(|field| field.allow_reveal)
            .cloned()
        else {
            return false;
        };
        field
            .editor
            .update(|state| state.password_revealed = !state.password_revealed);
        self.invalidate_paint_cache();
        true
    }

    pub fn caret_visible(&self) -> bool {
        self.caret_visible
    }

    pub fn toggle_caret_visibility(&mut self) {
        if self.has_text_focus() || self.palette_focused() || self.searchable_select_open() {
            self.caret_visible = !self.caret_visible;
        }
    }

    pub fn reset_caret_blink(&mut self) {
        self.caret_visible = true;
    }

    /// Synchronizes caret visibility deterministically against [`crate::caret_scroll::CaretBlink::DEFAULT`].
    pub fn sync_caret_blink_at(&mut self, now_ms: u64) {
        let visible = crate::caret_scroll::CaretBlink::DEFAULT.visible_at(now_ms);
        if self.caret_visible != visible {
            self.caret_visible = visible;
        }
    }

    pub fn is_caret_visible(&self) -> bool {
        self.caret_visible
    }

    /// Returns the focused field ID through the lazily built identity index.
    /// The focused field's identity path, for focus-change transition checks.
    /// Focus a text field by structural identity (used by hosts and tests).
    pub fn set_focused_text_field(&mut self, identity: Option<crate::view::NodePath>) {
        if self.focused_text_field != identity {
            self.blur_focused_text_field_for(identity.as_ref());
        }
        self.focused_text_field = identity;
    }

    pub fn focused_text_field_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_text_field.as_ref()
    }

    pub fn focused_text_field_id(&mut self) -> Option<ViewId> {
        self.focused_field().map(|field| field.id)
    }

    /// Resolves a text field's `ViewId` from its identity, for delivering
    /// focus-change callbacks to fields that just lost focus.
    pub fn text_field_id_for_identity(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> Option<ViewId> {
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            identity,
        )?;
        self.text_field_bounds.get(index).map(|field| field.id)
    }

    /// Whether the focused field is multiline, using the same identity lookup.
    pub fn focused_text_area(&mut self) -> bool {
        self.focused_field().is_some_and(|field| field.multiline)
    }

    /// Reads the focused value through the per-frame identity lookup.
    pub fn focused_text_value(&mut self) -> Option<String> {
        self.focused_field().map(|field| field.value.clone())
    }

    /// Returns whether a touch starting here can be claimed by a scroll viewport.
    pub fn touch_scrollable_at(&mut self, x: f64, y: f64) -> bool {
        let (can_x, can_y) = self.touch_scroll_axes_at(x, y);
        can_x || can_y
    }

    /// Returns `(can_scroll_x, can_scroll_y)` for scrollable viewports (or
    /// multiline text areas) covering `(x, y)`.
    pub fn touch_scroll_axes_at(&mut self, x: f64, y: f64) -> (bool, bool) {
        if self.select_menu_can_scroll_at(x, y) {
            return (false, true);
        }
        let mut can_x = false;
        let mut can_y = false;
        let scroll_candidates = self.scroll_hit_index.candidates_transformed(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                (
                    [bounds.x, bounds.y, bounds.width, bounds.height],
                    bounds.paint_transform,
                )
            },
            x,
            y,
        );
        for index in scroll_candidates.into_iter().rev() {
            if let Some(bounds) = self.scroll_bounds.get(index) {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                if bounds.max_offset > 0.0
                    && lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
                {
                    if bounds.horizontal {
                        can_x = true;
                    } else {
                        can_y = true;
                    }
                    if can_x && can_y {
                        return (true, true);
                    }
                }
            }
        }
        if can_y {
            return (can_x, true);
        }

        // Copy only the topmost matching multiline field so the text measurement
        // can use the mutable cache after the bounds list borrow has ended.
        let field = self
            .text_field_hit_index
            .candidates_transformed(
                self.text_field_bounds.len(),
                |index| {
                    let field = &self.text_field_bounds[index];
                    (
                        [field.x, field.y, field.width, field.height],
                        field.paint_transform,
                    )
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .find(|field| {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(field.paint_transform, x, y);
                field.multiline
                    && lx >= f64::from(field.x)
                    && ly >= f64::from(field.y)
                    && lx < f64::from(field.x + field.width)
                    && ly < f64::from(field.y + field.height)
                    && field
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
            })
            .cloned();
        if field.is_some_and(|field| {
            self.text_area_content_height(
                &field.value,
                (field.width - 24.0).max(1.0),
                field.font_size,
            ) > (field.height - 24.0).max(1.0)
        }) {
            can_y = true;
        }
        (can_x, can_y)
    }

    /// Scrolls the topmost scroll view beneath the pointer by the supplied pixel delta.
    pub fn scroll_at(&mut self, x: f64, y: f64, delta_y: f64) -> bool {
        self.scroll_at_with_precision(x, y, delta_y, false)
    }

    /// Applies a scroll delta and optionally estimates touchpad momentum.
    pub fn scroll_at_with_precision(
        &mut self,
        x: f64,
        y: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        self.scroll_at_with_axes(x, y, 0.0, delta_y, precise)
    }

    pub fn scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        let consumed = self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, precise, false);
        if consumed && delta_y.is_finite() && delta_y != 0.0 {
            self.auto_hide_target = if delta_y < 0.0 { 1.0 } else { 0.0 };
            self.invalidate_paint_cache();
        }
        consumed
    }

    /// Sets the largest vertical scroll viewport to an absolute logical offset.
    /// Headless tooling uses this to land on determinate offsets; live input
    /// still routes through `scroll_at_with_axes`. Returns the viewport's
    /// height and its maximum offset when a vertical scroll view exists.
    pub(crate) fn request_primary_vertical_scroll(
        &mut self,
        offset: f32,
    ) -> Option<(f32, f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            ..previous
        });
        self.invalidate_paint_cache();
        Some((target, bounds.height, bounds.max_offset))
    }
}

#[cfg(test)]
mod caret_blink_wiring_tests {
    use super::*;

    #[test]
    fn sync_caret_blink_at_follows_stateless_profile() {
        let mut renderer = WidgetRenderer::new();
        renderer.sync_caret_blink_at(0);
        assert!(renderer.is_caret_visible());
        renderer.sync_caret_blink_at(600);
        assert!(!renderer.is_caret_visible());
        renderer.sync_caret_blink_at(1060);
        assert!(renderer.is_caret_visible());
    }

    #[test]
    fn caret_resets_visible_on_same_field_click_and_overlay_toggle() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = crate::theme::Theme::dark();
        let viewport = Viewport {
            width: 320,
            height: 120,
        };
        let tree = crate::view::View::TextField(crate::view::TextFieldView::new("abc", "p"))
            .build()
            .expect("builds")
            .tree;
        let mut scene = vello::Scene::new();
        renderer
            .draw(&mut scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws text field");
        let b = renderer.text_field_bounds[0].clone();
        assert!(renderer.set_focus_at(f64::from(b.x + 12.0), f64::from(b.y + b.height * 0.5)));
        renderer.toggle_caret_visibility();
        assert!(!renderer.is_caret_visible());
        // Clicking the same focused field must bring the caret back immediately.
        assert!(!renderer.set_focus_at(f64::from(b.x + 28.0), f64::from(b.y + b.height * 0.5)));
        assert!(renderer.is_caret_visible());

        // Palette focus must also drive caret blink toggles.
        renderer.set_focus_at(310.0, 110.0);
        renderer.active_palette = Some(tree.root.identity.clone());
        renderer.caret_visible = true;
        renderer.toggle_caret_visibility();
        assert!(!renderer.is_caret_visible());
    }

    #[test]
    fn palette_emits_caret_draw_tags_when_focused() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = crate::theme::Theme::dark();
        let viewport = Viewport {
            width: 420,
            height: 240,
        };
        let tree = crate::view::View::CommandPalette(crate::view::CommandPaletteView::new([
            crate::view::CommandEntry::new("run", "Run"),
            crate::view::CommandEntry::new("open", "Open"),
        ]))
        .build()
        .expect("builds")
        .tree;
        renderer.active_palette = Some(tree.root.identity.clone());

        let mut hidden_scene = vello::Scene::new();
        renderer.caret_visible = false;
        renderer.invalidate_paint_cache();
        renderer
            .draw(&mut hidden_scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws palette hidden caret");

        let mut shown_scene = vello::Scene::new();
        renderer.caret_visible = true;
        renderer.invalidate_paint_cache();
        renderer
            .draw(&mut shown_scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws palette shown caret");

        assert!(
            shown_scene.encoding().draw_tags.len() > hidden_scene.encoding().draw_tags.len(),
            "focused CommandPalette must emit caret draw tags when caret_visible is true"
        );
    }

    #[test]
    fn caret_blink_keeps_scene_cache_valid_and_draws_via_overlay() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = crate::theme::Theme::dark();
        let viewport = Viewport {
            width: 320,
            height: 120,
        };
        let tree = crate::view::View::TextField(crate::view::TextFieldView::new("hello", "Type"))
            .build()
            .expect("builds")
            .tree;
        renderer.set_focused_text_field(Some(tree.root.identity.clone()));

        let mut scene1 = vello::Scene::new();
        renderer
            .draw(&mut scene1, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws focused text field");
        assert!(renderer.scene_cache_valid);
        assert!(renderer.last_focused_caret_overlay.is_some());
        let len_with_caret = scene1.encoding().draw_tags.len();

        // Toggling caret blink must NOT invalidate scene_cache_valid.
        renderer.toggle_caret_visibility();
        assert!(!renderer.is_caret_visible());
        assert!(renderer.scene_cache_valid);

        let mut scene2 = vello::Scene::new();
        renderer
            .draw(&mut scene2, &tree, viewport, &mut states, &theme, 1.0)
            .expect("replays cached scene without caret");
        assert!(renderer.scene_cache_valid);
        let len_without_caret = scene2.encoding().draw_tags.len();
        assert!(
            len_with_caret > len_without_caret,
            "caret overlay should add draw tags when caret_visible is true"
        );
    }

    #[test]
    fn ime_preedit_caret_stays_inside_clip_rect_at_right_edge() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = crate::theme::Theme::dark();
        let viewport = Viewport {
            width: 120,
            height: 80,
        };
        let tree = crate::view::View::TextField(crate::view::TextFieldView::new(
            "abcdefghijklmnopqrstuvwxyz0123456789",
            "Type",
        ))
        .build()
        .expect("builds")
        .tree;
        renderer.set_focused_text_field(Some(tree.root.identity.clone()));
        let mut init_scene = vello::Scene::new();
        renderer
            .draw(&mut init_scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("registers focused text field metadata");
        assert!(renderer.update_preedit("にほんご".to_owned(), Some((0, "にほんご".len()))));

        let mut scene = vello::Scene::new();
        renderer
            .draw(&mut scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws overflowing text field with IME preedit");

        let overlay = renderer
            .last_focused_caret_overlay
            .as_ref()
            .expect("focused field records caret overlay");
        assert!(
            overlay.caret_rect.x0 >= overlay.clip_rect.x0 - f64::EPSILON,
            "caret x0 ({}) must not fall left of clip_rect x0 ({})",
            overlay.caret_rect.x0,
            overlay.clip_rect.x0
        );
        assert!(
            overlay.caret_rect.x0 + 1.5 <= overlay.clip_rect.x1 + 1e-4,
            "1.5px IME preedit caret (x0={}) must stay inside clip_rect x1 ({})",
            overlay.caret_rect.x0,
            overlay.clip_rect.x1
        );
    }
}

#[test]
fn active_text_overlay_respects_scroll_clip_and_modal_occlusion() {
    let mut renderer = WidgetRenderer::new();
    renderer.active_clips.push(ClipBounds {
        x: 10.0,
        y: 20.0,
        width: 80.0,
        height: 30.0,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    let clipped =
        renderer.intersect_with_active_clips(vello::kurbo::Rect::new(0.0, 0.0, 200.0, 200.0));
    assert_eq!(clipped, vello::kurbo::Rect::new(10.0, 20.0, 90.0, 50.0));

    renderer.last_focused_caret_overlay = Some(crate::widgets::FocusedCaretOverlay {
        clip_rect: clipped,
        caret_rect: vello::kurbo::Rect::new(20.0, 25.0, 21.0, 40.0),
        color: vello::peniko::Color::WHITE,
        transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.record_covering_overlay_for_text(vello::kurbo::Rect::new(0.0, 0.0, 400.0, 400.0));
    assert_eq!(renderer.active_text_covering_rects.len(), 1);
}

#[cfg(test)]
mod touch_scroll_axes_tests {
    use super::*;
    use crate::view::{NodePath, ScrollbarVisibility};

    #[test]
    fn touch_scroll_axes_at_distinguishes_horizontal_and_vertical() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: state_ctx.state(ScrollMotion::default()),
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 400.0,
            max_offset: 500.0,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        assert_eq!(renderer.touch_scroll_axes_at(50.0, 50.0), (false, true));
        assert_eq!(renderer.touch_scroll_axes_at(450.0, 50.0), (false, false));

        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: state_ctx.state(ScrollMotion::default()),
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 120.0,
            max_offset: 200.0,
            horizontal: true,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        assert_eq!(renderer.touch_scroll_axes_at(50.0, 150.0), (true, true));
    }
}

#[cfg(test)]
mod text_layout_hit_tests {
    use super::*;

    #[test]
    fn visual_line_edge_uses_the_field_font_size() {
        let mut renderer = WidgetRenderer::new();
        let text = "alpha beta gamma delta epsilon zeta";
        let small = renderer
            .text_area_visual_line_edge(text, 120.0, 0, 6.0, true)
            .expect("small layout");
        let large = renderer
            .text_area_visual_line_edge(text, 120.0, 0, 40.0, true)
            .expect("large layout");
        assert_eq!(small, text.len());
        assert!(
            large < text.len(),
            "large text should wrap to a shorter first line, got {large}"
        );
    }

    #[test]
    fn multiline_click_stores_the_shaped_cursor_affinity() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let tree = crate::view::View::TextArea(crate::view::TextAreaView::new(
            "alpha beta gamma delta epsilon zeta",
            "Body",
        ))
        .build()
        .expect("text area builds")
        .tree;
        renderer
            .draw(
                &mut vello::Scene::new(),
                &tree,
                Viewport {
                    width: 260,
                    height: 140,
                },
                &mut states,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        let field = renderer.focused_field().expect("focused").clone();
        renderer.cursor_index_at(
            &field,
            f64::from(field.x + field.width - 14.0),
            f64::from(field.y + 12.0 + field.font_size * 0.5),
        );
        let editor = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(editor.cursor_affinity, Affinity::After);
        assert_eq!(editor.anchor_affinity, Affinity::After);
    }
}
