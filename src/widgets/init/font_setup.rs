use super::super::*;

impl WidgetRenderer {
    /// Set a custom font family for built-in widgets. Passing `None` restores the system default.
    pub fn set_font_family(&mut self, font_family: Option<impl Into<String>>) {
        let new_font = font_family.map(Into::into);
        if self.font_family != new_font {
            self.font_family = new_font;
            self.text_measurements.clear();
            self.virtual_row_heights.clear();
            self.virtual_item_widths.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.retained_tree.invalidate_all_text_layouts();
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
            self.virtual_row_heights.clear();
            self.virtual_item_widths.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.retained_tree.invalidate_all_text_layouts();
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
        let font_infos = self
            .parley_font_cx
            .collection
            .register_fonts(data.to_vec().into(), None);
        let loaded = font_infos.len();
        if loaded == 0 {
            return Err("font data contains no readable font faces".to_owned());
        }
        self.text_measurements.clear();
        self.virtual_row_heights.clear();
        self.virtual_item_widths.clear();
        self.text_measurement_order.clear();
        self.text_measurement_cache_bytes = 0;
        self.text_buffers.clear();
        self.retained_tree.invalidate_all_text_layouts();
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
    pub fn font_attrs(&self) -> UiFontAttrs<'_> {
        ui_font_attrs_with(self.font_family.as_deref())
    }
}
