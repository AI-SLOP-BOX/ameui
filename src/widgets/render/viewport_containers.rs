use super::*;
#[path = "viewport_containers/tail.rs"]
mod tail;
#[path = "viewport_containers/tail0.rs"]
mod tail0;

pub(super) fn animation_progress(elapsed_ms: f32, duration_ms: u32) -> f32 {
    if duration_ms == 0 {
        return 1.0;
    }
    let ratio = elapsed_ms / (duration_ms as f32);
    if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

pub(super) fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

impl WidgetRenderer {
    pub(super) fn paint_viewport_container(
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
        match &node.kind {
            ViewKind::NativeSurface { surface_id } => {
                if !self.preserve_interaction_metadata {
                    let scale_factor = self.scale_factor;
                    self.native_surfaces.push(NativeSurfaceRecord {
                        surface_id: surface_id.clone(),
                        bounds: crate::app::NativeSurfaceBounds {
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            scale_factor,
                        },
                    });
                }
                Ok(true)
            }
            ViewKind::Canvas { canvas_id } => {
                let (clip_x, clip_y, clip_width, clip_height) = self.active_clips.iter().fold(
                    (x, y, bounds.size.width, bounds.size.height),
                    |(left, top, width, height), clip| {
                        let right = (left + width).min(clip.x + clip.width);
                        let bottom = (top + height).min(clip.y + clip.height);
                        let next_left = left.max(clip.x);
                        let next_top = top.max(clip.y);
                        (
                            next_left,
                            next_top,
                            (right - next_left).max(0.0),
                            (bottom - next_top).max(0.0),
                        )
                    },
                );
                if clip_width > 0.0 && clip_height > 0.0 {
                    let canvas_bounds = crate::app::CanvasBounds {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clip_x,
                        clip_y,
                        clip_width,
                        clip_height,
                        scale_factor: self.scale_factor,
                    };
                    let index = self.canvas_bounds.len();
                    self.canvas_by_id.insert(canvas_id.clone(), index);
                    self.canvas_bounds.push((canvas_id.clone(), canvas_bounds));
                    self.canvas_paint_transforms.push(self.paint_transform);
                    let clip_rect = Rect::new(
                        f64::from(clip_x),
                        f64::from(clip_y),
                        f64::from(clip_x + clip_width),
                        f64::from(clip_y + clip_height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    let rev = canvas.scene_revision(canvas_id);
                    let dirty = match rev {
                        Some(r) => self.canvas_revision_cache.get(canvas_id) != Some(&r),
                        None => self
                            .canvas_frame_dirty_cache
                            .remove(canvas_id)
                            .unwrap_or_else(|| canvas.scene_dirty(canvas_id)),
                    };
                    let cache_hit = !dirty
                        && self
                            .canvas_scene_cache
                            .get(canvas_id)
                            .is_some_and(|(cached_bounds, _)| cached_bounds == &canvas_bounds);
                    if cache_hit {
                        let (_, cached_scene) = &self.canvas_scene_cache[canvas_id];
                        scene.append(cached_scene, None);
                        self.canvas_scenes_reused += 1;
                    } else {
                        let mut slot_scene = vello::Scene::new();
                        canvas.draw(canvas_id, &mut slot_scene, canvas_bounds);
                        if let Some(tip_opt) = canvas.take_dynamic_tooltip(canvas_id) {
                            let (tx, ty) = self
                                .pointer_position
                                .filter(|(px, py)| {
                                    *px >= f64::from(clip_x)
                                        && *py >= f64::from(clip_y)
                                        && *px < f64::from(clip_x + clip_width)
                                        && *py < f64::from(clip_y + clip_height)
                                })
                                .unwrap_or((
                                    f64::from(x + canvas_bounds.width * 0.5),
                                    f64::from(y + canvas_bounds.height * 0.5),
                                ));
                            self.set_dynamic_canvas_tooltip(canvas_id, tip_opt, tx, ty);
                        }
                        if self.canvas_scene_cache.len() >= MAX_CACHED_CANVAS_SCENES
                            && !self.canvas_scene_cache.contains_key(canvas_id)
                        {
                            // Bound the cache; drop one arbitrary stale entry.
                            if let Some(stale) = self.canvas_scene_cache.keys().next().cloned() {
                                self.canvas_scene_cache.remove(&stale);
                            }
                        }
                        self.canvas_scene_cache
                            .insert(canvas_id.clone(), (canvas_bounds, slot_scene.clone()));
                        if let Some(r) = rev {
                            self.canvas_revision_cache.insert(canvas_id.clone(), r);
                        } else {
                            self.canvas_revision_cache.remove(canvas_id);
                        }
                        scene.append(&slot_scene, None);
                    }
                    scene.pop_layer();
                    // REQ-672: CanvasAccessibilityItem tooltips share the widget
                    // HoverMachine and bubble painter so timing, warmup, and
                    // styling match Button/.tooltip() identically.
                    for (idx, item) in canvas
                        .accessibility_items(canvas_id)
                        .into_iter()
                        .enumerate()
                    {
                        let Some(tooltip_text) = item
                            .tooltip
                            .as_deref()
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                        else {
                            continue;
                        };
                        let ix = (x + item.x).max(clip_x);
                        let iy = (y + item.y).max(clip_y);
                        let ir = (x + item.x + item.width).min(clip_x + clip_width);
                        let ib = (y + item.y + item.height).min(clip_y + clip_height);
                        let iw = (ir - ix).max(0.0);
                        let ih = (ib - iy).max(0.0);
                        if iw <= 0.0 || ih <= 0.0 {
                            continue;
                        }
                        let mut item_identity = node.identity.clone();
                        item_identity
                            .segments
                            .push(crate::view::NodePathSegment::Key(
                                crate::view::StableKey::String(format!("canvas_item:{idx}")),
                            ));
                        if !self.preserve_interaction_metadata {
                            self.cursor_bounds.push(CursorBounds {
                                name: String::new(),
                                x: ix,
                                y: iy,
                                width: iw,
                                height: ih,
                                tooltip: Some(TooltipMarker {
                                    id: node.id,
                                    identity: item_identity.clone(),
                                    delay_ms: None,
                                }),
                                clips: self.active_clips.clone(),
                                paint_transform: self.paint_transform,
                            });
                        }
                        if self.machines.hover.shown_target() == Some(&item_identity) {
                            crate::widgets::tooltip::paint_tooltip_bubble(
                                self,
                                scene,
                                theme,
                                tooltip_text,
                                [ix, iy, iw, ih],
                            );
                        }
                    }
                }
                Ok(true)
            }
            ViewKind::DeckSwitcher { .. } => {
                self.paint_deck_switcher(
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
                )?;
                Ok(true)
            }
            ViewKind::Ledger { .. } => {
                // Paints the header band, then recursively paints every child
                // (rows) using the ordinary pipeline — same escape route as
                // Canvas/Overlay containers.
                let header_width = bounds.size.width.max(1.0);
                let header_height = 34.0_f32;
                let is_backup = matches!(
                    node.kind,
                    ViewKind::Ledger {
                        kind: crate::view::LedgerKind::Backup,
                        ..
                    }
                );
                let band = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + header_width),
                    f64::from(y + header_height),
                    8.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if is_backup {
                        Color::from_rgba8(30, 42, 58, 240)
                    } else {
                        Color::from_rgba8(34, 44, 52, 240)
                    },
                    None,
                    &band,
                );
                let caption = if is_backup {
                    "PRE-RESTORE SAFETY"
                } else {
                    "SAVED SEARCHES"
                };
                let (_caption_w, caption_h) = self.measure_text(caption, 10.0);
                self.draw_text_with_scroll(
                    scene,
                    caption,
                    x + 12.0,
                    y + (header_height - caption_h) * 0.5,
                    header_width,
                    header_height,
                    10.0,
                    Color::from_rgba8(187, 204, 224, 255),
                    Wrap::None,
                    Scroll::default(),
                );
                let ViewKind::Ledger { title, .. } = &node.kind else {
                    unreachable!()
                };
                let (title_w, title_h) = self.measure_text(title, 13.0);
                self.draw_text_with_scroll(
                    scene,
                    title,
                    x + header_width - 16.0 - title_w,
                    y + (header_height - title_h) * 0.5,
                    header_width,
                    header_height,
                    13.0,
                    Color::from_rgb8(243, 246, 252),
                    Wrap::None,
                    Scroll::default(),
                );
                // Children share the same origin as the Ledger; their own
                // layout boxes (accounting for the Ledger's top padding) place
                // them below the header band.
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
                Ok(true)
            }
            ViewKind::Overlay { dismiss_action_id } => {
                let [base, foreground] = node.children.as_slice() else {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                };
                if dismiss_action_id.is_some() {
                    self.painted_modal_paths.push(node.identity.clone());
                    if !self
                        .modal_focus_returns
                        .iter()
                        .any(|(identity, _)| identity == &node.identity)
                    {
                        let focused_target = self
                            .focused_text_field
                            .as_ref()
                            .map(|identity| (identity, 0_u8))
                            .or_else(|| self.focused_button.as_ref().map(|identity| (identity, 1)))
                            .or_else(|| self.focused_slider.as_ref().map(|identity| (identity, 2)))
                            .or_else(|| {
                                self.focused_split_pane
                                    .as_ref()
                                    .map(|identity| (identity, 3))
                            })
                            .or_else(|| {
                                self.focused_drag_source
                                    .as_ref()
                                    .map(|identity| (identity, 4))
                            })
                            .or_else(|| {
                                self.focused_pagination
                                    .as_ref()
                                    .map(|identity| (identity, 5))
                            })
                            .or_else(|| {
                                self.focused_timeline.as_ref().map(|identity| (identity, 6))
                            })
                            .map(|(identity, kind)| crate::widgets::ModalFocusTarget {
                                identity: identity.clone(),
                                is_text_field: kind == 0,
                                is_slider: kind == 2,
                                is_split_pane: kind == 3,
                                is_drag_source: kind == 4,
                                is_timeline: kind == 6,
                            });
                        self.modal_focus_returns
                            .push((node.identity.clone(), focused_target));
                    }
                }
                self.paint_node(
                    scene,
                    layout,
                    base,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
                let scrim = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                self.record_covering_overlay_for_text(
                    self.paint_transform.transform_rect_bbox(scrim),
                );
                let now = self.animation_now();
                let entry = self
                    .overlay_transition_states
                    .entry(node.identity.clone())
                    .or_insert_with(|| {
                        (
                            crate::widgets::overlay_transitions::OverlayTransitionState::closed(
                                crate::widgets::overlay_transitions::OverlayTransitionKind::Modal,
                            ),
                            now,
                        )
                    });
                entry.0.set_open(true, self.reduced_motion);
                let elapsed_ms = now.saturating_duration_since(entry.1).as_millis() as u64;
                entry.1 = now;
                let animating = entry.0.advance(elapsed_ms, self.reduced_motion);
                let overlay_sample = entry.0.sample(self.reduced_motion);
                if animating && !overlay_sample.settled {
                    self.active_time_animations.set(true);
                }
                let scrim_alpha = (184.0 * overlay_sample.opacity).round().clamp(0.0, 255.0) as u8;
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    // REQ-750: Keep the modal scrim at a 72% dim level so
                    // background text behind translucent dialogs stays separated.
                    Color::from_rgba8(0, 0, 0, scrim_alpha),
                    None,
                    &scrim,
                );
                // A modal layer replaces the base layer's hit targets and tab
                // order, so clicks and keyboard navigation cannot pass behind it.
                if !self.preserve_interaction_metadata {
                    self.clear_hit_bounds_for_modal();
                    if dismiss_action_id.is_some() {
                        // The centered foreground wraps the dialog in an auto
                        // scroll region so long content stays scrollable; the
                        // dismiss target must be the dialog itself, not the
                        // full-width scroll row.
                        let mut content = foreground.children.first().ok_or_else(|| {
                            "overlay foreground is missing its centered content".to_owned()
                        })?;
                        // Walk past the scroll region and the centering grow
                        // spacers to the dialog itself.
                        loop {
                            let next = match &content.kind {
                                crate::view::ViewKind::ScrollView { .. }
                                | crate::view::ViewKind::HorizontalScrollView { .. } => content
                                    .children
                                    .iter()
                                    .find(|child| {
                                        !matches!(
                                            child.kind,
                                            crate::view::ViewKind::Grow { .. }
                                                | crate::view::ViewKind::Spacer
                                        )
                                    })
                                    .or_else(|| content.children.first()),
                                crate::view::ViewKind::Grow { .. }
                                | crate::view::ViewKind::Aligned { .. } => {
                                    content.children.iter().find(|child| {
                                        !matches!(child.kind, crate::view::ViewKind::Spacer)
                                    })
                                }
                                _ => None,
                            };
                            let Some(next) = next else {
                                break;
                            };
                            content = next;
                        }
                        let content_node =
                            *self.layout_nodes.get(&content.id).ok_or_else(|| {
                                format!("missing overlay content layout node for {:?}", content.id)
                            })?;
                        let content_bounds = layout.layout(content_node)?;
                        // Layout locations are parent-relative; the descent
                        // above crosses nested wrappers, so accumulate the
                        // ancestor offsets to reach absolute dialog bounds.
                        fn descend_offset(
                            renderer: &mut WidgetRenderer,
                            node: &crate::view::ViewNode,
                            layout: &crate::layout::LayoutTree,
                            target: crate::view::ViewId,
                            offset: (f32, f32),
                        ) -> Option<(f32, f32)> {
                            let node_id = *renderer.layout_nodes.get(&node.id)?;
                            let bounds = layout.layout(node_id).ok()?;
                            let next = (offset.0 + bounds.location.x, offset.1 + bounds.location.y);
                            if node.id == target {
                                return Some(next);
                            }
                            for child in &node.children {
                                if let Some(found) =
                                    descend_offset(renderer, child, layout, target, next)
                                {
                                    return Some(found);
                                }
                            }
                            None
                        }
                        let (offset_x, offset_y) =
                            descend_offset(self, foreground, layout, content.id, (0.0, 0.0))
                                .ok_or_else(|| {
                                    "overlay content node is missing from the foreground tree"
                                        .to_owned()
                                })?;
                        self.overlay_dismiss_bounds.push(OverlayDismissBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            content_x: x + offset_x,
                            content_y: y + offset_y,
                            content_width: content_bounds.size.width,
                            content_height: content_bounds.size.height,
                        });
                    }
                }
                let needs_layer = !self.reduced_motion && !overlay_sample.settled;
                if needs_layer {
                    let cx = f64::from(x + bounds.size.width * 0.5);
                    let cy = f64::from(y + bounds.size.height * 0.5);
                    let layer_transform = Affine::translate((
                        cx + f64::from(overlay_sample.translate_x),
                        cy + f64::from(overlay_sample.translate_y),
                    )) * Affine::scale(f64::from(overlay_sample.scale))
                        * Affine::translate((-cx, -cy));
                    scene.push_layer(
                        vello::peniko::Fill::NonZero,
                        vello::peniko::Mix::Normal,
                        overlay_sample.opacity,
                        layer_transform,
                        &scrim,
                    );
                }
                let painted = self.paint_node(
                    scene,
                    layout,
                    foreground,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
                if needs_layer {
                    scene.pop_layer();
                }
                let _ = painted;
                Ok(true)
            }
            _ => self.paint_viewport_container_tail0(ContainerPaintArgs {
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
            }),
        }
    }
}
