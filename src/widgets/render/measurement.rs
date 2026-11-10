use super::*;
use unicode_segmentation::UnicodeSegmentation;

impl WidgetRenderer {
    pub(in crate::widgets) fn minimum_text_glyph_width(
        &mut self,
        text: &str,
        font_size: f32,
    ) -> f32 {
        text.graphemes(true)
            .map(|grapheme| self.measure_text(grapheme, font_size).0)
            .fold(0.0, f32::max)
    }

    pub(in crate::widgets) fn fit_text_with_ellipsis(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
    ) -> String {
        self.fit_text_with_overflow(text, width, font_size, crate::view::TextOverflow::Ellipsis)
    }

    pub(in crate::widgets) fn fit_text_with_overflow(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
        overflow: crate::view::TextOverflow,
    ) -> String {
        if self.measure_text(text, font_size).0 <= width {
            return text.to_owned();
        }
        match overflow {
            crate::view::TextOverflow::Visible => text.to_owned(),
            crate::view::TextOverflow::Clip => {
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let candidate = graphemes[..middle].concat();
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                graphemes[..low].concat()
            }
            crate::view::TextOverflow::Ellipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = graphemes[..middle].concat();
                    candidate.push_str(ellipsis);
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = graphemes[..low].concat();
                result.push_str(ellipsis);
                result
            }
            crate::view::TextOverflow::StartEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = String::from(ellipsis);
                    candidate.push_str(&graphemes[total - middle..].concat());
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = String::from(ellipsis);
                result.push_str(&graphemes[total - low..].concat());
                result
            }
            crate::view::TextOverflow::CenterEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let head_len = middle / 2;
                    let tail_len = middle - head_len;
                    let mut candidate = graphemes[..head_len].concat();
                    candidate.push_str(ellipsis);
                    candidate.push_str(&graphemes[total - tail_len..].concat());
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let head_len = low / 2;
                let tail_len = low - head_len;
                let mut result = graphemes[..head_len].concat();
                result.push_str(ellipsis);
                result.push_str(&graphemes[total - tail_len..].concat());
                result
            }
        }
    }

    pub(in crate::widgets) fn text_layout_width(&self, node: &ViewNode, width: f32) -> f32 {
        if self.single_line_text_nodes.contains(&node.id) {
            // Preserve the same raster overhang allowance after retained text
            // nodes are refreshed; otherwise refresh silently removes the guard.
            // A few extra logical pixels are needed for CJK glyph advances,
            // whose final ink can extend beyond cosmic-text's shaped width.
            width + 4.0
        } else {
            width
        }
    }

    /// Returns the shaped width for the single-line text inside a status pill.
    /// The pill's frame is sized here, where the active FontSystem and theme
    /// metrics are available, instead of guessing from character counts in the
    /// public View constructor.
    pub(super) fn status_label_intrinsic_width(&mut self, node: &ViewNode) -> Option<f32> {
        fn find_label<'a>(
            node: &'a ViewNode,
            single_line_nodes: &HashSet<ViewId>,
        ) -> Option<&'a ViewNode> {
            if single_line_nodes.contains(&node.id)
                && matches!(
                    node.kind,
                    ViewKind::Text(_)
                        | ViewKind::SelectableText(_)
                        | ViewKind::Title(_)
                        | ViewKind::Caption(_)
                        | ViewKind::TextSized { .. }
                )
            {
                return Some(node);
            }
            node.children
                .iter()
                .find_map(|child| find_label(child, single_line_nodes))
        }

        let label_node = find_label(node, &self.single_line_text_nodes)?;
        let (text, font_size) = match &label_node.kind {
            ViewKind::Text(text) | ViewKind::SelectableText(text) => {
                (text.as_str(), self.theme.typography.body_size as f32)
            }
            ViewKind::Title(text) => (text.as_str(), self.theme.typography.title_size as f32),
            ViewKind::Caption(text) => (text.as_str(), self.theme.typography.caption_size as f32),
            ViewKind::TextSized { text, size, .. } => (text.as_str(), *size as f32),
            ViewKind::StyledText {
                text, size, role, ..
            } => (
                text.as_str(),
                size.map_or_else(
                    || match role {
                        TextRole::Title => self.theme.typography.title_size as f32,
                        TextRole::Caption => self.theme.typography.caption_size as f32,
                        TextRole::Body | TextRole::Accent => self.theme.typography.body_size as f32,
                    },
                    |size| size as f32,
                ),
            ),
            _ => return None,
        };
        Some(self.measure_text(text, font_size).0)
    }

    pub(in crate::widgets) fn touch_text_baseline(&mut self, text: &str, font_size: u32) {
        self.text_baseline_clock = self.text_baseline_clock.wrapping_add(1);
        if let Some(font_sizes) = self.text_baseline_recency.get_mut(text) {
            font_sizes.insert(font_size, self.text_baseline_clock);
        } else {
            self.text_baseline_recency.insert(
                text.to_owned(),
                HashMap::from([(font_size, self.text_baseline_clock)]),
            );
        }
    }

    pub(in crate::widgets) fn cache_text_baseline(&mut self, key: (String, u32), baseline: f32) {
        const BASELINE_CACHE_CAPACITY: usize = 1024;
        let (text, font_size) = key;
        let incoming_bytes = text_baseline_entry_bytes(&text);
        if incoming_bytes > TEXT_BASELINE_CACHE_BYTE_BUDGET
            || text.len() > TEXT_BASELINE_CACHE_MAX_KEY_TEXT_BYTES
        {
            return;
        }

        if self
            .text_baselines
            .get(&text)
            .is_some_and(|font_sizes| font_sizes.contains_key(&font_size))
        {
            self.text_baselines
                .get_mut(&text)
                .expect("baseline entry was just found")
                .insert(font_size, baseline);
            self.touch_text_baseline(&text, font_size);
            return;
        }

        while self.text_baseline_entry_count >= BASELINE_CACHE_CAPACITY
            || self
                .text_baseline_cache_bytes
                .saturating_add(incoming_bytes)
                > TEXT_BASELINE_CACHE_BYTE_BUDGET
        {
            let Some(oldest) = self
                .text_baseline_recency
                .iter()
                .flat_map(|(text, font_sizes)| {
                    font_sizes
                        .iter()
                        .map(move |(font_size, used_at)| (text, *font_size, used_at))
                })
                .min_by_key(|(_, _, used_at)| *used_at)
                .map(|(text, font_size, _)| (text.clone(), font_size))
            else {
                break;
            };
            if let Some(font_sizes) = self.text_baselines.get_mut(&oldest.0) {
                font_sizes.remove(&oldest.1);
                if font_sizes.is_empty() {
                    self.text_baselines.remove(&oldest.0);
                }
            }
            if let Some(font_sizes) = self.text_baseline_recency.get_mut(&oldest.0) {
                font_sizes.remove(&oldest.1);
                if font_sizes.is_empty() {
                    self.text_baseline_recency.remove(&oldest.0);
                }
            }
            self.text_baseline_cache_bytes = self
                .text_baseline_cache_bytes
                .saturating_sub(text_baseline_entry_bytes(&oldest.0));
            self.text_baseline_entry_count = self.text_baseline_entry_count.saturating_sub(1);
        }

        self.text_baselines
            .entry(text.clone())
            .or_default()
            .insert(font_size, baseline);
        self.text_baseline_entry_count = self.text_baseline_entry_count.saturating_add(1);
        self.text_baseline_cache_bytes = self
            .text_baseline_cache_bytes
            .saturating_add(incoming_bytes);
        self.touch_text_baseline(&text, font_size);
    }

    pub(in crate::widgets) fn text_first_baseline(&mut self, node: &ViewNode) -> Option<f32> {
        let (text, font_size) = match &node.kind {
            ViewKind::Text(text) | ViewKind::SelectableText(text) => {
                (text.as_str(), self.theme.typography.body_size as f32)
            }
            ViewKind::Title(text) => (text.as_str(), self.theme.typography.title_size as f32),
            ViewKind::Caption(text) => (text.as_str(), self.theme.typography.caption_size as f32),
            ViewKind::TextSized { text, size, .. } => (text.as_str(), *size as f32),
            ViewKind::StyledText {
                text, size, role, ..
            } => (
                text.as_str(),
                size.map_or_else(
                    || match role {
                        TextRole::Title => self.theme.typography.title_size as f32,
                        TextRole::Caption => self.theme.typography.caption_size as f32,
                        TextRole::Body | TextRole::Accent => self.theme.typography.body_size as f32,
                    },
                    |size| size as f32,
                ),
            ),
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                return self
                    .measured_text_first_baseline(&text, self.theme.typography.body_size as f32);
            }
            ViewKind::Button {
                label,
                icon_name,
                size,
                ..
            } if !label.is_empty() && icon_name.as_deref() != Some(label.as_str()) => {
                let (font_size, minimum_height, vertical_padding) = match size {
                    ButtonSize::Small => (
                        self.theme.typography.button_small_size as f32,
                        28.0 * self.theme.density.scale() as f32,
                        12.0 * self.theme.density.scale() as f32,
                    ),
                    ButtonSize::Regular => (
                        self.theme.typography.button_regular_size as f32,
                        36.0 * self.theme.density.scale() as f32,
                        22.0 * self.theme.density.scale() as f32,
                    ),
                    ButtonSize::Large => (
                        self.theme.typography.button_large_size as f32,
                        44.0 * self.theme.density.scale() as f32,
                        28.0 * self.theme.density.scale() as f32,
                    ),
                };
                let button_height = minimum_height.max(font_size + vertical_padding);
                let text_height = self.measure_text(label, font_size).1;
                return self
                    .measured_text_first_baseline(label, font_size)
                    .map(|baseline| (button_height - text_height) * 0.5 + baseline);
            }
            _ => return None,
        };
        self.measured_text_first_baseline(text, font_size)
    }

    fn measured_text_first_baseline(&mut self, text: &str, font_size: f32) -> Option<f32> {
        let font_size_bits = font_size.to_bits();
        let cacheable = text.len() <= TEXT_BASELINE_CACHE_MAX_KEY_TEXT_BYTES;
        if cacheable
            && let Some(baseline) = self
                .text_baselines
                .get(text)
                .and_then(|font_sizes| font_sizes.get(&font_size_bits))
        {
            let baseline = *baseline;
            self.touch_text_baseline(text, font_size_bits);
            return Some(baseline);
        }

        let attrs = ui_font_attrs_with(self.font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * TEXT_LINE_HEIGHT_FACTOR),
        );
        buffer.set_size(None, None);
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let baseline = buffer
            .borrow_with(&mut self.font_system)
            .layout_runs()
            .next()
            .map(|run| run.line_y)
            .filter(|baseline| baseline.is_finite() && *baseline >= 0.0)?;

        if cacheable {
            self.cache_text_baseline((text.to_owned(), font_size_bits), baseline);
        }
        Some(baseline)
    }
}

