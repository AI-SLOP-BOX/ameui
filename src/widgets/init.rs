#[path = "init/font_setup.rs"]
mod font_setup;
#[path = "init/hit_and_cursor.rs"]
mod hit_and_cursor;

use super::*;

impl Default for WidgetRenderer {
    fn default() -> Self {
        let (asset_decode_sender, asset_decode_receiver) = mpsc::channel();
        let asset_decode_pool = AssetDecodePool::new(4);
        let mut parley_font_cx = parley::FontContext::default();
        crate::parley_raster::seed_fallback_font_if_empty(&mut parley_font_cx);
        let _preferred_sans =
            crate::parley_raster::configure_priority_fallbacks(&mut parley_font_cx);
        Self {
            theme: Theme::default(),
            font_family: None,
            font_profile: None,
            max_content_width: Some(1240.0),
            scale_cx: swash::scale::ScaleContext::new(),
            gpu_glyph_cache: render::gpu_glyph::GpuGlyphCache::default(),
            gpu_glyph_text: false,
            parley_font_cx,
            parley_layout_cx: parley::LayoutContext::new(),
            button_bounds: Vec::new(),
            card_bounds: Vec::new(),
            concentric_parents: Vec::new(),
            button_hit_index: ButtonHitIndex::default(),
            text_field_hit_index: RectHitIndex::default(),
            scroll_hit_index: RectHitIndex::default(),
            overlay_hit_index: RectHitIndex::default(),
            split_pane_hit_index: RectHitIndex::default(),
            split_pane_identity_index: IdentityIndex::default(),
            scroll_identity_index: IdentityIndex::default(),
            drag_source_hit_index: RectHitIndex::default(),
            drag_source_identity_index: IdentityIndex::default(),
            drop_target_hit_index: RectHitIndex::default(),
            drop_target_identity_index: IdentityIndex::default(),
            text_field_identity_index: IdentityIndex::default(),
            inspector_hit_index: RectHitIndex::default(),
            canvas_hit_index: RectHitIndex::default(),
            canvas_by_id: HashMap::new(),
            canvas_paint_transforms: Vec::new(),
            slider_hit_index: RectHitIndex::default(),
            slider_identity_index: IdentityIndex::default(),
            date_picker_hit_index: RectHitIndex::default(),
            stepper_hit_index: RectHitIndex::default(),
            pagination_hit_index: RectHitIndex::default(),
            pagination_identity_index: IdentityIndex::default(),
            color_picker_hit_index: RectHitIndex::default(),
            color_picker_identity_index: IdentityIndex::default(),
            select_hit_index: RectHitIndex::default(),
            select_identity_index: IdentityIndex::default(),
            selection_hit_index: RectHitIndex::default(),
            hovered_button_identities: HashSet::new(),
            hovered_card: None,
            hover_action_bounds: Vec::new(),
            cursor_bounds: Vec::new(),
            active_hover_actions: HashMap::new(),
            pending_hover_actions: Vec::new(),
            card_hover_tweens: HashMap::new(),
            control_hover_tweens: HashMap::new(),
            control_press_tweens: HashMap::new(),
            control_value_tweens: HashMap::new(),
            select_popover_opened_at: None,
            context_popover_opened_at: None,
            overlay_transition_states: HashMap::new(),
            button_state_motions: HashMap::new(),
            switch_thumb_motions: HashMap::new(),
            tab_indicator_motions: HashMap::new(),
            hovered_rating_values: HashMap::new(),
            rating_drag_group: None,
            rating_drag_value: None,
            slider_fine_scrub: false,
            drag_value_state: crate::widgets::control_interactions::CompactScrubState::default(),
            leading_icon_by_identity: HashMap::new(),
            machines: crate::interaction_fsm::InteractionMachines::default(),
            tooltip_warmup: None,
            painted_tooltip_rect_value: None,
            dynamic_canvas_tooltip: None,
            overlay_dismiss_bounds: Vec::new(),
            pending_overlay_dismiss: None,
            modal_focus_returns: Vec::new(),
            painted_modal_paths: Vec::new(),
            slider_bounds: Vec::new(),
            knob_specs: HashMap::new(),
            active_knob: None,
            pie_menu_bounds: Vec::new(),
            active_pie_menu: None,
            transform_markers: HashMap::new(),
            active_transform_drag: None,
            color_picker_bounds: Vec::new(),
            accordion_expanded: HashMap::new(),
            accordion_prop_expanded: HashMap::new(),
            stepper_bounds: Vec::new(),
            timeline_bounds: Vec::new(),
            active_timeline: None,
            deck_switcher_states: HashMap::new(),
            deck_switcher_bounds: Vec::new(),
            deck_source_indices: HashMap::new(),
            deck_source_counts: HashMap::new(),
            deck_animation_clock: HashMap::new(),
            active_deck_drag: None,
            auto_hide_target: 0.0,
            auto_hide_progress: 0.0,
            auto_hide_last_tick: None,
            bottom_sheet_states: HashMap::new(),
            bottom_sheet_bounds: Vec::new(),
            bottom_sheet_ticks: HashMap::new(),
            active_bottom_sheet: None,
            bottom_sheet_pointer_samples: Vec::new(),
            deck_pointer_samples: Vec::new(),
            last_timeline_press: None,
            date_picker_bounds: Vec::new(),
            date_picker_bound_months: HashMap::new(),
            accordion_bounds: Vec::new(),
            pagination_bounds: Vec::new(),
            select_bounds: Vec::new(),
            context_menu_bounds: Vec::new(),
            palette_bounds: Vec::new(),
            font_picker_bounds: Vec::new(),
            gradient_picker_bounds: Vec::new(),
            active_gradient_drag: None,
            gradient_selected_stop: HashMap::new(),
            curve_selected_point: HashMap::new(),
            curve_editor_bounds: Vec::new(),
            curve_preset_bounds: Vec::new(),
            active_curve_drag: None,
            font_picker_cache: None,
            select_search_query: String::new(),
            select_search_preedit: String::new(),
            select_menu_cursor: 0,
            active_palette: None,
            palette_preedit: String::new(),
            virtual_row_heights: HashMap::new(),
            virtual_item_widths: HashMap::new(),
            virtual_measure_signatures: HashMap::new(),
            canvas_bounds: Vec::new(),
            native_surfaces: Vec::new(),
            canvas_scene_cache: HashMap::new(),
            canvas_revision_cache: HashMap::new(),
            canvas_frame_dirty_cache: HashMap::new(),
            canvas_scenes_reused: 0,
            selection_bounds: Vec::new(),
            row_reorder: None,
            table_cell_bounds: Vec::new(),
            table_virtual_list_paths: HashSet::new(),
            table_cell_paths: HashSet::new(),
            table_cell_row_heights: HashMap::new(),
            table_column_resize_bounds: Vec::new(),
            split_pane_bounds: Vec::new(),
            active_split_pane: None,
            split_pane_drag_origin: None,
            split_pane_flick_samples: Vec::new(),
            split_pane_flick_velocity: None,
            drag_release_samples: Vec::new(),
            drag_release_source: None,
            drag_release_stretch: None,
            active_table_column_drag: None,
            split_pane_tweens: HashMap::new(),
            opacity_tweens: HashMap::new(),
            scale_tweens: HashMap::new(),
            frame_tweens: HashMap::new(),
            presence_enabled: false,
            presence_records: Vec::new(),
            reentry_records: HashMap::new(),
            global_toasts: Vec::new(),
            notification_history: std::collections::VecDeque::with_capacity(30),
            notification_next_id: 1,
            notification_center_open: false,
            notification_panel_focus: None,
            notification_panel_focusables: Vec::new(),
            notification_toggle_bounds: None,
            notification_clear_all_bounds: None,
            notification_dismiss_bounds: Vec::new(),
            notification_dismiss_ids: Vec::new(),
            notification_retry_bounds: Vec::new(),
            notification_cancel_bounds: Vec::new(),
            notification_chip_bounds: Vec::new(),
            notification_tone_filter: 0b1111,
            notification_ack_all_bounds: None,
            layout_motion_tweens: HashMap::new(),
            vanished_motion_tweens: HashMap::new(),
            previous_layout_bounds: HashMap::new(),
            last_dirty_region: crate::dirty_region::DirtyRegion::default(),
            dirty_region_skipped_nodes: 0,
            last_frame_reused_scene: false,
            adaptive_quality: quality::AdaptiveQuality::default(),
            a11y_last_announced: HashMap::new(),
            a11y_announcements: Vec::new(),
            layout_motion_enabled: true,
            drag_source_bounds: Vec::new(),
            drop_target_bounds: Vec::new(),
            gesture_surface_bounds: Vec::new(),
            backdrop_blur_bounds: Vec::new(),
            backdrop_blur_images: std::collections::HashMap::new(),
            liquid_glass_backdrops: std::collections::HashMap::new(),
            glass_swell_springs: std::collections::HashMap::new(),
            backdrop_skip_pass: false,
            active_paint_override: None,
            text_reflow: None,
            external_file_drag: None,
            keyboard_drag: None,
            open_select: None,
            open_context_menu: None,
            select_menu_scroll: 0,
            text_field_bounds: Vec::new(),
            autofocused_fields: HashSet::new(),
            autofocused_palettes: HashSet::new(),
            focus_order: Vec::new(),
            pending_scroll_snap: Vec::new(),
            pending_scroll_fling: Vec::new(),
            scroll_snap_specs: HashMap::new(),
            scroll_fling_specs: HashMap::new(),
            magnetic_snap_threshold: None,
            marquee_enabled: false,
            nudge_specs: HashMap::new(),
            caret_motion_duration_stack: Vec::new(),
            driven_scroll_values: HashMap::new(),
            feel_stagger_started: HashMap::new(),
            feel_text_stagger_started: HashMap::new(),
            active_text_stagger: None,
            last_stagger_progress: Vec::new(),
            last_text_stagger_revealed: 0,
            last_rolling_number_text: None,
            rolling_number_started: HashMap::new(),
            virtual_item_base: None,
            current_virtual_item: None,
            asset_decode_virtual_owners: HashMap::new(),
            active_snap_guides: Vec::new(),
            marquee_drag: None,
            scroll_bounds: Vec::new(),
            active_touch_scroll_text_area: None,
            active_touch_scroll_chain: None,
            sync_groups: Vec::new(),
            pending_sync_offsets: HashMap::new(),
            active_clips: Vec::new(),
            inspector_enabled: false,
            accessibility_enabled: false,
            inspector_nodes: Vec::new(),
            inspector_pointer: None,
            paint_transform: Affine::IDENTITY,
            last_frame_stages: FrameStages::default(),
            pointer_position: None,
            hover_pointer_sample: None,
            drag_activation_threshold: crate::drag_machine::DragMachine::ACTIVATION_THRESHOLD,
            tactile_pointer_down: false,
            tactile_press: HashMap::new(),
            tactile_ripples: HashMap::new(),
            tactile_drags: HashMap::new(),
            inspector_hovered: None,
            inspector_selected: None,
            inspector_scroll: 0,
            inspector_panel: None,
            inspector_visible_rows: Vec::new(),
            active_scroll_paths: Vec::new(),
            scale_factor: 1.0,
            hero_driver: crate::widgets::hero_driver::HeroDriverState::default(),
            zoom_lod_scale: 1.0,
            zoom_lod_hidden_details: Vec::new(),
            viewport_insets: crate::view::EdgeInsets::default(),
            followup_redraw_requested: false,
            text_wrap_width: 1.0,
            text_measurements: HashMap::new(),
            text_measurement_order: VecDeque::new(),
            text_measurement_cache_bytes: 0,
            text_buffers: HashMap::new(),
            text_buffer_recency: HashMap::new(),
            text_buffer_evict_heap: std::collections::BinaryHeap::new(),
            text_buffer_clock: 0,
            text_images: HashMap::new(),
            text_image_cache_bytes: 0,
            text_image_recency: HashMap::new(),
            text_image_clock: 0,
            focused_text_field: None,
            caret_visible: true,
            active_text_overlay_scene: Scene::new(),
            last_focused_caret_overlay: None,
            active_text_overlay_clip_rect: None,
            active_text_covering_rects: Vec::new(),
            focused_button: None,
            focused_slider: None,
            focused_canvas_item: None,
            canvas_item_a11y_targets: HashMap::new(),
            host_text_undo_enabled: false,
            pending_text_undo_requests: Vec::new(),
            pending_text_edit_records: Vec::new(),
            text_direction: crate::rtl_layout::TextDirection::Ltr,
            focused_timeline: None,
            focused_split_pane: None,
            focused_drag_source: None,
            focused_pagination: None,
            type_ahead: crate::type_ahead::TypeAhead::new(),
            active_slider: None,
            slider_scrub: crate::gesture_scrub::ScrubState::with_defaults(),
            slider_drag_origin: None,
            slider_undo: HashMap::new(),
            active_color_picker: None,
            layout_nodes: HashMap::new(),
            baseline_offsets: HashMap::new(),
            retained_layout_nodes: HashMap::new(),
            layout_walk_generation: 0,
            virtual_ranges: HashMap::new(),
            last_virtual_ranges: HashMap::new(),
            requested_virtual_ranges: HashMap::new(),
            virtual_content_nodes: HashMap::new(),
            virtual_grid_nodes: HashMap::new(),
            virtual_leading_nodes: HashMap::new(),
            virtual_trailing_nodes: HashMap::new(),
            layout_tree: LayoutTree::new(),
            layout_tree_valid: true,
            layout_shell: None,
            layout_root: None,
            cached_scene: Scene::new(),
            scene_cache_valid: false,
            prologue_cache_valid: false,
            tree_generation: 0,
            tree_metadata_valid: false,
            tree_has_canvas: false,
            tree_has_virtual_lists: false,
            tree_has_accordions: false,
            cached_declarative_effects: Vec::new(),
            cached_declarative_media: Vec::new(),
            last_painted_tree: None,
            last_painted_viewport: None,
            last_painted_scale_bits: None,
            last_painted_theme: None,
            design_tokens: None,
            property_transitions: HashMap::new(),
            svg_rasterizer: SvgRasterizer::default(),
            image_decoder: ImageDecoder::default(),
            active_animated_images: false,
            active_time_animations: std::cell::Cell::new(false),
            painted_effect_media_bounds: HashMap::new(),
            requested_assets: HashSet::new(),
            pending_asset_requests: Vec::new(),
            asset_decode_sender,
            asset_decode_receiver,
            asset_decode_pool,
            asset_images: HashMap::new(),
            asset_image_order: VecDeque::new(),
            asset_image_bytes: 0,
            asset_decode_in_flight: HashSet::new(),
            asset_decode_tokens: HashMap::new(),
            asset_decode_failures: HashSet::new(),
            cacheable_scene_paths: HashSet::new(),
            active_asset_keys: Arc::new(HashSet::new()),
            node_scene_cache: HashMap::new(),
            node_scene_clock: 0,
            scene_cache_epoch: 0,
            #[cfg(test)]
            retained_scene_hits: 0,
            asset_only_invalidation: false,
            preserve_interaction_metadata: false,
            paint_depth: 0,
            active_scrollbar: None,
            last_scroll_event: None,
            scroll_axis_lock: None,
            last_drag_autoscroll_tick: None,
            last_animation_tick: None,
            magnify_targets: HashMap::new(),
            magnify_state: HashMap::new(),
            animation_time_override: None,
            reduced_motion: false,
            gpu_text_decoration: None,
            gpu_shader_hook: None,
            center_text_ink: false,
            high_contrast: false,
            full_bleed: false,
            scroll_physics: crate::platform::ScrollPhysics::current().normalized(),
            selection_anchors: HashMap::new(),
            scroll_anchors: HashMap::new(),
            retained_tree: crate::retained_tree::RetainedTree::new(),
            current_paint_retained_node: None,
            pipeline_guard: crate::retained_tree::FramePipelineGuard::new(),
            last_reconcile_stats: crate::retained_tree::ReconcileStats::default(),
            repaint_boundary_stats: RepaintBoundaryStats::default(),
        }
    }
}

