use super::*;

impl WidgetRenderer {
    pub(super) fn create_leaf_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
        density_scale: f32,
    ) -> Result<taffy::NodeId, String> {
        match &node.kind {
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::StyledText { text, .. } => {
                let font_size = match &node.kind {
                    ViewKind::Title(_) => self.theme.typography.title_size as f32,
                    ViewKind::Caption(_) => self.theme.typography.caption_size as f32,
                    ViewKind::TextSized { size, .. } => *size as f32,
                    ViewKind::StyledText {
                        size: Some(size), ..
                    } => *size as f32,
                    ViewKind::StyledText { role, .. } => match role {
                        crate::view::TextRole::Title => self.theme.typography.title_size as f32,
                        crate::view::TextRole::Caption => self.theme.typography.caption_size as f32,
                        crate::view::TextRole::Body | crate::view::TextRole::Accent => {
                            self.theme.typography.body_size as f32
                        }
                    },
                    _ => self.theme.typography.body_size as f32,
                };
                let (mut width, height) = if let ViewKind::StyledText {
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
                // Keep the raster overhang allowance in sync with retained
                // text refreshes, which can re-run this same width policy.
                width = self.text_layout_width(node, width);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            // Auto lets a stretching vertical stack provide its
                            // available width while keeping centered and
                            // shrink-wrapped parents (such as modal Cards)
                            // intrinsic. A percentage here is cyclic when the
                            // Card's width itself is derived from its text.
                            width: if self.active_text_alignment_fills_row {
                                // The alignment wrapper owns the remaining row
                                // width, so its text child must share that width
                                // rather than reverting to its glyph width.
                                taffy::style::Dimension::percent(1.0)
                            } else if parent_is_horizontal
                                || self.single_line_text_nodes.contains(&node.id)
                            {
                                length(width)
                            } else {
                                taffy::style::Dimension::auto()
                            },
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        // Keep single-line labels at their measured width; a
                        // sibling control must not silently truncate them.
                        flex_shrink: if self.single_line_text_nodes.contains(&node.id) {
                            0.0
                        } else {
                            1.0
                        },
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                let min_width =
                    self.minimum_text_glyph_width(&text, self.theme.typography.body_size as f32);
                let (width, height) = self.measure_text_wrapped(
                    &text,
                    self.theme.typography.body_size as f32,
                    self.text_wrap_width,
                );
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            // Match plain text: auto width stretches in normal
                            // vertical stacks but avoids percentage-size cycles
                            // in intrinsic-width containers such as modal Cards.
                            width: if parent_is_horizontal {
                                length(width)
                            } else {
                                taffy::style::Dimension::auto()
                            },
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
                    parent_is_horizontal,
                )
            }
            ViewKind::ProgressBar { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(8.0 * density_scale),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Spinner { size } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(*size as f32),
                        height: length(*size as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Canvas { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(96.0),
                        height: length(72.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Slider { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(32.0 * density_scale),
                    },
                    min_size: LayoutSize {
                        width: length(96.0),
                        height: length(32.0 * density_scale),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Select { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length((36.0 * density_scale).max(
                            self.theme.typography.input_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                                + 12.0 * density_scale,
                        )),
                    },
                    min_size: LayoutSize {
                        width: length(144.0),
                        height: length((36.0 * density_scale).max(
                            self.theme.typography.input_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                                + 12.0 * density_scale,
                        )),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Spacer => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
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
            ),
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
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button {
                label,
                icon_name,
                icon_gap,
                padding_x,
                padding_y,
                size,
                ..
            } => {
                let (font_size, horizontal_padding, minimum_height, vertical_padding): (
                    f32,
                    f32,
                    f32,
                    f32,
                ) = match size {
                    ButtonSize::Small => (
                        self.theme.typography.button_small_size as f32,
                        20.0 * density_scale,
                        28.0 * density_scale,
                        12.0 * density_scale,
                    ),
                    ButtonSize::Regular => (
                        self.theme.typography.button_regular_size as f32,
                        28.0 * density_scale,
                        36.0 * density_scale,
                        22.0 * density_scale,
                    ),
                    ButtonSize::Large => (
                        self.theme.typography.button_large_size as f32,
                        36.0 * density_scale,
                        44.0 * density_scale,
                        28.0 * density_scale,
                    ),
                };
                let horizontal_padding =
                    padding_x.map_or(horizontal_padding, |value| 2.0 * value as f32);
                let vertical_padding =
                    padding_y.map_or(vertical_padding, |value| 2.0 * value as f32);
                let height = minimum_height.max(font_size + vertical_padding);
                let (text_width, _) = self.measure_text(label, font_size);
                let has_visible_label = !label.is_empty() && icon_name.as_deref() != Some(label);
                let width = if icon_name.is_some() && !has_visible_label {
                    height
                } else if icon_name.is_some() && has_visible_label {
                    let icon_size = (height * 0.58).clamp(15.0, 24.0);
                    icon_size + icon_gap.unwrap_or(8) as f32 + text_width + horizontal_padding
                } else {
                    text_width + horizontal_padding
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Checkbox { label, .. } => {
                let (text_width, _) =
                    self.measure_text(label, self.theme.typography.body_size as f32);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 42.0 * density_scale),
                            height: length((32.0 * density_scale).max(
                                self.theme.typography.body_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                                    + 8.0 * density_scale,
                            )),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::RadioButton { label, .. } => {
                let (text_width, text_height) =
                    self.measure_text(label, self.theme.typography.body_size as f32);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 36.0 * density_scale),
                            height: length(
                                (32.0 * density_scale).max(text_height + 8.0 * density_scale),
                            ),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Switch { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(40.0 * density_scale),
                        height: length(22.0 * density_scale),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Divider {
                orientation,
                thickness,
            } => {
                // A divider runs along its orientation and fills the cross axis.
                // When it is parallel to the parent's main axis it grows into the
                // remaining main-axis space; otherwise the cross axis stretches.
                let along_parent = match orientation {
                    crate::view::StackAxis::Horizontal => parent_is_horizontal,
                    crate::view::StackAxis::Vertical => !parent_is_horizontal,
                };
                let thickness = length(*thickness as f32);
                let (width, height) = match orientation {
                    crate::view::StackAxis::Horizontal => {
                        (taffy::style::Dimension::auto(), thickness)
                    }
                    crate::view::StackAxis::Vertical => {
                        (thickness, taffy::style::Dimension::auto())
                    }
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize { width, height },
                        align_self: (!along_parent).then_some(taffy::AlignItems::STRETCH),
                        flex_grow: if along_parent { 1.0 } else { 0.0 },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextField { .. } => {
                let height = (36.0 * density_scale).max(
                    self.theme.typography.input_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                        + 12.0 * density_scale,
                );
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(height),
                        },
                        align_self: (!parent_is_horizontal).then_some(taffy::AlignItems::STRETCH),
                        flex_grow: if parent_is_horizontal { 1.0 } else { 0.0 },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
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
                        height: length(48.0 * density_scale),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            _ => Err(format!("no leaf layout rule for {:?}", node.kind)),
        }
    }
}
