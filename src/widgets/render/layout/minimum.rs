use super::*;

pub(in crate::widgets::render) fn split_pane_minimum(
    node: &ViewNode,
    horizontal: bool,
    mut intrinsic_minimum: impl FnMut(&ViewNode, bool) -> f32,
) -> f32 {
    let mut pending = vec![(node, false)];
    let mut minima = std::collections::HashMap::<crate::view::ViewId, f32>::new();
    while let Some((current, children_processed)) = pending.pop() {
        if !children_processed {
            pending.push((current, true));
            pending.extend(current.children.iter().rev().map(|child| (child, false)));
            continue;
        }

        let explicit = match &current.kind {
            ViewKind::LayoutLimits {
                min_width,
                min_height,
                ..
            } if horizontal => (*min_width).unwrap_or(0) as f32,
            ViewKind::LayoutLimits { min_height, .. } => (*min_height).unwrap_or(0) as f32,
            ViewKind::Frame { width, .. } if horizontal => (*width).unwrap_or(0) as f32,
            ViewKind::Frame { height, .. } => (*height).unwrap_or(0) as f32,
            ViewKind::RelativeFrame {
                min_width,
                min_height,
                ..
            } if horizontal => (*min_width).unwrap_or(0) as f32,
            ViewKind::RelativeFrame { min_height, .. } => (*min_height).unwrap_or(0) as f32,
            _ => 0.0,
        };
        let child_minimum = match &current.kind {
            ViewKind::Padding { insets, .. } => {
                let inset = if horizontal {
                    insets.left.saturating_add(insets.right)
                } else {
                    insets.top.saturating_add(insets.bottom)
                };
                current
                    .children
                    .first()
                    .and_then(|child| minima.get(&child.id))
                    .copied()
                    .unwrap_or(0.0)
                    + inset as f32
            }
            ViewKind::Stack { axis, spacing, .. } => stack_children_minimum(
                &current.children,
                &minima,
                horizontal,
                *axis == StackAxis::Horizontal,
                *spacing,
            ),
            ViewKind::AlignedStack { axis, spacing, .. } => stack_children_minimum(
                &current.children,
                &minima,
                horizontal,
                *axis == StackAxis::Horizontal,
                *spacing,
            ),
            ViewKind::HStack => {
                stack_children_minimum(&current.children, &minima, horizontal, true, 0)
            }
            ViewKind::VStack => {
                stack_children_minimum(&current.children, &minima, horizontal, false, 0)
            }
            ViewKind::SplitPane { axis, .. } => stack_children_minimum(
                &current.children,
                &minima,
                horizontal,
                *axis == StackAxis::Horizontal,
                0,
            ),
            _ if current.children.len() == 1 => current
                .children
                .first()
                .and_then(|child| minima.get(&child.id))
                .copied()
                .unwrap_or(0.0),
            _ => current
                .children
                .iter()
                .filter_map(|child| minima.get(&child.id).copied())
                .fold(0.0, f32::max),
        };
        let intrinsic = intrinsic_minimum(current, horizontal).max(0.0);
        minima.insert(current.id, explicit.max(child_minimum).max(intrinsic));
    }
    minima.get(&node.id).copied().unwrap_or(0.0)
}

fn stack_children_minimum(
    children: &[ViewNode],
    minima: &std::collections::HashMap<crate::view::ViewId, f32>,
    horizontal: bool,
    main_axis_horizontal: bool,
    spacing: u32,
) -> f32 {
    let along_main_axis = horizontal == main_axis_horizontal;
    let child_minimums = children
        .iter()
        .map(|child| minima.get(&child.id).copied().unwrap_or(0.0));
    if along_main_axis {
        child_minimums.sum::<f32>() + spacing as f32 * children.len().saturating_sub(1) as f32
    } else {
        child_minimums.fold(0.0, f32::max)
    }
}

