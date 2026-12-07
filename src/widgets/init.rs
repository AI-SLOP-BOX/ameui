use super::*;

impl Default for WidgetRenderer {
    fn default() -> Self {
        let (asset_decode_sender, asset_decode_receiver) = mpsc::channel();
        let asset_decode_pool = AssetDecodePool::new(4);
        // wasm32 has no OS font database. Seed cosmic-text with the bundled
        // fallback so shaping never panics with "no default font found".
        #[cfg(target_arch = "wasm32")]
        let mut font_system = {
            let mut fonts = FontSystem::new();
            fonts.db_mut().load_font_data(
                include_bytes!("../../tests/fixtures/fonts/FiraMono-Medium.ttf").to_vec(),
            );
            fonts
        };
        #[cfg(not(target_arch = "wasm32"))]
        let mut font_system = FontSystem::new();
        let preferred_sans = super::resolve_ui_font_family_in_cosmic(font_system.db());
        font_system.db_mut().set_sans_serif_family(preferred_sans);
        prune_unrenderable_colrv1_emoji_faces(&mut font_system);
        Self {
            theme: Theme::default(),
            font_family: None,
            font_profile: None,
            max_content_width: Some(1240.0),
            font_system,
            swash_cache: SwashCache::new(),
            gpu_glyph_cache: render::gpu_glyph::GpuGlyphCache::default(),
            gpu_glyph_text: false,
            parley_font_cx: parley::FontContext::default(),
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
            canvas_by_id: HashMap::new(), canvas_paint_transforms: Vec::new(),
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
            overlay_dismiss_bounds: Vec::new(),
            pending_overlay_dismiss: None,
            modal_focus_returns: Vec::new(),
            painted_modal_paths: Vec::new(),
            slider_bounds: Vec::new(),
            transform_markers: HashMap::new(),
            active_transform_drag: None,
            color_picker_bounds: Vec::new(),
            accordion_expanded: HashMap::new(),
            accordion_prop_expanded: HashMap::new(),
            stepper_bounds: Vec::new(),
            timeline_bounds: Vec::new(),
            active_timeline: None,
            last_timeline_press: None,
            date_picker_bounds: Vec::new(),
            accordion_bounds: Vec::new(),
            pagination_bounds: Vec::new(),
            select_bounds: Vec::new(),
            context_menu_bounds: Vec::new(),
            palette_bounds: Vec::new(),
            font_picker_bounds: Vec::new(),
            gradient_picker_bounds: Vec::new(),
            active_gradient_drag: None, gradient_selected_stop: HashMap::new(), curve_selected_point: HashMap::new(),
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
            canvas_bounds: Vec::new(),
            canvas_scene_cache: HashMap::new(),
            canvas_revision_cache: HashMap::new(),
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
            prev_dirty_frame_bounds: HashMap::new(),
            last_dirty_region: crate::dirty_region::DirtyRegion::default(),
            dirty_region_skipped_nodes: 0,
            adaptive_quality: quality::AdaptiveQuality::default(),
            a11y_last_announced: HashMap::new(),
            a11y_announcements: Vec::new(),
            layout_motion_enabled: false,
            drag_source_bounds: Vec::new(),
            drop_target_bounds: Vec::new(),
            gesture_surface_bounds: Vec::new(),
            backdrop_blur_bounds: Vec::new(),
            backdrop_blur_images: std::collections::HashMap::new(),
            backdrop_skip_pass: false,
            active_paint_override: None,
            external_file_drag: None,
            keyboard_drag: None,
            open_select: None,
            open_context_menu: None,
            select_menu_scroll: 0,
            text_field_bounds: Vec::new(),
            focus_order: Vec::new(),
            scroll_bounds: Vec::new(),
            sync_groups: Vec::new(), pending_sync_offsets: HashMap::new(),
            pending_virtual_navigation: None,
            active_clips: Vec::new(),
            inspector_enabled: false,
            accessibility_enabled: false,
            inspector_nodes: Vec::new(),
            inspector_pointer: None,
            paint_transform: Affine::IDENTITY,
            last_frame_stages: FrameStages::default(),
            pointer_position: None,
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
            text_buffer_clock: 0,
            text_images: HashMap::new(),
            text_image_cache_bytes: 0,
            text_image_recency: HashMap::new(),
            text_image_clock: 0,
            focused_text_field: None,
            caret_visible: true,
            focused_button: None,
            focused_slider: None,
            focused_canvas_item: None,
            canvas_item_a11y_targets: HashMap::new(),
            host_text_undo_enabled: false,
            pending_text_undo_requests: Vec::new(),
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
            virtual_leading_nodes: HashMap::new(),
            virtual_trailing_nodes: HashMap::new(),
            layout_tree: LayoutTree::new(),
            layout_tree_valid: true,
            layout_shell: None,
            layout_root: None,
            cached_scene: Scene::new(),
            scene_cache_valid: false,
            last_painted_tree: None,
            last_painted_viewport: None,
            last_painted_scale_bits: None,
            last_painted_theme: None,
            svg_rasterizer: SvgRasterizer::default(),
            image_decoder: ImageDecoder::default(),
            active_animated_images: false, active_time_animations: std::cell::Cell::new(false), painted_effect_media_bounds: HashMap::new(),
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
            node_scene_recency: HashMap::new(),
            node_scene_clock: 0,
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
            center_text_ink: false,
            high_contrast: false,
            full_bleed: false,
            scroll_physics: crate::platform::ScrollPhysics::current().normalized(),
            selection_anchors: HashMap::new(),
            scroll_anchors: HashMap::new(),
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
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn is_full_bleed(&self) -> bool {
        self.full_bleed
    }

    pub(crate) fn clear_hit_bounds_for_modal(&mut self) {
        self.canvas_bounds.clear();
        self.canvas_paint_transforms.clear();
        self.canvas_by_id.clear();
        self.canvas_hit_index.invalidate();
        self.button_bounds.clear();
        self.card_bounds.clear();
        self.hover_action_bounds.clear();
        self.cursor_bounds.clear();
        self.slider_bounds.clear();
        self.color_picker_bounds.clear();
        self.stepper_bounds.clear();
        self.timeline_bounds.clear();
        self.date_picker_bounds.clear();
        self.accordion_bounds.clear();
        self.pagination_bounds.clear();
        self.select_bounds.clear();
        self.open_select = None;
        self.context_menu_bounds.clear();
        self.open_context_menu = None;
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
        self.transform_markers.clear();
        self.text_field_bounds.clear();
        self.focus_order.clear();
        self.scroll_bounds.clear();
        self.overlay_dismiss_bounds.clear();
        self.button_hit_index.invalidate();
        self.text_field_hit_index.invalidate();
        self.scroll_hit_index.invalidate();
        self.overlay_hit_index.invalidate();
        self.split_pane_hit_index.invalidate();
        self.drag_source_hit_index.invalidate();
        self.drop_target_hit_index.invalidate();
        self.inspector_hit_index.invalidate();
        self.slider_hit_index.invalidate();
        self.date_picker_hit_index.invalidate();
        self.stepper_hit_index.invalidate();
        self.pagination_hit_index.invalidate();
        self.color_picker_hit_index.invalidate();
        self.select_hit_index.invalidate();
        self.selection_hit_index.invalidate();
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
            }
            self.invalidate_paint_cache();
        }
    }
    /// Whether reduced motion is honoured.
    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Opt in to REQ-358's rect interpolation: retained-node position changes
    /// between consecutive draws ease in over a short interval rather than
    /// snap. Layout always resolves to the final configuration; the tween
    /// only offsets paint traversal. Hit-testing, clips and layout remain
    /// anchored to the final rectangle. Exit (REQ-357) is not implemented;
    /// disappearing nodes vanish immediately. Defaults to off.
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

