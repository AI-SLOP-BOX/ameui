//! Flex, grid, and conditional container layout construction.

use super::*;
use unicode_segmentation::UnicodeSegmentation;

const CARD_WORD_WRAP_GUARD: f32 = 20.0;

fn has_explicit_card_padding(node: &ViewNode) -> bool {
    // A direct Padding child is the caller's explicit card inset. Do not stack
    // the theme's panel padding on top of it, which makes small pills and rows
    // unexpectedly tall and wide.
    node.children.len() == 1 && matches!(node.children[0].kind, ViewKind::Padding { .. })
}

impl WidgetRenderer {
    fn min_unbreakable_text_width(&mut self, text: &str, font_size: f32) -> f32 {
        let segments: Vec<_> = text
            .split(|character: char| {
                character.is_whitespace() || matches!(character, '_' | '-' | '.' | '/' | ':' | '\\')
            })
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.len() > 1 {
            segments
                .into_iter()
                .map(|segment| self.measure_text(segment, font_size).0)
                .fold(0.0, f32::max)
        } else if text
            .chars()
            .any(|character| matches!(character as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF))
        {
            text.graphemes(true)
                .map(|grapheme| self.measure_text(grapheme, font_size).0)
                .fold(0.0, f32::max)
        } else {
            self.measure_text(text, font_size).0
        }
    }

