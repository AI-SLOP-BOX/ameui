use super::super::*;

impl WidgetRenderer {
    pub(super) fn create_control_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<Option<taffy::NodeId>, String> {
        let node_id = match &node.kind {
            ViewKind::Markdown { spans } => {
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
                // REQ-442: all-digit runs with `font_feature: "tnum"` use the
                // fixed per-digit advance instead of the proportional width.
                let width = self.tabular_display_width(spans, &text, font_size, width);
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
                )
            }
            ViewKind::ProgressBar { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(8.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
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
                    // Canvases have no intrinsic size: they take their slot
                    // from an explicit frame, flex grow, or the parent's
                    // definite height. A minimum height here would override
                    // smaller declared frames and distort host textures.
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
            ViewKind::Timeline { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(120.0),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::CurveEditor { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::CURVE_EDITOR_DEFAULT_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::CURVE_EDITOR_MIN_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::GradientPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::FontPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(
                            crate::widgets::FONT_PICKER_MAX_ROWS as f32
                                * crate::widgets::FONT_PICKER_ROW_HEIGHT,
                        ),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::FONT_PICKER_ROW_HEIGHT * 3.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Diff { rows, .. } => {
                let row_height = compact_control_height(self.theme.body_font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        min_size: LayoutSize {
                            width: length(320.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::DatePicker { .. } => {
                // Header row (nav buttons + label) plus a six-week day grid:
                // 7 columns of 30px cells with 4px insets. Keep that 232px
                // intrinsic size so wide panels render exactly as before, but
                // cap the cross axis at the parent's content width (REQ-470):
                // a 240px panel with 8px padding only has 224px to give, and a
                // fixed-width picker used to spill 8px past its parent.
                let width = 4.0 + 7.0 * 32.0 + 4.0;
                let height = 30.0 + 24.0 + 6.0 * 30.0 + 4.0;
                let node_id = self.upsert_layout_node(
                    layout,
                    node,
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
                    parent_is_horizontal,
                )?;
                // The percentage cap handles column parents (the common case);
                // the shrink helper keeps row parents from forcing the picker
                // past the same limit.
                layout.set_flex_shrink(node_id, 1.0)?;
                Ok(node_id)
            }
            ViewKind::Badge { text, tone: _ } => {
                let font_size = self.theme.caption_font_size;
                let (text_width, text_height) = self.measure_text(text, font_size);
                let height = 22.0f32.max(text_height + 8.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            // Ceil text_width so taffy layout rounding never
                            // shrinks bounds below measured text width and
                            // triggers spurious ellipsis (REQ-644).
                            width: length(text_width.ceil() + 16.0),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Pagination { .. } => {
                // ◀ page/total ▶ on a compact 32px row.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(32.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Accordion { expanded, .. } => {
                // The header row; the body (child slot 0) is hidden via
                // display when the node-scoped state says collapsed.
                let child_layout =
                    self.create_layout_node_in_parent(layout, &node.children[0], false)?;
                let expanded_now = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*expanded);
                layout.set_display(
                    child_layout,
                    if expanded_now {
                        taffy::style::Display::Flex
                    } else {
                        taffy::style::Display::None
                    },
                )?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Column,
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: taffy::style::Dimension::auto(),
                        },
                        // The header row is painted by the indicators path, not
                        // by a layout child; account for it here so the node
                        // reserves 36px for the header even when collapsed and
                        // sibling layout math matches the painted geometry.
                        padding: taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(0.0),
                            right: taffy::style::LengthPercentage::length(0.0),
                            top: taffy::style::LengthPercentage::length(36.0),
                            bottom: taffy::style::LengthPercentage::length(0.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[child_layout],
                    parent_is_horizontal,
                )
            }
            ViewKind::Stepper { .. } => {
                // [-] [value] [+] on one 28px row; the value segment flexes.
                // REQ-486: in a narrow panel keep the whole row inside the
                // parent's content width; the value segment shrinks instead.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(28.0),
                        },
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
            ViewKind::ColorPicker { .. } => {
                // Fixed presentation: a 196x148 saturation/value field, a 12px
                // hue bar, and 8px gutters, plus 4px border padding.
                let width = 204.0;
                let height = 4.0 + 148.0 + 8.0 + 12.0;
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
            // REQ-714: the shipped slider box is 32px tall; `.height()` moves
            // both the preferred size and the floor so a compact DAW strip can
            // ask for 20px without the old 32px minimum fighting it.
            ViewKind::Slider { height, .. } => {
                let box_height = height.unwrap_or(32.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: length(box_height),
                        },
                        min_size: LayoutSize {
                            width: length(48.0),
                            height: length(box_height),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            // REQ-next: a rotary knob sizes its dial from laid-out bounds.
            // Give it a square default footprint so a declarative
            // `Knob(...)` is visible without a manual `.frame(...)` wrapper.
            ViewKind::Knob { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(72.0),
                        height: length(72.0),
                    },
                    min_size: LayoutSize {
                        width: length(40.0),
                        height: length(40.0),
                    },
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Select { options, .. } => {
                let control_height = if parent_is_horizontal {
                    compact_control_height(self.theme.body_font_size)
                        .max(36.0 * self.theme.density.scale() as f32)
                } else {
                    compact_control_height(self.theme.body_font_size)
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
                        flex_grow: if parent_is_horizontal { 0.0 } else { 1.0 },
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
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Skeleton { width, height, .. }
            | ViewKind::Svg { width, height, .. }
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
                let (_, min_height, _) = match size {
                    ButtonSize::Small => (0.75, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 44.0 * density, 16.0 * density),
                };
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
                ..
            } => {
                // These size ratios preserve the built-in scale at the default
                // 16px body token while letting custom themes scale button text.
                // Density scales control dimensions; typography stays put.
                let density = self.theme.density.scale() as f32;
                let (font_scale, horizontal_padding, min_height, vertical_padding): (
                    f32,
                    f32,
                    f32,
                    f32,
                ) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                let font_size = self.theme.body_font_size * font_scale;
                let height = min_height.max(font_size * 1.35 + vertical_padding);
                let has_visible_label =
                    !label.is_empty() && icon_name.as_deref() != Some(label.as_str());
                let icon_size = (height * 0.58).clamp(15.0, 24.0);
                let icon_gap = 8.0;
                let width = if icon_name.is_some() && !has_visible_label {
                    // Icon-only buttons square off around the glyph so capsule radii form a true circle.
                    height
                } else if icon_name.is_some() {
                    let (text_width, _) = self.measure_text(label, font_size);
                    icon_size + icon_gap + text_width + horizontal_padding
                } else {
                    let (text_width, _) = self.measure_text(label, font_size);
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
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 42.0),
                            height: length(compact_control_height(font_size)),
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
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 58.0),
                            height: length(compact_control_height(font_size)),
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
                let min_height = compact_control_height(self.theme.body_font_size)
                    .max(36.0 * self.theme.density.scale() as f32);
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
