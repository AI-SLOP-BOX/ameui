use super::*;

impl WidgetRenderer {
    /// Drops colorized text rasters and glyph artifacts when the palette changes.
    /// Text buffers and measurements remain reusable because they contain layout,
    /// not theme-colored pixels.
    pub(super) fn clear_theme_sensitive_text_caches(&mut self) {
        self.text_images.clear();
        self.text_image_recency.clear();
        self.text_image_cache_bytes = 0;
        self.swash_cache.image_cache.clear();
        self.swash_cache.outline_command_cache.clear();
        self.invalidate_paint_cache();
    }

    pub fn new() -> Self {
        Self::default()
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
            self.text_baselines.clear();
            self.text_baseline_recency.clear();
            self.text_baseline_clock = 0;
            self.text_baseline_entry_count = 0;
            self.text_baseline_cache_bytes = 0;
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.text_buffer_recency.clear();
            self.text_images.clear();
            self.text_image_recency.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn load_font_data(&mut self, data: &[u8]) -> Result<usize, String> {
        if data.is_empty() {
            return Err("font data is empty".to_owned());
        }
        let faces_before = self.font_system.db().faces().count();
        self.font_system.db_mut().load_font_data(data.to_vec());
        let font_infos = self
            .parley_font_cx
            .collection
            .register_fonts(data.to_vec().into(), None);
        let faces_loaded = self
            .font_system
            .db()
            .faces()
            .count()
            .saturating_sub(faces_before);
        if faces_loaded == 0 && font_infos.is_empty() {
            return Err("font data contains no readable font faces".to_owned());
        }
        self.text_measurements.clear();
        self.text_baselines.clear();
        self.text_baseline_recency.clear();
        self.text_baseline_clock = 0;
        self.text_baseline_entry_count = 0;
        self.text_baseline_cache_bytes = 0;
        self.text_measurement_order.clear();
        self.text_measurement_cache_bytes = 0;
        self.text_buffers.clear();
        self.text_buffer_recency.clear();
        self.text_images.clear();
        self.text_image_recency.clear();
        self.text_image_cache_bytes = 0;
        self.invalidate_paint_cache();
        Ok(faces_loaded)
    }

    /// Set the base writing direction used by layout and built-in text widgets.
    pub fn set_layout_direction(&mut self, direction: crate::app::LayoutDirection) {
        if self.layout_direction != direction {
            self.layout_direction = direction;
            self.text_buffers.clear();
            self.text_buffer_recency.clear();
            self.text_images.clear();
            self.text_image_recency.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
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

    /// Invalidates the render path for one changed image while preserving
    /// unrelated leaf scenes and the existing hit/focus metadata.
    pub fn invalidate_asset(&mut self, asset: &AssetKey) {
        let Some(tree) = self.last_painted_tree.as_ref() else {
            return;
        };
        let mut dirty_paths = HashSet::new();
        collect_matching_asset_paths(&tree.root, asset, &mut Vec::new(), &mut dirty_paths);
        if dirty_paths.is_empty() {
            return;
        }
        self.node_scene_cache
            .retain(|path, _| !dirty_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| !dirty_paths.contains(path));
        self.scene_cache_valid = false;
        self.asset_only_invalidation = true;
    }

    pub(super) fn retain_text_caches_for_tree(&mut self, tree: &ViewTree, theme: &Theme) {
        fn collect<'a>(
            node: &'a ViewNode,
            ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            font_family: Option<&str>,
            layout_direction: crate::app::LayoutDirection,
            theme: &Theme,
            active: &mut HashSet<&'a str>,
            derived: &mut HashSet<String>,
        ) {
            match &node.kind {
                ViewKind::Text(text)
                | ViewKind::SelectableText(text)
                | ViewKind::Title(text)
                | ViewKind::Caption(text)
                | ViewKind::TextSized { text, .. }
                | ViewKind::StyledText { text, .. } => {
                    active.insert(text);
                }
                ViewKind::Markdown { spans } => {
                    derived.insert(markdown_plain_text(spans));
                    derived.insert(markdown_render_cache_signature(
                        spans,
                        font_family,
                        layout_direction,
                        Some(theme),
                    ));
                }
                ViewKind::Button { label, .. } | ViewKind::Checkbox { label, .. } => {
                    active.insert(label);
                }
                ViewKind::Select { options, .. } => {
                    active.extend(options.iter().map(|option| option.label.as_str()));
                }
                ViewKind::TextField {
                    value,
                    placeholder,
                    password: true,
                    ..
                } => {
                    derived.insert(mask_password_text(value));
                    active.insert(placeholder);
                }
                ViewKind::TextField {
                    value, placeholder, ..
                }
                | ViewKind::TextArea {
                    value, placeholder, ..
                } => {
                    active.insert(value);
                    active.insert(placeholder);
                }
                _ => {}
            }
            if matches!(node.kind, ViewKind::VirtualList { .. }) {
                let range = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[range] {
                    collect(
                        child,
                        ranges,
                        font_family,
                        layout_direction,
                        theme,
                        active,
                        derived,
                    );
                }
            } else {
                for child in &node.children {
                    collect(
                        child,
                        ranges,
                        font_family,
                        layout_direction,
                        theme,
                        active,
                        derived,
                    );
                }
            }
        }

        let mut active = HashSet::new();
        let mut derived = HashSet::new();
        collect(
            &tree.root,
            &self.virtual_ranges,
            self.font_family.as_deref(),
            self.layout_direction,
            theme,
            &mut active,
            &mut derived,
        );
        let is_active = |text: &str| active.contains(text) || derived.contains(text);
        self.text_buffers.retain(|(text, _), _| is_active(text));
        self.text_buffer_recency
            .retain(|key, _| self.text_buffers.contains_key(key));
        self.text_measurements.retain(|text, _, _| is_active(text));
        self.text_baselines
            .retain(|text, font_sizes| is_active(text) && !font_sizes.is_empty());
        self.text_baseline_recency.retain(|text, font_sizes| {
            let Some(active_font_sizes) = self.text_baselines.get(text) else {
                return false;
            };
            font_sizes.retain(|font_size, _| active_font_sizes.contains_key(font_size));
            !font_sizes.is_empty()
        });
        self.text_baseline_cache_bytes = self
            .text_baselines
            .iter()
            .map(|(text, font_sizes)| font_sizes.len() * text_baseline_entry_bytes(text))
            .sum();
        self.text_baseline_entry_count = self.text_baselines.values().map(HashMap::len).sum();
        self.text_measurement_order
            .retain(|key| self.text_measurements.contains_arc_key(key));
        self.text_measurement_cache_bytes = self
            .text_measurements
            .keys()
            .map(|(text, _, _)| text_measurement_entry_bytes_for_len(text.len()))
            .sum();
    }

    pub(super) fn touch_text_buffer(&mut self, key: &(String, u32)) {
        const TEXT_BUFFER_CACHE_CAPACITY: usize = 1024;
        if !self.text_buffers.contains_key(key)
            && self.text_buffers.len() >= TEXT_BUFFER_CACHE_CAPACITY
            && let Some(oldest) = self
                .text_buffer_recency
                .iter()
                .min_by_key(|(_, used_at)| *used_at)
                .map(|(key, _)| key.clone())
        {
            self.text_buffers.remove(&oldest);
            self.text_buffer_recency.remove(&oldest);
        }
        self.text_buffer_clock = self.text_buffer_clock.wrapping_add(1);
        self.text_buffer_recency
            .insert(key.clone(), self.text_buffer_clock);
    }

    pub(super) fn cache_text_measurement(&mut self, key: (String, u32, u32), measured: (f32, f32)) {
        const TEXT_MEASUREMENT_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
        let entry_bytes = text_measurement_entry_bytes_for_len(key.0.len());
        if entry_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            return;
        }

        let replacing_bytes = self
            .text_measurements
            .get(&key.0, key.1, key.2)
            .map(|_| entry_bytes)
            .unwrap_or(0);
        let mut target_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        let mut replaced_key_was_queued = false;
        while target_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            let Some(oldest) = self.text_measurement_order.pop_front() else {
                break;
            };
            if oldest.0.as_ref() == key.0 && oldest.1 == key.1 && oldest.2 == key.2 {
                replaced_key_was_queued = true;
                continue;
            }
            if let Some((removed, _)) = self.text_measurements.remove_entry(&oldest) {
                let removed_bytes = text_measurement_entry_bytes_for_len(removed.len());
                target_bytes = target_bytes.saturating_sub(removed_bytes);
                self.text_measurement_cache_bytes = self
                    .text_measurement_cache_bytes
                    .saturating_sub(removed_bytes);
            }
        }

        self.text_measurement_cache_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        let text: Arc<str> = Arc::from(key.0);
        let stored_text = self
            .text_measurements
            .insert((text, key.1, key.2), measured);
        if replacing_bytes == 0 || replaced_key_was_queued {
            self.text_measurement_order
                .push_back((stored_text, key.1, key.2));
        }
    }

    /// Recomputes the ranges needed for the current scroll offsets. The app
    /// runtime consumes these before producing the next tree snapshot.
    pub fn requested_virtual_list_ranges(
        &mut self,
        states: &mut ViewStateStore,
    ) -> Result<HashMap<String, std::ops::Range<usize>>, String> {
        if let Some(tree) = self.last_painted_tree.clone() {
            self.prepare_virtual_ranges(&tree.root, states)?;
        }
        Ok(self.requested_virtual_ranges.clone())
    }

    pub fn take_asset_requests(&mut self) -> Vec<AssetKey> {
        std::mem::take(&mut self.pending_asset_requests)
    }
}
