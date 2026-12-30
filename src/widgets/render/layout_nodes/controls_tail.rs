use super::super::*;

impl WidgetRenderer {
    pub(super) fn create_control_layout_node_tail(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<Option<taffy::NodeId>, String> {
        let node_id = match &node.kind {
            ViewKind::Select { options, .. } => {
                let touch_floor = if self.theme.density == crate::theme::UiDensity::Comfortable {
                    44.0
                } else {
                    0.0
                };
                let control_height = if parent_is_horizontal {
                    compact_control_height(self.theme.body_font_size)
                        .max(36.0 * self.theme.density.scale() as f32)
                        .max(touch_floor)
                } else {
                    compact_control_height(self.theme.body_font_size).max(touch_floor)
                };
                let font_size = self.theme.body_font_size;
                let max_opt_w = options
                    .iter()
                    .map(|opt| self.measure_text(&opt.label, font_size).0)
                    .fold(0.0_f32, f32::max);
                let intrinsic_w = (max_opt_w + 48.0).max(88.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: if parent_is_horizontal {
                                length(intrinsic_w)
                            } else {
                                taffy::style::Dimension::auto()
                            },
                            height: length(control_height),
                        },
                        min_size: LayoutSize {
                            width: length(if parent_is_horizontal { 80.0 } else { 144.0 }),
                            height: length(control_height),
                        },
                        // Keep compact single-line height in a VStack so sibling
                        // Spacers receive the extra vertical space (mirrors TextField).
                        flex_grow: 0.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::CommandPalette { .. } => {
                // REQ-481: keep the 320px intrinsic size for wide panels, but
                // let a narrow modal clamp the palette to its parent width.
                // The old 320px min-width made the palette itself overflow by
                // 124px in a 260px panel.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: length(crate::widgets::palette_default_height()),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(crate::widgets::palette_min_height()),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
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
                    flex_basis: length(0.0),
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Skeleton { width, height, .. }
            | ViewKind::Svg { width, height, .. }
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
            ViewKind::Image { width, height, .. } => {
                let auto_w = *width == 0;
                let auto_h = *height == 0;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: if auto_w {
                                taffy::style::Dimension::auto()
                            } else {
                                length(*width as f32)
                            },
                            height: if auto_h {
                                taffy::style::Dimension::auto()
                            } else {
                                length(*height as f32)
                            },
                        },
                        flex_grow: if auto_w || auto_h { 1.0 } else { 0.0 },
                        flex_shrink: if auto_w || auto_h { 1.0 } else { 0.0 },
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Button {
                swatch_color: Some(_),
                ..
            } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::length(32.0),
                        height: taffy::style::LengthPercentageAuto::length(32.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button { label, size, .. } if !node.children.is_empty() => {
                // REQ-380: a Button with a view payload (Pressable) is a
                // transparent click target for arbitrary layouts — it must not
                // force intrinsic padding or centering onto its child subtree.
                // Zero padding and start-justification keep icon+text rows and
                // navigation lists exactly where the child placed them.
                let density = self.theme.density.scale() as f32;
                let (_, base_min_height, _) = match size {
                    ButtonSize::Small => (0.75, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 44.0 * density, 16.0 * density),
                };
                let touch_floor = if self.theme.density == crate::theme::UiDensity::Comfortable
                    && !matches!(size, ButtonSize::Small)
                {
                    44.0
                } else {
                    0.0
                };
                let min_height = base_min_height.max(touch_floor);
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: taffy::style::Dimension::auto(),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(min_height),
                        },
                        align_items: taffy::AlignItems::CENTER,
                        justify_content: taffy::JustifyContent::FLEX_START,
                        padding: taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(0.0),
                            right: taffy::style::LengthPercentage::length(0.0),
                            top: taffy::style::LengthPercentage::length(0.0),
                            bottom: taffy::style::LengthPercentage::length(0.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &children,
                    parent_is_horizontal,
                )
            }
            ViewKind::Button {
                label,
                size,
                icon_name,
                action_value,
                custom_padding,
                ..
            } => {
                // These size ratios preserve the built-in scale at the default
                // 16px body token while letting custom themes scale button text.
                // Density scales control dimensions; typography stays put.
                let density = self.theme.density.scale() as f32;
                let (font_scale, mut horizontal_padding, min_height, mut vertical_padding): (
                    f32,
                    f32,
                    f32,
                    f32,
                ) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                if let Some(padding) = custom_padding {
                    horizontal_padding = *padding;
                    vertical_padding = *padding;
                }
                let touch_floor = if self.theme.density == crate::theme::UiDensity::Comfortable
                    && !matches!(size, ButtonSize::Small)
                {
                    44.0
                } else {
                    0.0
                };
                let font_size = self.theme.body_font_size * font_scale;
                let height = min_height
                    .max(font_size * 1.35 + vertical_padding)
                    .max(touch_floor);
                let has_visible_label =
                    !label.is_empty() && icon_name.as_deref() != Some(label.as_str());
                let icon_size = (height * 0.58).clamp(15.0, 24.0);
                let icon_gap = 8.0;
                let width = if icon_name.is_some() && !has_visible_label {
                    // Icon-only buttons square off around the glyph so capsule radii form a true circle.
                    height
                } else if icon_name.is_some() {
                    let (text_width, _) = self.measure_text(label, font_size);
                    (icon_size + icon_gap + text_width + horizontal_padding).ceil()
                } else {
                    let (text_width, _) = self.measure_text(label, font_size);
                    (text_width + horizontal_padding).ceil().max(touch_floor)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        // Preserve intrinsic width for plain action buttons so
                        // sibling Spacers in an HStack cannot compress labels.
                        min_size: LayoutSize {
                            width: if action_value.is_some() {
                                length(0.0)
                            } else {
                                length(width)
                            },
                            height: length(height),
                        },
                        // REQ-489: RadioGroup lowers to tone-switched Buttons
                        // carrying the radio id as `action_value`. Cap those
                        // fixed-width option rows to the panel so a long label
                        // cannot overflow; REQ-419 already ellipsizes the label
                        // to the clamped bounds. Plain action buttons keep the
                        // old overflow/clip behavior.
                        max_size: LayoutSize {
                            width: if action_value.is_some() {
                                taffy::style::LengthPercentageAuto::percent(1.0)
                            } else {
                                taffy::style::LengthPercentageAuto::auto()
                            },
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: if action_value.is_some() { 1.0 } else { 0.0 },
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Checkbox { label, .. } => {
                let font_size = self.theme.body_font_size;
                let (text_width, _) = self.measure_text(label, font_size);
                let height = if self.theme.density == crate::theme::UiDensity::Comfortable {
                    compact_control_height(font_size).max(44.0)
                } else {
                    compact_control_height(font_size)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 42.0),
                            height: length(height),
                        },
                        // REQ-415: a long label must not push the checkbox past
                        // a parent MaxWidth constraint (e.g. MaxWidth(220)).
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Switch { label, .. } => {
                let font_size = self.theme.body_font_size;
                let (text_width, _) = self.measure_text(label, font_size);
                let height = if self.theme.density == crate::theme::UiDensity::Comfortable {
                    compact_control_height(font_size).max(44.0)
                } else {
                    compact_control_height(font_size)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 58.0),
                            height: length(height),
                        },
                        // REQ-485: match Checkbox (REQ-415) — a long label must
                        // not push the switch past a narrow parent's bounds.
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextField { .. } => {
                // Share Select and Checkbox's compact line-box height so a
                // settings row does not grow just because it contains an input.
                let touch_floor = if self.theme.density == crate::theme::UiDensity::Comfortable {
                    44.0
                } else {
                    0.0
                };
                let min_height = compact_control_height(self.theme.body_font_size)
                    .max(36.0 * self.theme.density.scale() as f32)
                    .max(touch_floor);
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
                        // Grow horizontally in an HStack, but keep compact single-line
                        // height in a VStack so sibling Spacers receive the extra height.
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
                        height: length((self.theme.body_font_size * 1.35 + 24.0).max(48.0)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            _ => return Ok(None),
        }?;
        self.layout_nodes.insert(node.id, node_id);
        Ok(Some(node_id))
    }
}
