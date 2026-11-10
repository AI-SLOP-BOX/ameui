use super::super::*;

impl WidgetRenderer {
    pub(super) fn create_leaf_or_control_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<Option<taffy::NodeId>, String> {
        let layout_node = match &node.kind {
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                let font_size = match &node.kind {
                    ViewKind::Title(_) => self.theme.title_font_size,
                    ViewKind::Caption(_) => self.theme.caption_font_size,
                    ViewKind::TextSized { size, .. } => *size as f32,
                    ViewKind::TextWeighted { size, .. } => *size as f32,
                    _ => self.theme.body_font_size,
                };
                let (width, height) = if matches!(node.kind, ViewKind::SelectableText(_)) {
                    self.measure_text(text, font_size)
                } else {
                    self.measure_text_wrapped_weighted(
                        text,
                        font_size,
                        self.text_wrap_width,
                        text_weight(&node.kind),
                    )
                };
                let flex_shrink = if parent_is_horizontal { 0.0 } else { 1.0 };
                let min_width = if parent_is_horizontal {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: min_width,
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                let spacing = spans
                    .iter()
                    .find_map(|span| span.letter_spacing)
                    .map(f32::from);
                let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
                let (width, height) = self.measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    Some(self.text_wrap_width),
                );
                let flex_shrink = if parent_is_horizontal { 0.0 } else { 1.0 };
                let min_width = if parent_is_horizontal {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: min_width,
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::ProgressBar { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(8.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(8.0),
                    },
                    flex_grow: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Canvas { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Timeline { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(*height as f32),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::CurveEditor { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(180.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(180.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::GradientPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(120.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(120.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::FontPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(150.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(150.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Diff { rows, .. } => {
                let estimated_height = (rows.len().max(1) * 22 + 8) as f32;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: length(estimated_height),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(estimated_height),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::DatePicker { .. } => {
                let (width, height) = (168.0, 36.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Badge { text, tone: _ } => {
                let (width, height) = self.measure_text(text, 11.0);
                let badge_width = width + 14.0;
                let badge_height = (height + 4.0).max(18.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(badge_width),
                            height: length(badge_height),
                        },
                        min_size: LayoutSize {
                            width: length(badge_width),
                            height: length(badge_height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Pagination { .. } => {
                let (width, height) = (220.0, 32.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Accordion { expanded, .. } => {
                let header_height = 36.0;
                let children = if *expanded {
                    node.children
                        .iter()
                        .map(|child| self.create_layout_node_in_parent(layout, child, false))
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    Vec::new()
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Column,
                        align_items: taffy::AlignItems::STRETCH,
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: if *expanded {
                                taffy::style::Dimension::auto()
                            } else {
                                length(header_height)
                            },
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(header_height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &children,
                    parent_is_horizontal,
                )?
            }
            ViewKind::Stepper { .. } => {
                let (width, height) = (112.0, 32.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::ColorPicker { .. } => {
                let (width, height) = (96.0, 32.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Slider { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(24.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(24.0),
                    },
                    flex_grow: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Select { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(32.0),
                    },
                    flex_grow: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::CommandPalette { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(320.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(320.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Spacer => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Svg { width, height, .. }
            | ViewKind::Image { width, height, .. }
            | ViewKind::AssetImage { width, height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(*width as f32),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(*width as f32),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            ViewKind::Button {
                variant: ButtonVariant::Icon,
                size,
                ..
            } => {
                let dimension = match size {
                    ButtonSize::Small => 28.0,
                    ButtonSize::Medium => 36.0,
                    ButtonSize::Large => 44.0,
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(dimension),
                            height: length(dimension),
                        },
                        min_size: LayoutSize {
                            width: length(dimension),
                            height: length(dimension),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Button { label, size, .. } if !node.children.is_empty() => {
                let padding_y = match size {
                    ButtonSize::Small => 8.0,
                    ButtonSize::Medium => 10.0,
                    ButtonSize::Large => 14.0,
                };
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                let (label_w, label_h) = self.measure_button_text(label, *size);
                let text_node = layout.upsert(
                    None,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(label_w),
                            height: length(label_h),
                        },
                        min_size: LayoutSize {
                            width: length(label_w),
                            height: length(label_h),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                let mut all_children = Vec::with_capacity(children.len() + 1);
                all_children.push(text_node);
                all_children.extend(children);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        align_items: taffy::AlignItems::Center,
                        gap: taffy::geometry::Size {
                            width: length(6.0),
                            height: length(0.0),
                        },
                        padding: taffy::geometry::Rect {
                            left: length(12.0),
                            right: length(12.0),
                            top: length(padding_y),
                            bottom: length(padding_y),
                        },
                        min_size: LayoutSize {
                            width: length(label_w + 24.0),
                            height: length(label_h + padding_y * 2.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &all_children,
                    parent_is_horizontal,
                )?
            }
            ViewKind::Button {
                label,
                variant,
                size,
                ..
            } => {
                let (font_size, padding_x, padding_y) = match size {
                    ButtonSize::Small => (11.0, 10.0, 6.0),
                    ButtonSize::Medium => (self.theme.body_font_size, 14.0, 8.0),
                    ButtonSize::Large => (15.0, 18.0, 12.0),
                };
                let (text_w, text_h) = self.measure_text(label, font_size);
                let (min_w, min_h) = match variant {
                    ButtonVariant::Icon => {
                        let dim = match size {
                            ButtonSize::Small => 28.0,
                            ButtonSize::Medium => 36.0,
                            ButtonSize::Large => 44.0,
                        };
                        (dim, dim)
                    }
                    _ => (text_w + padding_x * 2.0, text_h + padding_y * 2.0),
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(min_w),
                            height: length(min_h),
                        },
                        min_size: LayoutSize {
                            width: length(min_w),
                            height: length(min_h),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::Checkbox { label, .. } => {
                let (width, height) = self.measure_text(label, self.theme.body_font_size);
                let total_width = 18.0 + 8.0 + width;
                let total_height = height.max(18.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(total_width),
                            height: length(total_height),
                        },
                        min_size: LayoutSize {
                            width: length(total_width),
                            height: length(total_height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::TextField { .. } => {
                let min_height = (self.theme.body_font_size * 1.35 + 16.0).max(36.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: length(min_height),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(min_height),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )?
            }
            ViewKind::TextArea { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length((self.theme.body_font_size * 1.35 + 24.0).max(48.0)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )?,
            _ => return Ok(None),
        };
        Ok(Some(layout_node))
    }
}
