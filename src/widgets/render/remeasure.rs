use super::*;

impl WidgetRenderer {
    pub(crate) fn map_retained_layout_nodes(&mut self, node: &ViewNode) -> Result<(), String> {
        let layout_node = self
            .retained_layout_nodes
            .get(&node.identity)
            .map(|(node, _)| *node)
            .ok_or_else(|| format!("missing retained layout node for {:?}", node.identity))?;
        self.layout_nodes.insert(node.id, layout_node);
        if matches!(
            node.kind,
            ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
        ) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                self.map_retained_layout_nodes(child)?;
            }
        } else {
            for child in &node.children {
                self.map_retained_layout_nodes(child)?;
            }
        }
        Ok(())
    }

    pub(crate) fn refresh_text_measurements(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<(), String> {
        if let ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } = &node.kind
        {
            let font_size = match &node.kind {
                ViewKind::Title(_) => self.theme.title_font_size,
                ViewKind::Caption(_) => self.theme.caption_font_size,
                ViewKind::TextSized { size, .. } => *size as f32,
                ViewKind::TextWeighted { size, .. } => *size as f32,
                _ => self.theme.body_font_size,
            };
            let max_lines = match &node.kind {
                ViewKind::TextSized { max_lines, .. }
                | ViewKind::TextWeighted { max_lines, .. } => *max_lines,
                _ => None,
            };
            let line_height = match &node.kind {
                ViewKind::TextSized { line_height, .. }
                | ViewKind::TextWeighted { line_height, .. } => line_height.map(|h| h as f32),
                _ => None,
            };
            let (width, mut height) = if matches!(node.kind, ViewKind::SelectableText(_)) {
                self.measure_text(text, font_size)
            } else if max_lines == Some(1) {
                self.measure_text_wrapped_weighted_with_line_height(
                    text,
                    font_size,
                    f32::MAX,
                    text_weight(&node.kind),
                    line_height,
                )
            } else {
                self.measure_text_wrapped_weighted_with_line_height(
                    text,
                    font_size,
                    self.text_wrap_width,
                    text_weight(&node.kind),
                    line_height,
                )
            };
            let width = width.ceil();
            if let Some(lines) = max_lines {
                let line_h = line_height.unwrap_or(font_size * 1.35);
                height = height.min(lines as f32 * line_h);
            }
            let height = height.ceil();
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    direction: self.layout_direction(),
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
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
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let spacing = spans
                .iter()
                .find_map(|span| span.letter_spacing)
                .map(f32::from);
            let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
            let font_size = markdown_font_size(spans, &self.theme);
            let (width, height) = self.measure_text_spaced(
                &text,
                font_size,
                spacing.unwrap_or(0.0),
                font_family,
                Some(self.text_wrap_width),
            );
            // REQ-442: keep tabular-digit runs normalized across re-measures.
            let width = self.tabular_display_width(spans, &text, font_size, width);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    direction: self.layout_direction(),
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
        }
        if matches!(
            node.kind,
            ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
        ) {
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
    pub(crate) fn remeasure_constrained_text(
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
        | ViewKind::TextWeighted { text, .. } = &node.kind
        {
            let font_size = match &node.kind {
                ViewKind::Title(_) => self.theme.title_font_size,
                ViewKind::Caption(_) => self.theme.caption_font_size,
                ViewKind::TextSized { size, .. } => *size as f32,
                ViewKind::TextWeighted { size, .. } => *size as f32,
                _ => self.theme.body_font_size,
            };
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let weight = text_weight(&node.kind);
            let line_height = match &node.kind {
                ViewKind::TextSized { line_height, .. }
                | ViewKind::TextWeighted { line_height, .. } => line_height.map(|h| h as f32),
                _ => None,
            };
            // REQ-478: Table cells keep a single line and ellipsize to the
            // clamped grid track. Re-shaping them into a taller wrapped block
            // would push the text past the fixed row height.
            let max_lines = match &node.kind {
                ViewKind::TextSized { max_lines, .. }
                | ViewKind::TextWeighted { max_lines, .. } => *max_lines,
                _ => None,
            };
            if !self.table_cell_paths.contains(&node.identity)
                && !matches!(node.kind, ViewKind::SelectableText(_))
                && max_lines != Some(1)
                && available_width + 0.5
                    < self
                        .measure_text_weighted_with_line_height(
                            text,
                            font_size,
                            weight,
                            line_height,
                        )
                        .0
            {
                let (width, mut height) = self.measure_text_wrapped_weighted_with_line_height(
                    text,
                    font_size,
                    available_width,
                    weight,
                    line_height,
                );
                let width = width.ceil();
                if let Some(lines) = max_lines {
                    let line_h = line_height.unwrap_or(font_size * 1.35);
                    height = height.min(lines as f32 * line_h);
                }
                let height = height.ceil();
                let current_size = layout.layout(layout_node)?.size;
                if (width - current_size.width).abs() > 0.5
                    || (height - current_size.height).abs() > 0.5
                {
                    layout.upsert(
                        Some(layout_node),
                        FlexStyle {
                            direction: self.layout_direction(),
                            size: LayoutSize {
                                width: length(width),
                                height: length(height),
                            },
                            min_size: LayoutSize {
                                width: length(0.0),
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
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let spacing = spans
                .iter()
                .find_map(|span| span.letter_spacing)
                .map(f32::from);
            let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
            let intrinsic_width = self
                .measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    None,
                )
                .0;
            if available_width + 0.5 < intrinsic_width {
                let font_size = markdown_font_size(spans, &self.theme);
                let (width, height) = self.measure_text_spaced(
                    &text,
                    font_size,
                    spacing.unwrap_or(0.0),
                    font_family,
                    Some(available_width),
                );
                let width = self
                    .tabular_display_width(spans, &text, font_size, width)
                    .ceil();
                let height = height.ceil();
                let current_size = layout.layout(layout_node)?.size;
                if (width - current_size.width).abs() > 0.5
                    || (height - current_size.height).abs() > 0.5
                {
                    layout.upsert(
                        Some(layout_node),
                        FlexStyle {
                            direction: self.layout_direction(),
                            size: LayoutSize {
                                width: length(width),
                                height: length(height),
                            },
                            min_size: LayoutSize {
                                width: length(0.0),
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
        }
        if matches!(
            node.kind,
            ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
        ) {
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
}