    pub(crate) fn cursor_icon_at(&mut self, x: f64, y: f64) -> winit::window::CursorIcon {
        if let Some(identity) = &self.active_split_pane
            && let Some(index) = self.split_pane_identity_index.index_of(
                self.split_pane_bounds.len(),
                |index| self.split_pane_bounds[index].identity.clone(),
                identity,
            )
            && let Some(bounds) = self.split_pane_bounds.get(index)
        {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        if self.active_scrollbar.is_some() {
            return winit::window::CursorIcon::Default;
        }
        if self.active_slider.is_some() || self.active_table_column_drag.is_some() {
            return winit::window::CursorIcon::EwResize;
        }
        if self.pointer_drag_active() {
            return winit::window::CursorIcon::Grabbing;
        }
        if self.select_menu_contains(x, y) {
            return winit::window::CursorIcon::Pointer;
        }
        if self.scrollbar_hovered_at(x, y) {
            return winit::window::CursorIcon::Default;
        }
        if self.table_column_resize_bounds.iter().rev().any(|bounds| {
            let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
            let edge = f64::from(bounds.x + bounds.width);
            (rect_x - edge).abs() <= 5.0
                && rect_y >= f64::from(bounds.y)
                && rect_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        }) {
            return winit::window::CursorIcon::EwResize;
        }
        let split = self
            .split_pane_hit_index
            .candidates(
                self.split_pane_bounds.len(),
                |index| {
                    let bounds = &self.split_pane_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y));
        if let Some(bounds) = split {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        let text_field_indices: Vec<usize> = if self
            .text_field_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.text_field_bounds.len()).collect()
        } else {
            self.text_field_hit_index
                .candidates(
                    self.text_field_bounds.len(),
                    |index| {
                        let bounds = &self.text_field_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let text_field_hovered = text_field_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .any(|bounds| (bounds.editable || !bounds.password) && contains_field(bounds, x, y));
        if text_field_hovered {
            return winit::window::CursorIcon::Text;
        }
        let button_hovered = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains(bounds, x, y));
        let select_indices: Vec<usize> = if self
            .select_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.select_bounds.len()).collect()
        } else {
            self.select_hit_index
                .candidates(
                    self.select_bounds.len(),
                    |index| {
                        let bounds = &self.select_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let select_hovered = select_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.select_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains_select(bounds, x, y));
        let slider_hovered = self
            .slider_bounds
            .iter()
            .rev()
            .any(|bounds| !bounds.disabled && contains_slider(bounds, x, y));
        if slider_hovered {
            return winit::window::CursorIcon::EwResize;
        }
        let selection_hovered = self
            .selection_bounds
            .iter()
            .rev()
            .any(|bounds| contains_selection(bounds, x, y));
        let stepper_hovered = self
            .stepper_bounds
            .iter()
            .rev()
            .any(|bounds| !bounds.disabled && contains_stepper(bounds, x, y));
        let pagination_hovered = self
            .pagination_bounds
            .iter()
            .rev()
            .any(|bounds| contains_pagination(bounds, x, y));
        if button_hovered || select_hovered || selection_hovered || stepper_hovered || pagination_hovered {
            return winit::window::CursorIcon::Pointer;
        }
        winit::window::CursorIcon::Default
    }



    /// Find current rendered bounds for a captured canvas identifier.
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
    #[allow(dead_code)] // host-facing drag-undo session accessor
    pub(crate) fn slider_undo_session(
        &self,
        id: crate::view::ViewId,
    ) -> Option<&crate::undo_coalesce::DragUndoSession<f32>> {
        self.slider_undo.get(&id.0)
    }

    #[allow(dead_code)] // host-facing drag-undo session accessor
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
        self.max_content_width = max_width.filter(|width| width.is_finite() && *width > 0.0);
    }

    /// Set a custom font family for built-in widgets. Passing `None` restores the system default.
    pub fn set_font_family(&mut self, font_family: Option<impl Into<String>>) {
        let new_font = font_family.map(Into::into);
        if self.font_family != new_font {
            self.font_family = new_font;
            self.text_measurements.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.text_images.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
    }

    /// Set script-specific family and visual height rules for text shaping.
    pub fn set_font_profile(&mut self, profile: Option<&crate::font::FontProfile>) {
        let profile = profile.cloned();
        if self.font_profile != profile {
            self.font_profile = profile;
            self.text_measurements.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.text_images.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
    }

    /// Register an app-owned TTF/OTF file in this renderer's font database.
    /// Layout and raster caches are cleared because the new face can change
    /// both glyph selection and measured text dimensions.
    pub fn load_font_data(&mut self, data: &[u8]) -> Result<usize, String> {
        if data.is_empty() {
            return Err("font data is empty".to_owned());
        }
        let before = self.font_system.db().faces().count();
        self.font_system.db_mut().load_font_data(data.to_vec());
        let font_infos = self
            .parley_font_cx
            .collection
            .register_fonts(data.to_vec().into(), None);
        let loaded = self.font_system.db().faces().count().saturating_sub(before);
        if loaded == 0 && font_infos.is_empty() {
            return Err("font data contains no readable font faces".to_owned());
        }
        self.text_measurements.clear();
        self.text_measurement_order.clear();
        self.text_measurement_cache_bytes = 0;
        self.text_buffers.clear();
        self.text_buffer_recency.clear();
        self.text_images.clear();
        self.text_image_recency.clear();
        self.text_image_cache_bytes = 0;
        // New faces can re-map an existing family name, so the Vello face
        // cache must not outlive the font database it was built from.
        self.gpu_glyph_cache.clear();
        self.invalidate_paint_cache();
        Ok(loaded)
    }

    /// Returns the text attributes using the configured font family.
    pub fn font_attrs(&self) -> Attrs<'_> {
        ui_font_attrs_with(self.font_family.as_deref())
    }

    /// Invalidates the retained widget display list after input or state changes.
    pub fn invalidate_paint_cache(&mut self) {
        self.scene_cache_valid = false;
        self.asset_only_invalidation = false;
    }
}

fn prune_unrenderable_colrv1_emoji_faces(font_system: &mut FontSystem) {
    let mut colrv1_ids = Vec::new();
    let mut has_other_emoji = false;
    for face in font_system.db().faces() {
        let is_colrv1 = match &face.source {
            cosmic_text::fontdb::Source::File(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.contains("COLRv1")),
            _ => false,
        };
        if is_colrv1 {
            colrv1_ids.push(face.id);
        } else if face
            .families
            .iter()
            .any(|(name, _)| name.contains("Emoji") || name.contains("emoji"))
        {
            has_other_emoji = true;
        }
    }
    if has_other_emoji {
        for id in colrv1_ids {
            font_system.db_mut().remove_face(id);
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
}