impl WidgetRenderer {
    pub(in crate::widgets::render) fn intrinsic_split_pane_minimum(
        &mut self,
        node: &ViewNode,
        horizontal: bool,
    ) -> f32 {
        let density = self.theme.density.scale() as f32;
        match &node.kind {
            ViewKind::Button {
                label,
                icon_name,
                icon_gap,
                padding_x,
                padding_y,
                size,
                ..
            } => {
                let (font_size, horizontal_padding, minimum_height, vertical_padding) = match size {
                    ButtonSize::Small => (
                        self.theme.typography.button_small_size as f32,
                        20.0 * density,
                        28.0 * density,
                        12.0 * density,
                    ),
                    ButtonSize::Regular => (
                        self.theme.typography.button_regular_size as f32,
                        28.0 * density,
                        36.0 * density,
                        22.0 * density,
                    ),
                    ButtonSize::Large => (
                        self.theme.typography.button_large_size as f32,
                        36.0 * density,
                        44.0 * density,
                        28.0 * density,
                    ),
                };
                let horizontal_padding =
                    padding_x.map_or(horizontal_padding, |value| 2.0 * value as f32);
                let vertical_padding =
                    padding_y.map_or(vertical_padding, |value| 2.0 * value as f32);
                let text_width = self.measure_text(label, font_size).0;
                let height = minimum_height.max(font_size + vertical_padding);
                let has_visible_label = !label.is_empty() && icon_name.as_deref() != Some(label);
                if horizontal {
                    if icon_name.is_some() && !has_visible_label {
                        height
                    } else if icon_name.is_some() && has_visible_label {
                        let icon_size = (height * 0.58).clamp(15.0, 24.0);
                        icon_size + icon_gap.unwrap_or(8) as f32 + text_width + horizontal_padding
                    } else {
                        text_width + horizontal_padding
                    }
                } else {
                    height
                }
            }
            ViewKind::TextField { placeholder, .. } => {
                if horizontal {
                    let font_size = self.theme.typography.input_size as f32;
                    let hint_width = self.measure_text(placeholder, font_size).0;
                    96.0_f32.max((hint_width + 24.0 * density).min(240.0))
                } else {
                    (36.0 * density).max(
                        self.theme.typography.input_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                            + 12.0 * density,
                    )
                }
            }
            ViewKind::TextArea { placeholder, .. } => {
                if horizontal {
                    let font_size = self.theme.typography.input_size as f32;
                    let placeholder_width = self.measure_text(placeholder, font_size).0;
                    120.0_f32.max((placeholder_width + 24.0 * density).min(280.0))
                } else {
                    (48.0 * density).max(
                        self.theme.typography.input_size as f32 * TEXT_LINE_HEIGHT_FACTOR
                            + 24.0 * density,
                    )
                }
            }
            ViewKind::SelectableText(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::StyledText { text, .. } => {
                let font_size = match &node.kind {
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
                if let ViewKind::StyledText {
                    line_height,
                    letter_spacing,
                    ..
                } = &node.kind
                {
                    let measured = self.measure_text_with_metrics(
                        text,
                        font_size,
                        *line_height,
                        *letter_spacing,
                        None,
                    );
                    return if horizontal {
                        measured.0.min(96.0).max(font_size)
                    } else {
                        measured.1.max(1.0)
                    };
                }
                if horizontal {
                    self.measure_text(text, font_size)
                        .0
                        .min(96.0)
                        .max(font_size)
                } else {
                    (font_size * TEXT_LINE_HEIGHT_FACTOR).max(1.0)
                }
            }
            ViewKind::Text(_) | ViewKind::Title(_) | ViewKind::Caption(_) => {
                let (text, font_size) = match &node.kind {
                    ViewKind::Text(text) => (text.as_str(), self.theme.typography.body_size as f32),
                    ViewKind::Title(text) => {
                        (text.as_str(), self.theme.typography.title_size as f32)
                    }
                    ViewKind::Caption(text) => {
                        (text.as_str(), self.theme.typography.caption_size as f32)
                    }
                    _ => unreachable!(),
                };
                if horizontal {
                    self.measure_text(text, font_size)
                        .0
                        .min(96.0)
                        .max(font_size)
                } else {
                    (font_size * TEXT_LINE_HEIGHT_FACTOR).max(1.0)
                }
            }
            ViewKind::ProgressBar { .. } => {
                if horizontal {
                    48.0 * density
                } else {
                    8.0 * density
                }
            }
            ViewKind::Slider { .. } => {
                if horizontal {
                    96.0
                } else {
                    32.0 * density
                }
            }
            ViewKind::Select { .. } => {
                if horizontal {
                    144.0
                } else {
                    36.0 * density
                }
            }
            ViewKind::Canvas { .. } => {
                if horizontal {
                    96.0
                } else {
                    72.0
                }
            }
            ViewKind::Checkbox { label, .. } => {
                if horizontal {
                    let font_size = self.theme.typography.body_size as f32;
                    self.measure_text(label, font_size).0 + 42.0 * density
                } else {
                    32.0 * density
                }
            }
            ViewKind::RadioButton { label, .. } => {
                if horizontal {
                    self.measure_text(label, self.theme.typography.body_size as f32)
                        .0
                        + 36.0 * density
                } else {
                    (self.theme.typography.body_size as f32 * TEXT_LINE_HEIGHT_FACTOR)
                        .max(32.0 * density)
                }
            }
            ViewKind::Switch { .. } => {
                if horizontal {
                    40.0 * density
                } else {
                    22.0 * density
                }
            }
            ViewKind::Spinner { size } => *size as f32,
            _ => 0.0,
        }
    }
}
