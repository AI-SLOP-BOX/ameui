use super::super::*;
use super::anim_active_override;

impl WidgetRenderer {
    pub(super) fn reconcile_post_paint_hover_and_virtuals(
        &mut self,
        layout: &mut LayoutTree,
        reuse_layout: bool,
    ) -> Result<(), String> {
        if !reuse_layout {
            let removed_virtual_lists: Vec<_> = self
                .virtual_content_nodes
                .keys()
                .filter(|path| !self.virtual_ranges.contains_key(*path))
                .cloned()
                .collect();
            for path in removed_virtual_lists {
                if let Some(node) = self.virtual_content_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_grid_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_leading_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_trailing_nodes.remove(&path) {
                    layout.remove(node)?;
                }
            }
        }
        if !self.card_hover_tweens.is_empty() {
            let painted_cards = self
                .card_bounds
                .iter()
                .map(|bounds| &bounds.identity)
                .collect::<HashSet<_>>();
            self.card_hover_tweens
                .retain(|identity, _| painted_cards.contains(identity));
            if self
                .hovered_card
                .as_ref()
                .is_some_and(|identity| !painted_cards.contains(identity))
            {
                self.hovered_card = None;
            }
        } else if self.hovered_card.as_ref().is_some_and(|identity| {
            !self
                .card_bounds
                .iter()
                .any(|bounds| &bounds.identity == identity)
        }) {
            self.hovered_card = None;
        }
        // Hover-action targets that disappeared from the painted tree keep
        // their exit deadline so a delayed exit action still fires once.
        if !self.active_hover_actions.is_empty() {
            let painted_hover_actions = self
                .hover_action_bounds
                .iter()
                .map(|bounds| &bounds.identity)
                .collect::<HashSet<_>>();
            self.active_hover_actions
                .retain(|identity, _| painted_hover_actions.contains(identity));
        }
        Ok(())
    }

