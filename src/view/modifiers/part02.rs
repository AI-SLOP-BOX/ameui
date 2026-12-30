use super::*;

impl View {
    pub(crate) fn table_with_pinned_columns(
        id: String,
        viewport_width: u32,
        frozen_columns: usize,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        if id.trim().is_empty() || id.len() > 96 {
            return Err("table scroll ID must contain 1–96 bytes".to_owned());
        }
        if viewport_width == 0 || viewport_width > 32_768 {
            return Err("table viewport width must be between 1 and 32768".to_owned());
        }
        if row_height == 0 || height <= row_height {
            return Err("table height must exceed a positive row height".to_owned());
        }
        if columns.is_empty()
            || columns.len() > 64
            || columns
                .iter()
                .any(|column| column.width.is_none_or(|width| width == 0))
        {
            return Err(
                "horizontally scrollable tables require 1–64 columns with positive explicit widths"
                    .to_owned(),
            );
        }
        let content_width = columns
            .iter()
            .filter_map(|column| column.width)
            .try_fold(0_u32, u32::checked_add)
            .ok_or_else(|| "table content width overflowed".to_owned())?;
        if content_width > 32_768 {
            return Err("table content width must not exceed 32768".to_owned());
        }
        let frozen_width = columns
            .iter()
            .take(frozen_columns)
            .filter_map(|column| column.width)
            .fold(0_u32, u32::saturating_add);
        if frozen_columns > columns.len() {
            return Err("frozen columns cannot exceed table column count".to_owned());
        }
        if frozen_columns > 0 && frozen_width >= viewport_width {
            return Err("frozen columns must leave visible width for scrolling columns".to_owned());
        }

        let rows = rows.into_iter().collect::<Vec<_>>();
        if let Some((index, (_, cells))) = rows
            .iter()
            .enumerate()
            .find(|(_, (_, cells))| cells.len() != columns.len())
        {
            // Reject malformed rows before splitting pinned and scrolling cells;
            // silently accepting them shifts every following cell under the wrong header.
            return Err(format!(
                "table row {index} has {} cells, expected {}",
                cells.len(),
                columns.len()
            ));
        }

        let mut header_cells = columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                View::table_column_track(
                    index as u32,
                    column.width,
                    true,
                    View::Caption(column.title.clone()),
                )
            })
            .collect::<Vec<_>>();
        let mut sync_ids = Vec::new();
        let header = if frozen_columns > 0 {
            let scrolling = if header_cells.len() >= frozen_columns {
                header_cells.split_off(frozen_columns)
            } else {
                Vec::new()
            };
            let header_scroll_id = format!("{id}.header");
            sync_ids.push(header_scroll_id.clone());
            View::HStack(vec![
                View::HStack(header_cells),
                View::horizontal_scroll_view_synced(
                    viewport_width - frozen_width,
                    header_scroll_id,
                    vec![View::HStack(scrolling).frame(Some(content_width - frozen_width), None)],
                ),
            ])
        } else {
            View::horizontal_scroll_view_synced(
                viewport_width,
                format!("{id}.header"),
                vec![View::HStack(header_cells).frame(Some(content_width), None)],
            )
        }
        .frame(Some(viewport_width), Some(row_height));

        let row_views = rows.into_iter().enumerate().map(|(index, (key, cells))| {
            let mut row_cells = cells
                .into_iter()
                .enumerate()
                .map(|(column_index, cell)| {
                    if let Some(column) = columns.get(column_index) {
                        View::table_column_track(column_index as u32, column.width, false, cell)
                    } else {
                        cell
                    }
                })
                .collect::<Vec<_>>();
            let row = if frozen_columns > 0 {
                let scrolling = if row_cells.len() >= frozen_columns {
                    row_cells.split_off(frozen_columns)
                } else {
                    Vec::new()
                };
                let row_scroll_id = format!("{id}.row.{index}");
                sync_ids.push(row_scroll_id.clone());
                View::HStack(vec![
                    View::HStack(row_cells),
                    View::horizontal_scroll_view_synced(
                        viewport_width - frozen_width,
                        row_scroll_id,
                        vec![
                            View::HStack(scrolling).frame(Some(content_width - frozen_width), None),
                        ],
                    ),
                ])
            } else {
                View::horizontal_scroll_view_synced(
                    viewport_width,
                    format!("{id}.row.{index}"),
                    vec![View::HStack(row_cells).frame(Some(content_width), None)],
                )
            };
            (key, row.frame(Some(viewport_width), Some(row_height)))
        });
        let body = Self::virtual_list(height.saturating_sub(row_height), row_height, 2, row_views);

        if frozen_columns > 0 {
            if sync_ids.len() >= 2 {
                Ok(View::sync_scroll(
                    sync_ids,
                    false,
                    View::VStack(vec![header, body]),
                ))
            } else {
                // An empty table has a header viewport but no row viewport to
                // synchronize with; a one-member SyncScroll group is invalid.
                Ok(View::VStack(vec![header, body]))
            }
        } else {
            let header_id = format!("{id}.header");
            let body_id = format!("{id}.body");
            // Keep the viewport identity on the body, while its child width
            // represents the full table so offset and thumb geometry agree.
            let body = View::horizontal_scroll_view_synced(
                viewport_width,
                body_id.clone(),
                vec![body.frame(Some(content_width), None)],
            );
            Ok(View::sync_scroll(
                [header_id, body_id],
                false,
                View::VStack(vec![header, body]),
            ))
        }
    }

    /// Internal: wraps one table cell so the renderer can register the
    /// column's resize bounds against the track at paint time.
    pub(crate) fn table_column_track(
        index: u32,
        width: Option<u32>,
        header: bool,
        child: View,
    ) -> Self {
        Self::TableColumnTrack {
            index,
            width,
            header,
            child: Box::new(child),
        }
    }

    /// Convenience builder for static rows in a table.
    pub fn table_static(
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = Vec<View>>,
    ) -> Self {
        Self::table(
            height,
            row_height,
            columns,
            rows.into_iter()
                .enumerate()
                .map(|(i, cells)| (StableKey::from(i as u64), cells)),
        )
    }

    /// Applies optional minimum and maximum dimensions in logical pixels.
    /// Invalid min/max pairs are normalized so the minimum wins.
    pub fn layout_limits(
        self,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
    ) -> Self {
        let max_width = max_width.map(|max| min_width.map_or(max, |min| max.max(min)));
        let max_height = max_height.map(|max| min_height.map_or(max, |min| max.max(min)));
        Self::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
            child: Box::new(self),
        }
    }

    /// Adds equal padding on each side of this view.
    pub fn padding(self, inset: u32) -> Self {
        Self::Padding {
            insets: EdgeInsets::all(inset),
            child: Box::new(self),
        }
    }

    /// Adds custom padding around this view.
    pub fn padding_insets(self, insets: EdgeInsets) -> Self {
        Self::Padding {
            insets,
            child: Box::new(self),
        }
    }

    /// Sets the logical-pixel font size of text.
    pub fn font_size(self, size: u32) -> Self {
        let size = size.clamp(1, 512);
        match self {
            Self::Text(text) => Self::TextSized {
                text,
                size,
                role: TextRole::Body,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Title(text) => Self::TextSized {
                text,
                size,
                role: TextRole::Title,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Caption(text) => Self::TextSized {
                text,
                size,
                role: TextRole::Caption,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::TextSized {
                text,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            other => other,
        }
    }

    /// Sets the line height (logical pixels) for text views. Explicit values
    /// are carried through to the renderer; absent values keep the theme's
    /// default 1.35× font-size spacing.
    pub fn line_height(self, height: u32) -> Self {
        let height = height.clamp(1, 512);
        match self {
            Self::Text(text) => Self::TextWeighted {
                text,
                size: 16,
                role: TextRole::Body,
                weight: TextWeight::Regular,
                line_height: Some(height),
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Title(text) => Self::TextWeighted {
                text,
                size: 28,
                role: TextRole::Title,
                weight: TextWeight::Regular,
                line_height: Some(height),
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Caption(text) => Self::TextWeighted {
                text,
                size: 13,
                role: TextRole::Caption,
                weight: TextWeight::Regular,
                line_height: Some(height),
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::TextSized {
                text,
                size,
                role,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height: Some(height),
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height: Some(height),
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            other => other,
        }
    }

    /// Apply GPU-composited glyph decoration (gradient / stroke / shadow).
    /// Other text modifiers preserve the decoration once it is set.
    pub fn decorated(self, decoration: TextDecoration) -> Self {
        let decoration = Some(decoration);
        match self {
            Self::Text(text) => Self::TextSized {
                text,
                size: 16,
                role: TextRole::Body,
                line_height: None,
                decoration,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Title(text) => Self::TextSized {
                text,
                size: 28,
                role: TextRole::Title,
                line_height: None,
                decoration,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::Caption(text) => Self::TextSized {
                text,
                size: 13,
                role: TextRole::Caption,
                line_height: None,
                decoration,
                text_overflow: None,
                max_lines: None,
                color: None,
            },
            Self::TextSized {
                text,
                size,
                role,
                line_height,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                text_overflow,
                max_lines,
                color,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            other => other,
        }
    }

    /// Sets how overflowing text is trimmed or ellipsized within its bounds.
    pub fn text_overflow(self, overflow: TextOverflow) -> Self {
        let text_overflow = Some(overflow);
        match self {
            Self::Text(text) => Self::TextSized {
                text,
                size: 16,
                role: TextRole::Body,
                line_height: None,
                decoration: None,
                text_overflow,
                max_lines: None,
                color: None,
            },
            Self::Title(text) => Self::TextSized {
                text,
                size: 28,
                role: TextRole::Title,
                line_height: None,
                decoration: None,
                text_overflow,
                max_lines: None,
                color: None,
            },
            Self::Caption(text) => Self::TextSized {
                text,
                size: 13,
                role: TextRole::Caption,
                line_height: None,
                decoration: None,
                text_overflow,
                max_lines: None,
                color: None,
            },
            Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                max_lines,
                color,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                max_lines,
                color,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            other => other,
        }
    }

    /// Caps the maximum number of rendered lines for this text view.
    pub fn max_lines(self, max_lines: u32) -> Self {
        let max_lines = Some(max_lines.max(1));
        match self {
            Self::Text(text) => Self::TextSized {
                text,
                size: 16,
                role: TextRole::Body,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines,
                color: None,
            },
            Self::Title(text) => Self::TextSized {
                text,
                size: 28,
                role: TextRole::Title,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines,
                color: None,
            },
            Self::Caption(text) => Self::TextSized {
                text,
                size: 13,
                role: TextRole::Caption,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines,
                color: None,
            },
            Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                color,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                color,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            other => other,
        }
    }

    /// Sets the font weight while preserving the text's semantic role and size.
    pub fn weight(self, weight: TextWeight) -> Self {
        let (text, size, role, line_height, decoration, text_overflow, max_lines, color) = match self {
            Self::Text(text) => (text, 16, TextRole::Body, None, None, None, None, None),
            Self::Title(text) => (text, 28, TextRole::Title, None, None, None, None, None),
            Self::Caption(text) => (text, 13, TextRole::Caption, None, None, None, None, None),
            Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            }
            | Self::TextWeighted {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
                ..
            } => (text, size, role, line_height, decoration, text_overflow, max_lines, color),
            other => return other,
        };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
            line_height,
            decoration,
            text_overflow,
            max_lines,
            color,
        }
    }

    /// Selects a theme-backed contrast tier without changing text size or weight.
    pub fn contrast(self, contrast: TextContrast) -> Self {
        let role = match contrast {
            TextContrast::High => TextRole::Body,
            TextContrast::Medium => TextRole::Caption,
            TextContrast::Low => TextRole::Low,
        };
        self.with_text_role(role)
    }

    /// Uses the active theme's accent color for this text while preserving its size.
    pub fn accent(self) -> Self {
        self.with_text_role(TextRole::Accent)
    }

    /// Uses the active theme's secondary text color while preserving its size.
    pub fn secondary(self) -> Self {
        self.with_text_role(TextRole::Caption)
    }

    /// Overrides the rendered text color with an explicit `#RRGGBB` or
    /// `#RRGGBBAA` value while preserving size, role, weight, and decoration.
    pub fn text_color(self, color: impl Into<String>) -> Self {
        let color = Some(color.into());
        match self {
            Self::Text(text) => Self::TextSized {
                text,
                size: 16,
                role: TextRole::Body,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color,
            },
            Self::Title(text) => Self::TextSized {
                text,
                size: 28,
                role: TextRole::Title,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color,
            },
            Self::Caption(text) => Self::TextSized {
                text,
                size: 13,
                role: TextRole::Caption,
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color,
            },
            Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Self::Markdown(mut spans) => {
                for span in &mut spans {
                    span.color = color.clone();
                }
                Self::Markdown(spans)
            }
            other => other,
        }
    }

    pub(crate) fn with_text_role(self, role: TextRole) -> Self {
        let (text, size, weight, line_height, decoration, text_overflow, max_lines, color) =
            match self {
                Self::Text(text) => (
                    text,
                    16,
                    TextWeight::Regular,
                    None,
                    None,
                    None,
                    None,
                    None,
                ),
                Self::Title(text) => (
                    text,
                    28,
                    TextWeight::Regular,
                    None,
                    None,
                    None,
                    None,
                    None,
                ),
                Self::Caption(text) => (
                    text,
                    13,
                    TextWeight::Regular,
                    None,
                    None,
                    None,
                    None,
                    None,
                ),
                Self::TextSized {
                    text,
                    size,
                    line_height,
                    decoration,
                    text_overflow,
                    max_lines,
                    color,
                    ..
                } => (
                    text,
                    size,
                    TextWeight::Regular,
                    line_height,
                    decoration,
                    text_overflow,
                    max_lines,
                    color,
                ),
                Self::TextWeighted {
                    text,
                    size,
                    weight,
                    line_height,
                    decoration,
                    text_overflow,
                    max_lines,
                    color,
                    ..
                } => (
                    text,
                    size,
                    weight,
                    line_height,
                    decoration,
                    text_overflow,
                    max_lines,
                    color,
                ),
                other => return other,
            };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
            line_height,
            decoration,
            text_overflow,
            max_lines,
            color,
        }
    }
}