impl WidgetRenderer {}

impl WidgetRenderer {
    pub(in crate::widgets) fn refresh_text_measurements(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<(), String> {
        if let ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::StyledText { text, .. } = &node.kind
        {
            let font_size = match &node.kind {
                ViewKind::Title(_) => self.theme.typography.title_size as f32,
                ViewKind::Caption(_) => self.theme.typography.caption_size as f32,
                ViewKind::TextSized { size, .. } => *size as f32,
                ViewKind::StyledText {
                    size: Some(size), ..
                } => *size as f32,
                ViewKind::StyledText { role, .. } => match role {
                    TextRole::Title => self.theme.typography.title_size as f32,
                    TextRole::Caption => self.theme.typography.caption_size as f32,
                    TextRole::Body | TextRole::Accent => self.theme.typography.body_size as f32,
                },
                _ => self.theme.typography.body_size as f32,
            };
            let (width, height) = if let ViewKind::StyledText {
                line_height,
                letter_spacing,
                ..
            } = &node.kind
            {
                self.measure_text_with_metrics(
                    text,
                    font_size,
                    *line_height,
                    *letter_spacing,
                    (!self.single_line_text_nodes.contains(&node.id)
                        && !self.ellipsis_text_nodes.contains(&node.id))
                    .then_some(self.text_wrap_width),
                )
            } else if matches!(node.kind, ViewKind::SelectableText(_))
                || self.single_line_text_nodes.contains(&node.id)
                || self.ellipsis_text_nodes.contains(&node.id)
            {
                self.measure_text(text, font_size)
            } else {
                self.measure_text_wrapped(text, font_size, self.text_wrap_width)
            };
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            let width = self.text_layout_width(node, width);
            let single_line = self.single_line_text_nodes.contains(&node.id);
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    // HStack labels are measured unwrapped; let flex shrink
                    // only wrap-capable text, or it clips the final words.
                    flex_shrink: if single_line { 0.0 } else { 1.0 },
                    ..Default::default()
                },
                &[],
            )?;
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let (width, height) = self.measure_text_wrapped(
                &text,
                self.theme.typography.body_size as f32,
                self.text_wrap_width,
            );
            let min_width =
                self.minimum_text_glyph_width(&text, self.theme.typography.body_size as f32);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(min_width),
                        height: length(0.0),
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
            )?;
        }
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                self.refresh_text_measurements(layout, child)?;
            }
        } else {
            for child in &node.children {
                self.refresh_text_measurements(layout, child)?;
            }
        }
        Ok(())
    }

    /// Re-shapes text after Flexbox resolves its actual parent-constrained width.
    /// Intrinsic measurement happens before parent layout, so a row or nested
    /// padded card may later make the text narrower and increase its height.
    pub(in crate::widgets) fn remeasure_constrained_text(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<bool, String> {
        let mut changed = false;
        if let ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::StyledText { text, .. } = &node.kind
        {
            let font_size = match &node.kind {
                ViewKind::Title(_) => self.theme.typography.title_size as f32,
                ViewKind::Caption(_) => self.theme.typography.caption_size as f32,
                ViewKind::TextSized { size, .. } => *size as f32,
                ViewKind::StyledText {
                    size: Some(size), ..
                } => *size as f32,
                ViewKind::StyledText { role, .. } => match role {
                    TextRole::Title => self.theme.typography.title_size as f32,
                    TextRole::Caption => self.theme.typography.caption_size as f32,
                    TextRole::Body | TextRole::Accent => self.theme.typography.body_size as f32,
                },
                _ => self.theme.typography.body_size as f32,
            };
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let (line_height, letter_spacing) = match &node.kind {
                ViewKind::StyledText {
                    line_height,
                    letter_spacing,
                    ..
                } => (*line_height, *letter_spacing),
                _ => (None, None),
            };
            let intrinsic_width = self
                .measure_text_with_metrics(text, font_size, line_height, letter_spacing, None)
                .0;
            if self.ellipsis_text_nodes.contains(&node.id)
                && available_width + 0.5 < intrinsic_width
            {
                let (_, height) = self.measure_text_with_metrics(
                    text,
                    font_size,
                    line_height,
                    letter_spacing,
                    None,
                );
                layout.upsert(
                    Some(layout_node),
                    FlexStyle {
                        size: LayoutSize {
                            width: length(available_width),
                            height: length(height),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                changed = true;
            } else if !matches!(node.kind, ViewKind::SelectableText(_))
                && !self.single_line_text_nodes.contains(&node.id)
                && !self.ellipsis_text_nodes.contains(&node.id)
                && available_width + 0.5 < intrinsic_width
            {
                let (width, height) = self.measure_text_with_metrics(
                    text,
                    font_size,
                    line_height,
                    letter_spacing,
                    Some(available_width),
                );
                layout.upsert(
                    Some(layout_node),
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                changed = true;
            }
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let body_size = self.theme.typography.body_size as f32;
            let intrinsic_width = self.measure_text(&text, body_size).0;
            if available_width + 0.5 < intrinsic_width {
                let (width, height) = self.measure_text_wrapped(&text, body_size, available_width);
                layout.upsert(
                    Some(layout_node),
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                changed = true;
            }
        }
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                changed |= self.remeasure_constrained_text(layout, child)?;
            }
        } else {
            for child in &node.children {
                changed |= self.remeasure_constrained_text(layout, child)?;
            }
        }
        Ok(changed)
    }

    pub(in crate::widgets) fn measure_text(&mut self, text: &str, font_size: f32) -> (f32, f32) {
        let font_size_bits = font_size.to_bits();
        if let Some(size) = self.text_measurements.get(text, font_size_bits, 0) {
            return *size;
        }
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * TEXT_LINE_HEIGHT_FACTOR),
        );
        buffer.set_size(None, None);
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let (width, height) = {
            let mut buffer = buffer.borrow_with(&mut self.font_system);
            let width = buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0.0_f32, f32::max);
            let height = buffer
                .layout_runs()
                .map(|run| run.line_height)
                .sum::<f32>()
                .max(font_size * TEXT_LINE_HEIGHT_FACTOR);
            (width, height)
        };
        let size = (width.max(1.0), height);
        self.cache_text_measurement((text.to_owned(), font_size_bits, 0), size);
        size
    }

    pub(in crate::widgets) fn measure_text_wrapped(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
    ) -> (f32, f32) {
        let (intrinsic_width, intrinsic_height) = self.measure_text(text, font_size);
        let width = intrinsic_width.min(max_width.max(1.0));
        if intrinsic_width <= width {
            return (width, intrinsic_height);
        }
        let width_key = (f64::from(width).ceil().clamp(1.0, f64::from(u32::MAX))) as u32;
        let font_size_bits = font_size.to_bits();
        if let Some(size) = self.text_measurements.get(text, font_size_bits, width_key) {
            return *size;
        }
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * TEXT_LINE_HEIGHT_FACTOR),
        );
        buffer.set_size(Some(width), None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let height = buffer
            .borrow_with(&mut self.font_system)
            .layout_runs()
            .map(|run| run.line_height)
            .sum::<f32>()
            .max(font_size * TEXT_LINE_HEIGHT_FACTOR);
        let measured = (width, height);
        self.cache_text_measurement((text.to_owned(), font_size_bits, width_key), measured);
        measured
    }

    pub(in crate::widgets) fn measure_text_with_metrics(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: Option<f32>,
        letter_spacing: Option<f32>,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        if line_height.is_none() && letter_spacing.is_none() {
            return match max_width {
                Some(width) => self.measure_text_wrapped(text, font_size, width),
                None => self.measure_text(text, font_size),
            };
        }
        let style_key = format!(
            "\0ame-text-style:{}:{}:{}:{}",
            line_height.map_or(0, f32::to_bits),
            letter_spacing.map_or(0, f32::to_bits),
            text.len(),
            text
        );
        let font_size_bits = font_size.to_bits();
        let width_key = max_width.map_or(0, |width| {
            f64::from(width).ceil().clamp(1.0, f64::from(u32::MAX)) as u32
        });
        if let Some(size) = self
            .text_measurements
            .get(&style_key, font_size_bits, width_key)
        {
            return *size;
        }
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref())
            .letter_spacing(letter_spacing.unwrap_or(0.0));
        let metrics_height = line_height.unwrap_or(font_size * TEXT_LINE_HEIGHT_FACTOR);
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, metrics_height),
        );
        buffer.set_size(max_width.map(|width| width.max(1.0)), None);
        buffer.set_wrap(if max_width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let (width, height) = {
            let mut buffer = buffer.borrow_with(&mut self.font_system);
            let runs = buffer.layout_runs().collect::<Vec<_>>();
            (
                runs.iter().map(|run| run.line_w).fold(0.0_f32, f32::max),
                runs.iter().map(|run| run.line_height).sum::<f32>(),
            )
        };
        let measured = (width.max(1.0), height.max(metrics_height));
        self.cache_text_measurement((style_key, font_size_bits, width_key), measured);
        measured
    }

    /// Compare shaped glyph ink against the raster bounds used by plain text
    /// painting, with the same width and height constraints as the painter.
    pub(crate) fn diagnose_text_raster(
        &mut self,
        node: &ViewNode,
        bounds: [f32; 4],
    ) -> Option<TextRasterDiagnostics> {
        let (text, font_size, wrap) = match &node.kind {
            ViewKind::Text(text) => (
                text,
                self.theme.typography.body_size as f32,
                if self.single_line_text_nodes.contains(&node.id) {
                    Wrap::None
                } else {
                    Wrap::WordOrGlyph
                },
            ),
            ViewKind::SelectableText(text) => {
                (text, self.theme.typography.body_size as f32, Wrap::None)
            }
            ViewKind::Title(text) => (
                text,
                self.theme.typography.title_size as f32,
                Wrap::WordOrGlyph,
            ),
            ViewKind::Caption(text) => (
                text,
                self.theme.typography.caption_size as f32,
                Wrap::WordOrGlyph,
            ),
            ViewKind::TextSized { text, size, .. } => (text, *size as f32, Wrap::WordOrGlyph),
            _ => return None,
        };
        let scale = self.scale_factor;
        let font_size = (font_size * scale).round().max(1.0);
        let width = (bounds[2] * scale).ceil().max(1.0) as u32;
        let height = (bounds[3] * scale).ceil().max(font_size) as u32;
        const MAX_CENTROID_PIXELS: u64 = 16 * 1024 * 1024;
        let mut alpha_pixels = (u64::from(width) * u64::from(height) <= MAX_CENTROID_PIXELS)
            .then(|| vec![0u8; width as usize * height as usize]);
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * TEXT_LINE_HEIGHT_FACTOR),
        );
        buffer.set_size(Some((bounds[2] * scale).max(1.0)), Some(bounds[3] * scale));
        buffer.set_wrap(wrap);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        apply_buffer_alignment(&mut buffer, self.layout_direction);
        #[cfg(feature = "testing")]
        let mut ink_pixels = 0u64;
        #[cfg(feature = "testing")]
        let mut clipped_pixels = 0u64;
        #[cfg(feature = "testing")]
        let mut clipped_bounds = [0u32; 4];
        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            TextColor::rgba(255, 255, 255, 255),
            |x, y, w, h, color| {
                let [_, _, _, a] = color.as_rgba();
                if a == 0 {
                    return;
                }
                #[cfg(feature = "testing")]
                let area = u64::from(w) * u64::from(h);
                let left = i64::from(x).max(0);
                let top = i64::from(y).max(0);
                let right = (i64::from(x) + i64::from(w)).min(i64::from(width));
                let bottom = (i64::from(y) + i64::from(h)).min(i64::from(height));
                #[cfg(feature = "testing")]
                {
                    clipped_bounds[0] =
                        clipped_bounds[0].max(x.saturating_neg().max(0).min(w as i32) as u32);
                    clipped_bounds[1] =
                        clipped_bounds[1].max(y.saturating_neg().max(0).min(h as i32) as u32);
                    clipped_bounds[2] = clipped_bounds[2].max(
                        (i64::from(x) + i64::from(w) - i64::from(width))
                            .max(0)
                            .min(i64::from(w)) as u32,
                    );
                    clipped_bounds[3] = clipped_bounds[3].max(
                        (i64::from(y) + i64::from(h) - i64::from(height))
                            .max(0)
                            .min(i64::from(h)) as u32,
                    );
                    let visible = (right - left).max(0) as u64 * (bottom - top).max(0) as u64;
                    ink_pixels = ink_pixels.saturating_add(area);
                    clipped_pixels = clipped_pixels.saturating_add(area.saturating_sub(visible));
                }
                if let Some(alpha_pixels) = alpha_pixels.as_mut() {
                    for target_y in top..bottom {
                        let row = target_y as usize * width as usize;
                        for target_x in left..right {
                            let pixel = &mut alpha_pixels[row + target_x as usize];
                            if a >= *pixel {
                                *pixel = a;
                            }
                        }
                    }
                }
            },
        );
        let ink_centroid = alpha_pixels.as_ref().and_then(|pixels| {
            let mut weight = 0.0_f64;
            let mut x_weight = 0.0_f64;
            let mut y_weight = 0.0_f64;
            for (index, alpha) in pixels.iter().copied().enumerate() {
                if alpha == 0 {
                    continue;
                }
                let x = index % width as usize;
                let y = index / width as usize;
                let alpha = f64::from(alpha);
                weight += alpha;
                x_weight += (x as f64 + 0.5) * alpha;
                y_weight += (y as f64 + 0.5) * alpha;
            }
            (weight > 0.0).then(|| [(x_weight / weight) as f32, (y_weight / weight) as f32])
        });
        #[cfg(feature = "testing")]
        let ink_center_delta = ink_centroid.map(|center| {
            [
                center[0] - width as f32 * 0.5,
                center[1] - height as f32 * 0.5,
            ]
        });
        Some(TextRasterDiagnostics {
            #[cfg(feature = "testing")]
            ink_pixels,
            #[cfg(feature = "testing")]
            clipped_pixels,
            #[cfg(feature = "testing")]
            raster_size: [width, height],
            #[cfg(feature = "testing")]
            clipped_bounds_px: (clipped_bounds != [0; 4]).then_some(clipped_bounds),
            ink_centroid_px: ink_centroid,
            #[cfg(feature = "testing")]
            ink_center_delta_px: ink_center_delta,
        })
    }
}