    pub(super) fn reconcile_post_paint_focus(&mut self, viewport_changed: bool) {
        // A modal disappearing removes its interaction tree before focus
        // metadata is validated. Restore the nearest still-mounted checkpoint
        // first, so a nested modal returns to its parent instead of losing the
        // original background focus target.
        if self
            .modal_focus_returns
            .iter()
            .any(|(identity, _)| !self.painted_modal_paths.contains(identity))
        {
            let mut restore_target = None;
            self.modal_focus_returns.retain(|(identity, target)| {
                if self.painted_modal_paths.contains(identity) {
                    return true;
                }
                if let Some(target) = target
                    && self
                        .focus_order
                        .iter()
                        .any(|visible| visible.identity == target.identity)
                {
                    // If several layers disappear at once, the last usable
                    // checkpoint is the deepest one whose owner still exists.
                    restore_target = Some(target.clone());
                }
                false
            });
            if let Some(target) = restore_target {
                self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
                self.focused_button = (!target.is_text_field
                    && !target.is_slider
                    && !target.is_timeline
                    && !target.is_split_pane
                    && !target.is_drag_source)
                    .then(|| target.identity.clone());
                self.focused_slider = target.is_slider.then(|| target.identity.clone());
                self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
                self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
                self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
                self.caret_visible = true;
                self.invalidate_paint_cache();
                self.followup_redraw_requested = true;
            }
        }
        if self.focused_text_field.as_ref().is_some_and(|path| {
            !self
                .text_field_bounds
                .iter()
                .any(|field| &field.identity == path)
        }) {
            self.focused_text_field = None;
        }
        if !self.autofocused_fields.is_empty() {
            self.autofocused_fields.retain(|path| {
                self.text_field_bounds
                    .iter()
                    .any(|field| &field.identity == path && field.autofocus)
            });
        }
        if let Some(target) = self
            .text_field_bounds
            .iter()
            .find(|field| {
                field.autofocus
                    && field.editable
                    && !self.autofocused_fields.contains(&field.identity)
            })
            .map(|field| field.identity.clone())
        {
            self.autofocused_fields.insert(target.clone());
            self.focused_text_field = Some(target);
            self.focused_button = None;
            self.focused_slider = None;
            self.focused_timeline = None;
            self.focused_split_pane = None;
            self.focused_drag_source = None;
            self.caret_visible = true;
            self.invalidate_paint_cache();
            self.followup_redraw_requested = true;
        }
        if let Some(active) = self.active_palette.as_ref()
            && !self
                .palette_bounds
                .iter()
                .any(|palette| &palette.identity == active)
        {
            self.active_palette = None;
            self.palette_preedit.clear();
        }
        if !self.autofocused_palettes.is_empty() {
            self.autofocused_palettes.retain(|path| {
                self.palette_bounds
                    .iter()
                    .any(|palette| &palette.identity == path && palette.autofocus)
            });
        }
        if let Some(target) = self
            .palette_bounds
            .iter()
            .find(|palette| {
                palette.autofocus && !self.autofocused_palettes.contains(&palette.identity)
            })
            .map(|palette| palette.identity.clone())
        {
            self.autofocused_palettes.insert(target.clone());
            self.active_palette = Some(target);
            self.palette_preedit.clear();
            self.focused_text_field = None;
            self.focused_button = None;
            self.focused_slider = None;
            self.focused_timeline = None;
            self.focused_split_pane = None;
            self.focused_drag_source = None;
            self.invalidate_paint_cache();
            self.followup_redraw_requested = true;
        }
        if viewport_changed
            && let Some(identity) = self.focused_text_field.clone()
            && self.ensure_focus_visible(&identity)
        {
            // The just-recorded scene used the old scroll offset. Ask the
            // window loop for one frame with the newly visible editor.
            self.followup_redraw_requested = true;
        }
        if self.focused_button.as_ref().is_some_and(|path| {
            !self
                .button_bounds
                .iter()
                .any(|button| &button.identity == path && !button.disabled)
                && !self
                    .select_bounds
                    .iter()
                    .any(|select| &select.identity == path && !select.disabled)
                // SelectionItem focus geometry is tracked separately from
                // ordinary buttons and dropdown Select controls.
                && !self
                    .selection_bounds
                    .iter()
                    .any(|selection| &selection.identity == path)
        }) {
            self.focused_button = None;
        }
        if self.focused_slider.as_ref().is_some_and(|path| {
            !self
                .slider_bounds
                .iter()
                .any(|slider| &slider.identity == path && !slider.disabled)
        }) {
            self.focused_slider = None;
        }
        if self.focused_timeline.as_ref().is_some_and(|path| {
            !self
                .timeline_bounds
                .iter()
                .any(|timeline| &timeline.identity == path && !timeline.disabled)
        }) {
            self.focused_timeline = None;
        }
        if self.focused_split_pane.as_ref().is_some_and(|path| {
            !self
                .split_pane_bounds
                .iter()
                .any(|split| &split.identity == path)
        }) {
            self.focused_split_pane = None;
        }
        if self.focused_drag_source.as_ref().is_some_and(|path| {
            !self
                .drag_source_bounds
                .iter()
                .any(|source| &source.identity == path && drag_source_visible(source))
        }) {
            self.focused_drag_source = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_paint_override(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        paint_override: anim_paint::PaintOverride,
    ) -> Result<(), String> {
        // One-shot host API. Delegate to the same bake-and-append helper the
        // live window path uses, so the two paths cannot drift apart. The
        // helper suspends any renderer-held override while drawing the plain
        // subtree, so an explicit call never applies its override twice.
        let mut no_canvas = NoCanvasDispatch;
        anim_active_override::paint_override_pass(anim_active_override::OverridePassArgs {
            renderer: self,
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout: false,
            assets: &AssetStore::default(),
            state_context: &StateContext::default(),
            canvas: &mut no_canvas,
            paint_override,
        })
    }

    /// Backdrop-blur capture: panels and subtrees are skipped so the scratch
    /// scene holds only what sits behind them.
    pub(crate) fn set_backdrop_skip_pass(&mut self, skip: bool) {
        self.backdrop_skip_pass = skip;
    }

    /// Drains the blur bounds recorded during a capture-mode pass.
    pub(crate) fn take_backdrop_blur_bounds(&mut self) -> Vec<BackdropBlurBounds> {
        std::mem::take(&mut self.backdrop_blur_bounds)
    }

    /// Registers the blurred panel images produced for a capture pass. The
    /// caller must re-create them after every registered pass.
    pub(crate) fn set_backdrop_blur_images(
        &mut self,
        images: Vec<(crate::view::ViewId, vello::peniko::ImageData)>,
    ) {
        self.backdrop_blur_images = images.into_iter().collect();
    }

    /// Looks up the blurred image registered for a panel.
    pub(crate) fn backdrop_blur_image(
        &self,
        id: crate::view::ViewId,
    ) -> Option<&vello::peniko::ImageData> {
        self.backdrop_blur_images.get(&id)
    }
}