/// Upper bound on cached canvas scenes so hostile trees cannot balloon memory.
pub(crate) const MAX_CACHED_CANVAS_SCENES: usize = 64;

/// A canvas dispatch that never draws and always reports dirty, used by the
/// no-canvas entry point.
pub(crate) struct NoCanvasDispatch;

impl crate::app::CanvasSlotDispatch for NoCanvasDispatch {
    fn draw(&mut self, _: &str, _: &mut vello::Scene, _: crate::app::CanvasBounds) {}
}

impl WidgetRenderer {
    pub fn set_full_bleed(&mut self, full_bleed: bool) {
        if self.full_bleed != full_bleed {
            self.full_bleed = full_bleed;
            // The mode changes available layout bounds and paint origin; a
            // retained layout from the previous mode would preserve stale
            // offsets until some unrelated resize or tree change occurs.
            self.layout_tree_valid = false;
            self.layout_motion_tweens.clear();
            self.vanished_motion_tweens.clear();
            self.previous_layout_bounds.clear();
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn set_viewport_insets(&mut self, insets: crate::view::EdgeInsets) {
        let insets = crate::view::EdgeInsets {
            top: insets.top.min(32768),
            right: insets.right.min(32768),
            bottom: insets.bottom.min(32768),
            left: insets.left.min(32768),
        };
        if self.viewport_insets != insets {
            self.viewport_insets = insets;
            self.last_painted_viewport = None;
            self.layout_tree_valid = false;
            self.invalidate_paint_cache();
        }
    }

    /// Accessibility-driven reduced motion: when set, every explicit `.ame`
    /// animation collapses to its end state immediately and
    /// `has_active_animations` reports false, so hosts can skip redraw-loops.
    /// Accessibility: High Contrast Mode adaptation. The
    /// renderer paints a heavier focus ring and thicker borders when set;
    /// `accessibility { high_contrast: true }` in `.ame` opts in app-wide,
    /// and `crate::platform::detect_os_high_contrast()` additionally ORs
    /// the OS-level high-contrast preference detected via Xsettings
    /// (Linux/Freedesktop/GTK), `kdeglobals Contrast=` (Plasma) or the
    /// Windows Accessibility registry flag.
    pub fn set_high_contrast(&mut self, enabled: bool) {
        if self.high_contrast != enabled {
            self.high_contrast = enabled;
            self.invalidate_paint_cache();
        }
    }
    /// Whether high-contrast rendering is active.
    pub fn high_contrast(&self) -> bool {
        self.high_contrast
    }

    pub fn set_reduced_motion(&mut self, enabled: bool) {
        if self.reduced_motion != enabled {
            self.reduced_motion = enabled;
            if enabled {
                self.layout_motion_tweens.clear();
                self.vanished_motion_tweens.clear();
                self.presence_records.clear();
                self.reentry_records.clear();
                self.split_pane_tweens.clear();
                self.opacity_tweens.clear();
                self.scale_tweens.clear();
                self.frame_tweens.clear();
                self.card_hover_tweens.clear();
                self.control_hover_tweens.clear();
                self.control_press_tweens.clear();
                self.control_value_tweens.clear();
                self.property_transitions.clear();
            }
            self.invalidate_paint_cache();
        }
    }
    /// Whether reduced motion is honoured.
    pub fn set_text_direction(&mut self, direction: crate::rtl_layout::TextDirection) {
        if self.text_direction != direction {
            self.text_direction = direction;
            self.invalidate_paint_cache();
        }
    }

    /// Layout direction currently active on this renderer.
    pub fn text_direction(&self) -> crate::rtl_layout::TextDirection {
        self.text_direction
    }

    /// Taffy direction matching [`Self::text_direction`].
    pub(crate) fn layout_direction(&self) -> taffy::Direction {
        if self.text_direction.is_rtl() {
            taffy::Direction::Rtl
        } else {
            taffy::Direction::Ltr
        }
    }

    /// Physical edge a logical inline edge resolves to under this renderer's
    /// direction. Layout, paint and hit testing all go through this mapping.
    pub(crate) fn physical_edge(
        &self,
        logical: crate::rtl_layout::LogicalEdge,
    ) -> crate::rtl_layout::PhysicalEdge {
        crate::rtl_layout::resolve_edge(logical, self.text_direction)
    }

    /// Physical x coordinate of a logical inline edge of a rectangle.
    pub(crate) fn logical_edge_x(
        &self,
        x: f32,
        width: f32,
        logical: crate::rtl_layout::LogicalEdge,
    ) -> f32 {
        let rect = crate::layout_direction_bridge::Rect::new(x, 0.0, width, 0.0);
        crate::layout_direction_bridge::DirectionalLayout::new(self.text_direction, rect)
            .edge_coordinate(self.physical_edge(logical))
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Opt in to REQ-358's rect interpolation: retained-node position changes
    /// between consecutive draws ease in over a short interval rather than
    /// snap. Layout always resolves to the final configuration; the tween
    /// only offsets paint traversal. Hit-testing, clips and layout remain
    /// anchored to the final rectangle. Exit transitions (REQ-357) are
    /// controlled via `set_presence_enabled` and `AnimatedVisibility` markers,
    /// and respect `reduced_motion()`. Defaults to off.
    pub fn set_layout_motion_interpolation(&mut self, enabled: bool) {
        if self.layout_motion_enabled != enabled {
            self.layout_motion_enabled = enabled;
            self.invalidate_paint_cache();
        }
    }
    /// Whether layout-motion interpolation is on.
    pub fn layout_motion_interpolation(&self) -> bool {
        self.layout_motion_enabled
    }

    pub(crate) fn take_followup_redraw_request(&mut self) -> bool {
        std::mem::take(&mut self.followup_redraw_requested)
    }

    /// Find current rendered bounds for a captured canvas identifier.
    /// Current logical-pixel bounds of every painted `NativeSurface` slot.
    pub fn native_surface_bounds(&self) -> Vec<(String, crate::app::NativeSurfaceBounds)> {
        self.native_surfaces
            .iter()
            .map(|record| (record.surface_id.clone(), record.bounds))
            .collect()
    }

    pub fn canvas_bounds(&self, canvas_id: &str) -> Option<crate::app::CanvasBounds> {
        let index = *self.canvas_by_id.get(canvas_id)?;
        self.canvas_bounds.get(index).map(|(_, bounds)| *bounds)
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// REQ-709: opt into vector-outline text. Native hosts enable this for
    /// crisp HiDPI glyphs; headless harnesses keep the CPU raster so
    /// `text_raster_rgba()` and the offscreen pixel pins stay meaningful.
    pub fn set_gpu_glyph_text(&mut self, enabled: bool) {
        self.gpu_glyph_text = enabled;
    }

    /// Whether plain text currently paints through `draw_glyphs`.
    pub fn gpu_glyph_text_enabled(&self) -> bool {
        self.gpu_glyph_text
    }

    /// REQ-462: coalesced undo session backing one slider/DragValue control.
    /// Hosts can read `undo_len()` / `undo()` from the returned session's
    /// history to treat a whole drag as one undo step.
    #[cfg(test)] // host-facing drag-undo session accessor
    pub(crate) fn slider_undo_session(
        &self,
        id: crate::view::ViewId,
    ) -> Option<&crate::undo_coalesce::DragUndoSession<f32>> {
        self.slider_undo.get(&id.0)
    }

    #[cfg(test)] // host-facing drag-undo session accessor
    pub(crate) fn slider_undo_session_mut(
        &mut self,
        id: crate::view::ViewId,
    ) -> Option<&mut crate::undo_coalesce::DragUndoSession<f32>> {
        self.slider_undo.get_mut(&id.0)
    }

    /// Set the app's scroll feel. Values are bounded to safe runtime ranges.
    pub fn set_scroll_physics(&mut self, physics: crate::platform::ScrollPhysics) {
        self.scroll_physics = physics.normalized();
    }

    /// Set the centered content width cap. `None` lets desktop workspaces use
    /// every available logical pixel in the native window.
    pub fn set_max_content_width(&mut self, max_width: Option<f32>) {
        let next = max_width.filter(|width| width.is_finite() && *width > 0.0);
        if self.max_content_width != next {
            self.max_content_width = next;
            self.layout_tree_valid = false;
            self.invalidate_paint_cache();
        }
    }

    /// Invalidates the retained widget display list after input or state changes.
    pub fn invalidate_paint_cache(&mut self) {
        self.scene_cache_valid = false;
        self.asset_only_invalidation = false;
        self.retained_tree.invalidate_all_repaint_boundaries();
        // Clearing node_scene_cache prevents `static { ... }` subtrees from
        // replaying stale hover/press/focus visuals after interaction state changes (#727).
        self.node_scene_cache.clear();
    }

    /// Clears cached canvas scenes recorded with a no-op headless dispatcher so
    /// the next real render (e.g. `capture_snapshot`) invokes `draw_canvas`.
    pub(crate) fn invalidate_headless_canvas_cache(&mut self) {
        if !self.canvas_bounds.is_empty() {
            self.canvas_scene_cache.clear();
            self.canvas_revision_cache.clear();
            self.invalidate_paint_cache();
        }
    }
}

#[cfg(test)]
mod gpu_text_toggle_tests {
    use super::*;

    /// REQ-709: vector-outline text is opt-in, so a headless renderer keeps the
    /// CPU raster that `text_raster_rgba()` and the offscreen pins read back.
    #[test]
    fn gpu_glyph_text_is_opt_in() {
        let mut renderer = WidgetRenderer::new();
        assert!(!renderer.gpu_glyph_text_enabled());
        renderer.set_gpu_glyph_text(true);
        assert!(renderer.gpu_glyph_text_enabled());
    }

    #[test]
    fn invalidate_paint_cache_clears_node_scene_cache() {
        let mut renderer = WidgetRenderer::new();
        let node = crate::view::View::Text("btn".to_owned())
            .build()
            .expect("tree builds")
            .tree
            .root;
        let path = node.identity.clone();
        renderer.node_scene_cache.insert(
            path.clone(),
            NodeSceneCacheEntry {
                last_used: 1,
                tree_generation: 0,
                node,
                parent_origin: (0, 0),
                layout_location: (0, 0),
                size: (0, 0),
                theme: Theme::light(),
                scale_bits: 1.0f32.to_bits(),
                estimated_bytes: 0,
                pinned_epoch: 0,
                scene: Scene::new(),
            },
        );
        assert!(renderer.node_scene_cache.contains_key(&path));
        renderer.invalidate_paint_cache();
        assert!(
            renderer.node_scene_cache.is_empty(),
            "invalidate_paint_cache must clear node_scene_cache so interactive state updates repaint"
        );
    }

    #[test]
    fn set_viewport_insets_invalidates_layout_tree() {
        let mut renderer = WidgetRenderer::new();
        renderer.layout_tree_valid = true;
        renderer.set_viewport_insets(crate::view::EdgeInsets {
            top: 24,
            right: 0,
            bottom: 16,
            left: 0,
        });
        assert!(!renderer.layout_tree_valid);
    }
}