    fn card_min_content_width(&mut self, node: &ViewNode) -> f32 {
        let child_width = || 0.0_f32;
        match &node.kind {
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text) => {
                let font_size = match &node.kind {
                    ViewKind::Title(_) => self.theme.typography.title_size as f32,
                    ViewKind::Caption(_) => self.theme.typography.caption_size as f32,
                    _ => self.theme.typography.body_size as f32,
                };
                // The shaped advance width underestimates the effective wrap
                // boundary in compact cards; reserve the measured guard so a
                // final letter cannot fall onto its own line (e.g. "Common").
                self.min_unbreakable_text_width(text, font_size) + CARD_WORD_WRAP_GUARD
            }
            ViewKind::TextSized { text, size, .. } => {
                self.min_unbreakable_text_width(text, *size as f32) + CARD_WORD_WRAP_GUARD
            }
            ViewKind::StyledText {
                text,
                size,
                role,
                line_height: _,
                letter_spacing,
            } => {
                let font_size = size.map_or_else(
                    || match role {
                        crate::view::TextRole::Title => self.theme.typography.title_size as f32,
                        crate::view::TextRole::Caption => self.theme.typography.caption_size as f32,
                        crate::view::TextRole::Body | crate::view::TextRole::Accent => {
                            self.theme.typography.body_size as f32
                        }
                    },
                    |size| size as f32,
                );
                self.measure_text_with_metrics(text, font_size, None, *letter_spacing, None)
                    .0
                    + CARD_WORD_WRAP_GUARD
            }
            ViewKind::Padding { insets, .. } => {
                node.children
                    .iter()
                    .map(|child| self.card_min_content_width(child))
                    .fold(child_width(), f32::max)
                    + insets.left as f32
                    + insets.right as f32
            }
            ViewKind::Card | ViewKind::CardStyled { .. } | ViewKind::ActionCard { .. } => {
                let panel_padding = if has_explicit_card_padding(node) {
                    0.0
                } else {
                    self.theme.panel_padding_x as f32
                };
                node.children
                    .iter()
                    .map(|child| self.card_min_content_width(child))
                    .fold(child_width(), f32::max)
                    + 2.0 * panel_padding
            }
            ViewKind::HStack
            | ViewKind::Stack {
                axis: StackAxis::Horizontal,
                ..
            } => {
                node.children
                    .iter()
                    .map(|child| self.card_min_content_width(child))
                    .sum::<f32>()
                    + 10.0 * node.children.len().saturating_sub(1) as f32
            }
            _ => node
                .children
                .iter()
                .map(|child| self.card_min_content_width(child))
                .fold(child_width(), f32::max),
        }
    }

    pub(super) fn create_container_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
        intrinsic_width_context: bool,
        parent_is_grid: bool,
    ) -> Result<taffy::NodeId, String> {
        match &node.kind {
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::Grid { .. }
            | ViewKind::AdaptiveGrid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::TextAlignment { .. }
            | ViewKind::ActionCard { .. }
            // This wrapper gets the child's natural layout box and registers
            // interaction metadata elsewhere; adding padding or a surface
            // here would reintroduce the hidden-button layout bug it replaces.
            | ViewKind::ActionArea { .. }
            | ViewKind::Material { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::CursorRegion { .. }
            | ViewKind::NotificationToast { .. }
            | ViewKind::FocusScope { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => {
                let is_wrap = matches!(node.kind, ViewKind::Wrap { .. });
                let horizontal = matches!(&node.kind, ViewKind::HStack | ViewKind::Wrap { .. })
                    || (matches!(&node.kind, ViewKind::ForEach) && parent_is_horizontal)
                    || matches!(
                        &node.kind,
                        ViewKind::Stack {
                            axis: StackAxis::Horizontal,
                            ..
                        }
                        | ViewKind::AlignedStack {
                            axis: StackAxis::Horizontal,
                            ..
                        }
                    );
                let grid_columns = match &node.kind {
                    ViewKind::Grid { columns, .. } => Some(*columns as usize),
                    _ => None,
                };
                let adaptive_grid = match &node.kind {
                    ViewKind::AdaptiveGrid {
                        min_item_width,
                        max_item_width,
                        max_columns,
                        ..
                    } => Some((*min_item_width, *max_item_width, *max_columns)),
                    _ => None,
                };
                let is_grid = grid_columns.is_some() || adaptive_grid.is_some();
                let child_is_horizontal = if matches!(&node.kind, ViewKind::Conditional { .. }) {
                    parent_is_horizontal
                } else {
                    horizontal || is_grid
                };
                let mut flattened_each = Vec::new();
                let mut children = Vec::new();
                // Centered dialogs are shrink-wrapped. Carry that context
                // through nested stacks so text supplies its measured width
                // instead of resolving to zero-width `auto`.
                let child_intrinsic_width_context =
                    intrinsic_width_context || matches!(node.kind, ViewKind::Center);
                let previous_aligned_row = self.active_text_alignment_fills_row;
                self.active_text_alignment_fills_row =
                    previous_aligned_row || (parent_is_horizontal && matches!(node.kind, ViewKind::TextAlignment { .. }));
                let child_result = (|| {
                    for child in &node.children {
                        if is_grid && matches!(child.kind, ViewKind::ForEach) {
                            // ForEach is a source-level container, not a visual
                            // grid item. Put its repeated children directly into
                            // the grid so every collection card gets its own cell.
                            flattened_each.push(child);
                            for item in &child.children {
                                children.push(self.create_layout_node_with_intrinsic_width(
                                    layout,
                                    item,
                                    child_is_horizontal,
                                    child_intrinsic_width_context,
                                    parent_is_grid || is_grid,
                                )?);
                            }
                        } else {
                            children.push(self.create_layout_node_with_intrinsic_width(
                                layout,
                                child,
                                child_is_horizontal,
                                child_intrinsic_width_context,
                                parent_is_grid || is_grid,
                            )?);
                        }
                    }
                    Ok::<(), String>(())
                })();
                self.active_text_alignment_fills_row = previous_aligned_row;
                child_result?;
                // A false `If` without an `else` has no child. Keeping its
                // zero-sized wrapper in a stack still consumes the parent's
                // `gap`, creating visible holes between neighboring views.
                // Exclude that inactive branch from flex/grid layout entirely.
                let empty_conditional =
                    matches!(node.kind, ViewKind::Conditional { .. }) && children.is_empty();
                let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
                    && node
                        .children
                        .first()
                        .is_some_and(|child| matches!(child.kind, ViewKind::Overlay { .. }));
                if conditional_overlay && let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, true, false)?;
                }
                let centered = matches!(&node.kind, ViewKind::Center);
                let fills_aligned_text_row =
                    parent_is_horizontal && matches!(node.kind, ViewKind::TextAlignment { .. });
                let table_in_horizontal_pane =
                    parent_is_horizontal && self.table_subtree_nodes.contains(&node.id);
                let card = matches!(
                    &node.kind,
                    ViewKind::Card
                        | ViewKind::CardStyled { .. }
                        | ViewKind::ActionCard { .. }
                );
                let apply_theme_card_padding = card && !has_explicit_card_padding(node);
                // A grid card's root width alone is not enough: nested HStack /
                // VStack nodes can still flex-shrink their text descendants to
                // zero. Carry the grid-item constraint down the whole subtree
                // and give each descendant its recursively measured min-content
                // width so Taffy cannot collapse an inner text column.
                let min_content_width = (parent_is_grid
                    || (card && parent_is_horizontal))
                    .then(|| self.card_min_content_width(node));
                let stack_spacing = match &node.kind {
                    ViewKind::Stack { spacing, .. }
                    | ViewKind::AlignedStack { spacing, .. } => *spacing as f32,
                    ViewKind::Grid { spacing, .. } | ViewKind::AdaptiveGrid { spacing, .. } => {
                        *spacing as f32
                    }
                    ViewKind::Wrap { item_spacing, .. } => *item_spacing as f32,
                    _ if horizontal => 10.0,
                    _ => 12.0,
                };
                let style = FlexStyle {
                    display: if empty_conditional {
                        taffy::Display::None
                    } else if is_grid {
                        taffy::Display::Grid
                    } else {
                        taffy::Display::Flex
                    },
                    flex_direction: if horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    flex_wrap: if is_wrap {
                        taffy::FlexWrap::Wrap
                    } else {
                        taffy::FlexWrap::NoWrap
                    },
                    size: LayoutSize {
                        width: if is_wrap || adaptive_grid.is_some() {
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            taffy::style::Dimension::auto()
                        },
                        height: taffy::style::Dimension::auto(),
                    },
                    align_items: match &node.kind {
                        ViewKind::AlignedStack { align_items: alignment, .. } => match alignment {
                            crate::view::CrossAlignment::Start => taffy::AlignItems::FLEX_START,
                            crate::view::CrossAlignment::Center => taffy::AlignItems::CENTER,
                            crate::view::CrossAlignment::End => taffy::AlignItems::FLEX_END,
                            crate::view::CrossAlignment::Stretch => taffy::AlignItems::STRETCH,
                            crate::view::CrossAlignment::Baseline => taffy::AlignItems::BASELINE,
                        },
                        _ if centered => taffy::AlignItems::CENTER,
                        _ if card => taffy::AlignItems::STRETCH,
                        _ if is_wrap => {
                            // Wrap is an inline-flow primitive; baseline alignment keeps text and controls on one reading line.
                            taffy::AlignItems::BASELINE
                        }
                        _ if horizontal => taffy::AlignItems::FLEX_START,
                        _ => taffy::AlignItems::STRETCH,
                    },
                    justify_content: if centered {
                        taffy::JustifyContent::CENTER
                    } else {
                        taffy::JustifyContent::FLEX_START
                    },
                    gap: LayoutSize {
                        width: length(if let ViewKind::Wrap { item_spacing, .. } = &node.kind {
                            *item_spacing as f32
                        } else if horizontal || is_grid {
                            stack_spacing
                        } else {
                            0.0
                        }),
                        height: length(if let ViewKind::Wrap { line_spacing, .. } = &node.kind {
                            *line_spacing as f32
                        } else if is_grid {
                            stack_spacing
                        } else if horizontal || centered {
                            0.0
                        } else if card {
                            12.0
                        } else {
                            stack_spacing
                        }),
                    },
                    // Containers must be allowed to honor a parent's available
                    // width. Intrinsic min-content widths on nested cards and
                    // stacks otherwise make desktop columns overflow when the
                    // window is resized smaller.
                    min_size: LayoutSize {
                        width: length(min_content_width.unwrap_or(0.0)),
                        height: length(0.0),
                    },
                    // A semantic Table used as a child of an HStack is a data
                    // pane, so give it the remaining width. Keeping this on the
                    // table node (instead of its rows) ensures flex columns see
                    // the actual pane width before their tracks are measured.
                    flex_basis: if table_in_horizontal_pane || fills_aligned_text_row {
                        length(0.0)
                    } else {
                        taffy::style::Dimension::auto()
                    },
                    flex_shrink: if is_wrap || table_in_horizontal_pane || fills_aligned_text_row {
                        1.0
                    } else {
                        0.0
                    },
                    padding: if apply_theme_card_padding {
                        let panel_padding_x = self.theme.panel_padding_x as f32;
                        let panel_padding_y = self.theme.panel_padding_y as f32;
                        taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(panel_padding_x),
                            right: taffy::style::LengthPercentage::length(panel_padding_x),
                            top: taffy::style::LengthPercentage::length(panel_padding_y),
                            bottom: taffy::style::LengthPercentage::length(panel_padding_y),
                        }
                    } else {
                        taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(0.0),
                            right: taffy::style::LengthPercentage::length(0.0),
                            top: taffy::style::LengthPercentage::length(0.0),
                            bottom: taffy::style::LengthPercentage::length(0.0),
                        }
                    },
                    // An explicit text alignment in a horizontal row needs the
                    // row's allocated width; otherwise right/center alignment
                    // only operates inside the text's natural-width box.
                    flex_grow: if centered
                        || conditional_overlay
                        || table_in_horizontal_pane
                        || fills_aligned_text_row
                    {
                        1.0
                    } else {
                        0.0
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::auto(),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    align_self: (parent_is_horizontal && card)
                        .then_some(taffy::AlignSelf::STRETCH),
                    grid_template_columns: if let Some(columns) = grid_columns {
                        // A bare `fr` track has a zero minimum in Taffy. Keep
                        // fixed columns at their cards' min-content width so a
                        // word's final glyph cannot spill onto its own line.
                        vec![
                            taffy::prelude::minmax(
                                taffy::style::MinTrackSizingFunction::auto(),
                                taffy::prelude::fr(1.0),
                            );
                            columns
                        ]
                    } else if let Some((min_width, max_width, _)) = adaptive_grid {
                        let max_track = max_width.map_or_else(
                            || taffy::prelude::fr(1.0f32),
                            |width| taffy::style::LengthPercentage::length(width as f32).into(),
                        );
                        vec![taffy::prelude::repeat(
                            "auto-fit",
                            vec![taffy::prelude::minmax(
                                taffy::style::LengthPercentage::length(min_width as f32).into(),
                                max_track,
                            )],
                        )]
                    } else {
                        Vec::new()
                    },
                    grid_auto_rows: if is_grid {
                        vec![taffy::prelude::auto()]
                    } else {
                        Vec::new()
                    },
                    grid_auto_flow: taffy::style::GridAutoFlow::Row,
                    ..Default::default()
                };
                let layout_node =
                    self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)?;
                for each in flattened_each {
                    // Grid owns the repeated items as direct layout children.
                    // Keep the source wrapper mapped for tree traversal, and
                    // mark it so painting uses the Grid origin instead of
                    // applying this shared node's relative offset twice.
                    self.layout_nodes.insert(each.id, layout_node);
                    self.flattened_grid_for_each_nodes.insert(each.id);
                    self.retained_layout_nodes
                        .insert(each.identity.clone(), layout_node);
                    self.active_layout_paths.insert(each.identity.clone());
                }
                Ok(layout_node)
            }
            _ => Err("container layout builder received a non-container view".to_owned()),
        }
    }
}
