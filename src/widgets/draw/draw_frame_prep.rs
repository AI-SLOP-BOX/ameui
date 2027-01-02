use super::super::*;

impl WidgetRenderer {
    pub(super) fn collect_tree_metadata(
        &mut self,
        tree: &ViewTree,
        collect_assets: bool,
    ) -> Option<HashSet<AssetKey>> {
        let mut has_canvas = false;
        let mut has_virtual_lists = false;
        let mut has_accordions = false;
        let mut effects = Vec::new();
        let mut media = Vec::new();
        let mut asset_keys = collect_assets.then(HashSet::new);
        let mut pending = Vec::with_capacity(64);
        pending.push(&tree.root);
        while let Some(node) = pending.pop() {
            match &node.kind {
                ViewKind::Canvas { .. } => has_canvas = true,
                ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. } => {
                    has_virtual_lists = true;
                }
                ViewKind::Accordion { .. } => has_accordions = true,
                ViewKind::PaintEffect { spec } => {
                    effects.push(effect_dispatch::NodeEffect::new(
                        node.identity.clone(),
                        spec.to_view_paint_effect(),
                    ));
                }
                ViewKind::Lottie { spec } => {
                    if let Some(paint) = media_dispatch::lottie_paint(spec) {
                        media.push(media_dispatch::NodeMedia::new(
                            node.identity.clone(),
                            media_dispatch::ViewMedia::Lottie(paint),
                        ));
                    }
                }
                ViewKind::LevelMeter { spec } => {
                    media.push(media_dispatch::NodeMedia::new(
                        node.identity.clone(),
                        media_dispatch::ViewMedia::LevelMeter(media_dispatch::level_meter_paint(
                            spec,
                        )),
                    ));
                }
                ViewKind::AssetImage {
                    asset_id, revision, ..
                } => {
                    if let Some(keys) = asset_keys.as_mut() {
                        keys.insert(AssetKey {
                            id: asset_id.clone(),
                            revision: *revision,
                        });
                    }
                }
                _ => {}
            }
            pending.extend(node.children.iter().rev());
        }
        self.tree_has_canvas = has_canvas;
        self.tree_has_virtual_lists = has_virtual_lists;
        self.tree_has_accordions = has_accordions;
        self.cached_declarative_effects = effects;
        self.cached_declarative_media = media;
        self.tree_metadata_valid = true;
        asset_keys
    }

    pub(super) fn sync_active_assets(
        &mut self,
        tree: &ViewTree,
        tree_unchanged: bool,
        scale_factor: f32,
        precollected_assets: Option<HashSet<AssetKey>>,
    ) -> Arc<HashSet<AssetKey>> {
        if !tree_unchanged {
            self.active_asset_keys =
                Arc::new(precollected_assets.unwrap_or_else(|| tree.asset_keys()));
            let active_assets = &self.active_asset_keys;
            self.asset_images
                .retain(|key, _| active_assets.contains(&key.asset));
            self.asset_image_order
                .retain(|key| active_assets.contains(&key.asset));
            self.asset_decode_failures
                .retain(|key| active_assets.contains(&key.asset));
            self.requested_assets
                .retain(|key| active_assets.contains(key));
            self.pending_asset_requests
                .retain(|key| active_assets.contains(key));
            self.asset_image_bytes = self
                .asset_images
                .keys()
                .map(|key| key.width as usize * key.height as usize * 4)
                .sum();
        }
        let active_assets = Arc::clone(&self.active_asset_keys);
        let mut asset_drained = false;
        while let Ok((key, result)) = self.asset_decode_receiver.try_recv() {
            asset_drained = true;
            self.asset_decode_in_flight.remove(&key);
            // The job is finished; drop its cancellation handle so decoded
            // thumbnails do not accumulate tokens for the renderer lifetime.
            self.asset_decode_tokens.remove(&key);
            self.asset_decode_virtual_owners.remove(&key);
            let asset_key = key.asset.clone();
            match result {
                Ok(image) if active_assets.contains(&key.asset) => {
                    self.cache_asset_image(key, image)
                }
                Ok(_) => {}
                Err(_) if active_assets.contains(&key.asset) => {
                    self.asset_decode_failures.insert(key);
                }
                Err(_) => {}
            }
            self.invalidate_asset(&asset_key);
        }
        // A decode result frees one of the four pool slots, but the leaves
        // skipped by the first batch are retained as placeholder node scenes
        // and would never re-enter the paint arm to submit another job. Clear
        // those pending scenes and schedule a follow-up paint so the pool keeps
        // draining until every visible asset is decoded (or fails/caps out).
        if asset_drained
            && self.asset_decode_in_flight.len() < 4
            && self.invalidate_pending_asset_scene_caches(tree, usable_scale_factor(scale_factor))
        {
            self.scene_cache_valid = false;
            self.asset_only_invalidation = true;
            self.followup_redraw_requested = true;
        }
        active_assets
    }

    pub(super) fn invalidate_frame_interaction_metadata(&mut self) {
        self.painted_modal_paths.clear();
        self.button_bounds.clear();
        self.zoom_lod_hidden_details.clear();
        self.hover_action_bounds.clear();
        self.cursor_bounds.clear();
        self.card_bounds.clear();
        self.pending_scroll_snap.clear();
        self.pending_scroll_fling.clear();
        self.scroll_snap_specs.clear();
        self.scroll_fling_specs.clear();
        self.magnetic_snap_threshold = None;
        self.marquee_enabled = false;
        self.nudge_specs.clear();
        self.driven_scroll_values.clear();
        self.concentric_parents.clear();
        self.button_hit_index.invalidate();
        self.text_field_hit_index.invalidate();
        self.scroll_hit_index.invalidate();
        self.scroll_identity_index.invalidate();
        self.overlay_hit_index.invalidate();
        self.split_pane_hit_index.invalidate();
        self.split_pane_identity_index.invalidate();
        self.drag_source_hit_index.invalidate();
        self.drag_source_identity_index.invalidate();
        self.drop_target_hit_index.invalidate();
        self.drop_target_identity_index.invalidate();
        self.text_field_identity_index.invalidate();
        self.slider_hit_index.invalidate();
        self.color_picker_hit_index.invalidate();
        self.color_picker_identity_index.invalidate();
        self.date_picker_hit_index.invalidate();
        self.stepper_hit_index.invalidate();
        self.pagination_hit_index.invalidate();
        self.pagination_identity_index.invalidate();
        self.slider_identity_index.invalidate();
        self.select_hit_index.invalidate();
        self.select_identity_index.invalidate();
        self.selection_hit_index.invalidate();
        self.overlay_dismiss_bounds.clear();
        self.slider_bounds.clear();
        self.knob_specs.clear();
        self.pie_menu_bounds.clear();
        self.select_bounds.clear();
        self.context_menu_bounds.clear();
        self.palette_bounds.clear();
        self.font_picker_bounds.clear();
        self.gradient_picker_bounds.clear();
        self.curve_editor_bounds.clear();
        self.curve_preset_bounds.clear();
        self.selection_bounds.clear();
        self.table_cell_bounds.clear();
        self.table_column_resize_bounds.clear();
        self.split_pane_bounds.clear();
        self.drag_source_bounds.clear();
        self.drop_target_bounds.clear();
        self.gesture_surface_bounds.clear();
        self.backdrop_blur_bounds.clear();
        self.text_field_bounds.clear();
        self.focus_order.clear();
        self.scroll_bounds.clear();
        self.sync_groups.clear();
    }
}
