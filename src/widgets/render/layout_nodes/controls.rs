use super::super::*;

#[path = "controls_tail.rs"]
mod controls_tail;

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
            ViewKind::Canvas { .. } | ViewKind::NativeSurface { .. } => self.upsert_layout_node(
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
                let default_height = if self.theme.density == crate::theme::UiDensity::Comfortable {
                    44.0
                } else {
                    32.0
                };
                let box_height = height.unwrap_or(default_height);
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
            ViewKind::PieMenu { radius, .. } => {
                let extent = (f64::from(*radius) * 2.0).clamp(64.0, 2048.0) as f32;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(extent),
                            height: length(extent),
                        },
                        min_size: LayoutSize {
                            width: length(64.0),
                            height: length(64.0),
                        },
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            _ => return self.create_control_layout_node_tail(layout, node, parent_is_horizontal),
        };
        Ok(Some(node_id?))
    }
}
