use super::*;

impl EdgeInsets {
    pub const fn all(value: u32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    pub const fn vertical_horizontal(vertical: u32, horizontal: u32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
}

impl View {
    /// Shifts this view in logical pixels without moving its siblings. The
    /// layout slot is unchanged for flow purposes; paint and hit testing
    /// follow the shift.
    pub fn offset(self, x: i32, y: i32) -> Self {
        View::Offset {
            x: x.clamp(-32_768, 32_768),
            y: y.clamp(-32_768, 32_768),
            child: Box::new(self),
        }
    }

    /// Applies a declarative material treatment to this subtree.
    pub fn material(self, spec: MaterialSpec) -> Self {
        View::Material {
            spec,
            child: Box::new(self),
        }
    }

    /// Highlights this subtree with a pointer-following radial light.
    pub fn pointer_lighting(self, enabled: bool) -> Self {
        View::PointerLighting {
            enabled,
            child: Box::new(self),
        }
    }

    /// Fires named actions when the pointer enters or exits this subtree.
    pub fn on_hover(
        self,
        enter_action: Option<String>,
        exit_action: Option<String>,
        exit_delay_ms: u32,
        hover_group_id: Option<String>,
    ) -> Self {
        View::HoverAction {
            enter_action_id: enter_action.filter(|id| !id.is_empty()),
            exit_action_id: exit_action.filter(|id| !id.is_empty()),
            exit_delay_ms: exit_delay_ms.min(60_000),
            hover_group_id: hover_group_id.filter(|id| !id.is_empty()),
            child: Box::new(self),
        }
    }

    /// Layers keyed children in paint order. The first child defines the
    /// stack's size; each child keeps its stable key so node-scoped state
    /// survives reorders and page swaps.
    pub fn keyed_zstack(children: impl IntoIterator<Item = (StableKey, View)>) -> Self {
        Self::ZStack(
            children
                .into_iter()
                .map(|(key, view)| View::ForEach(vec![(key, view)]))
                .collect(),
        )
    }

    /// Fades a page in or out while keeping its layout slot. Set `active` on
    /// the new page; inactive pages do not receive pointer input because the
    /// opacity animation collapses their painted content.
    pub fn navigation_page(
        self,
        active: bool,
        _inactive_offset: i32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        View::Opacity {
            opacity: if active { 1.0 } else { 0.0 },
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Constrains this view to a fixed width and/or height, in logical pixels.
    /// Registers this subtree as a named cursor region.
    pub fn cursor(self, name: impl Into<String>) -> Self {
        let name = name.into();
        Self::Cursor {
            name,
            child: Box::new(self),
        }
    }

    pub fn frame(self, width: Option<u32>, height: Option<u32>) -> Self {
        Self::Frame {
            width,
            height,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Constrains this view and animates size changes toward the target while
    /// keeping the laid-out slot stable for siblings.
    pub fn animated_frame(
        self,
        width: Option<u32>,
        height: Option<u32>,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::Frame {
            width,
            height,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Sizes this view to a fraction of its parent's content width, with optional pixel bounds.
    pub fn relative_width(
        self,
        width: f32,
        min_width: Option<u32>,
        max_width: Option<u32>,
    ) -> Self {
        Self::RelativeWidth {
            width,
            min_width,
            max_width,
            child: Box::new(self),
        }
    }

    /// Sizes this view to a fraction of its parent's content height, with optional pixel bounds.
    pub fn relative_height(
        self,
        height: f32,
        min_height: Option<u32>,
        max_height: Option<u32>,
    ) -> Self {
        Self::RelativeFrame {
            height,
            min_height,
            max_height,
            child: Box::new(self),
        }
    }

    /// Gives this view a proportional share of remaining stack space.
    pub fn grow(self, weight: u32) -> Self {
        Self::Grow {
            weight,
            child: Box::new(self),
        }
    }

    /// Aligns this view on the cross axis of its parent stack.
    pub fn align(self, alignment: CrossAlignment) -> Self {
        Self::Aligned {
            alignment,
            child: Box::new(self),
        }
    }

    /// Fills the available width up to a maximum, keeping desktop content readable.
    pub fn max_width(self, width: u32) -> Self {
        Self::MaxWidth {
            width,
            child: Box::new(self),
        }
    }

    /// Places children in equally sized grid columns with automatically sized rows.
    /// Creates a parent-width adaptive grid. Columns resolve from the
    /// measured width, bounded by `spec.max_columns`.
    pub fn adaptive_grid(spec: AdaptiveGridSpec, children: impl IntoIterator<Item = View>) -> Self {
        Self::AdaptiveGrid {
            spec,
            children: children.into_iter().collect(),
        }
    }

    pub fn grid(columns: u32, spacing: u32, children: impl IntoIterator<Item = View>) -> Self {
        Self::Grid {
            columns,
            spacing,
            children: children.into_iter().collect(),
        }
    }

    /// Makes a child of a Grid span the requested number of columns and rows.
    pub fn grid_span(columns: u32, rows: u32, child: View) -> Self {
        Self::grid_item(None, None, columns, rows, child)
    }

    /// Places a grid item at an optional 1-based cell and spans its tracks.
    pub fn grid_item(
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: View,
    ) -> Self {
        Self::GridSpan {
            column,
            row,
            columns,
            rows,
            child: Box::new(child),
        }
    }

    /// Scrolls a stable-keyed row collection while laying out only visible rows.
    pub fn virtual_list(
        height: u32,
        row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let children: Vec<_> = children.into_iter().collect();
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count: children.len(),
            start_index: 0,
            source_id: None,
            grid: None,
            variable_height: false,
            children,
        }
    }

    /// Builds a windowed horizontal list whose children represent `start_index..` within
    /// a larger collection. Used by language frontends for lazy horizontal marker bands.
    #[allow(clippy::too_many_arguments)]
    pub fn horizontal_virtual_list_windowed(
        width: u32,
        height: u32,
        item_width: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::HorizontalVirtualList {
            width,
            height,
            item_width: Some(item_width),
            variable_width: false,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            children: children.into_iter().collect(),
        }
    }
    /// Builds a windowed horizontal list that measures each record's natural
    /// width from its content. Sets item_width to None; the layout measures
    /// each mounted record's natural width and refines the scroll extent.
    pub fn horizontal_virtual_list_variable_windowed(
        width: u32,
        height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::HorizontalVirtualList {
            width,
            height,
            item_width: None,
            variable_width: true,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            children: children.into_iter().collect(),
        }
    }

    /// Builds a windowed list whose children represent `start_index..` within
    /// a larger collection. Used by language frontends for true lazy lowering.
    pub fn virtual_list_windowed(
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            grid: None,
            variable_height: false,
            children: children.into_iter().collect(),
        }
    }

    /// Builds a windowed virtual list whose window lays out as a wrapping
    /// adaptive grid. `row_height` estimates one grid ITEM's height for the
    /// scroll extent; columns resolve from the measured container width.
    #[allow(clippy::too_many_arguments)]
    pub fn virtual_list_grid_windowed(
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        grid: AdaptiveGridSpec,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            grid: Some(grid),
            variable_height: false,
            children: children.into_iter().collect(),
        }
    }

    /// Builds a fixed-size virtual list whose rows may measure taller or
    /// shorter than `row_height`. `row_height` acts as the estimate for rows
    /// that have not been measured yet; measured heights are cached per row
    /// and refine the scroll extent and window placement as rows become
    /// visible.
    pub fn virtual_list_variable_height(
        height: u32,
        estimated_row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let mut list = Self::virtual_list(height, estimated_row_height, overscan, children);
        if let Self::VirtualList {
            variable_height, ..
        } = &mut list
        {
            *variable_height = true;
        }
        list
    }

    /// Windowed variable-height virtual list for language frontends: the
    /// children represent `start_index..` of `total_count` rows and heights
    /// refine as rows are measured.
    pub fn virtual_list_variable_height_windowed(
        height: u32,
        estimated_row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let mut list = Self::virtual_list_windowed(
            height,
            estimated_row_height,
            overscan,
            total_count,
            start_index,
            source_id,
            children,
        );
        if let Self::VirtualList {
            variable_height, ..
        } = &mut list
        {
            *variable_height = true;
        }
        list
    }

    /// Convenience for fixed Rust `view!` rows, whose source order supplies keys.
    pub fn virtual_list_static(
        height: u32,
        row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::virtual_list(
            height,
            row_height,
            overscan,
            children
                .into_iter()
                .enumerate()
                .map(|(index, child)| (StableKey::from(index as u64), child)),
        )
    }

    /// Constructs a high-performance virtualized data table with a sticky column header.
    ///
    /// Headers remain fixed at the top while rows virtualize with bounded memory overhead.
    pub fn table(
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Self {
        let columns_count = columns.len().max(1);

        // Build header row
        let mut header_cells = Vec::with_capacity(columns_count);
        for (column_index, col) in columns.iter().enumerate() {
            let mut label_view = View::Caption(col.title.clone());
            if let Some(w) = col.width {
                label_view = label_view.frame(Some(w), None);
                label_view =
                    View::table_column_track(column_index as u32, Some(w), true, label_view);
            }
            header_cells.push(label_view);
        }
        let header_row = View::Card(vec![View::HStack(header_cells)]);

        // Build virtual rows
        let row_views = rows.into_iter().map(|(key, cells)| {
            let mut row_cells = Vec::with_capacity(cells.len());
            for (idx, cell) in cells.into_iter().enumerate() {
                if let Some(col) = columns.get(idx)
                    && let Some(w) = col.width
                {
                    let cell = cell.frame(Some(w), None);
                    row_cells.push(View::table_column_track(idx as u32, Some(w), false, cell));
                } else {
                    row_cells.push(cell);
                }
            }
            (key, View::HStack(row_cells))
        });

        let body_height = height.saturating_sub(row_height.max(32));
        let virtual_body = Self::virtual_list(body_height, row_height, 2, row_views);

        Self::accessible(
            View::VStack(vec![header_row, virtual_body]),
            AccessibilityRole::Group,
            "Table",
        )
    }

    /// Creates a horizontally scrollable virtualized table with its header
    /// synchronized to the body. Every column must declare a width.
    pub fn table_with_horizontal_scroll(
        id: impl Into<String>,
        viewport_width: u32,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        Self::table_with_pinned_columns(
            id.into(),
            viewport_width,
            0,
            height,
            row_height,
            columns,
            rows,
        )
    }

    /// Creates a horizontally scrollable table with the first `frozen_columns`
    /// fixed in place and the remaining columns synchronized across header and rows.
    pub fn table_with_frozen_columns(
        id: impl Into<String>,
        viewport_width: u32,
        frozen_columns: usize,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        if frozen_columns == 0 || frozen_columns >= columns.len() {
            return Err("frozen_columns must leave at least one scrollable column".to_owned());
        }
        Self::table_with_pinned_columns(
            id.into(),
            viewport_width,
            frozen_columns,
            height,
            row_height,
            columns,
            rows,
        )
    }

    fn table_with_pinned_columns(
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
            let scrolling = header_cells.split_off(frozen_columns);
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
        let (text, role) = match self {
            Self::Text(text) => (text, TextRole::Body),
            Self::Title(text) => (text, TextRole::Title),
            Self::Caption(text) => (text, TextRole::Caption),
            Self::TextSized { text, role, .. } => (text, role),
            Self::TextWeighted { text, role, .. } => (text, role),
            other => return other,
        };
        Self::TextSized {
            text,
            size: size.clamp(1, 512),
            role,
            line_height: None,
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
            },
            Self::Title(text) => Self::TextWeighted {
                text,
                size: 28,
                role: TextRole::Title,
                weight: TextWeight::Regular,
                line_height: Some(height),
            },
            Self::Caption(text) => Self::TextWeighted {
                text,
                size: 13,
                role: TextRole::Caption,
                weight: TextWeight::Regular,
                line_height: Some(height),
            },
            Self::TextSized {
                text, size, role, ..
            } => Self::TextSized {
                text,
                size,
                role,
                line_height: Some(height),
            },
            Self::TextWeighted {
                text,
                size,
                role,
                weight,
                ..
            } => Self::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height: Some(height),
            },
            other => other,
        }
    }

    /// Sets the font weight while preserving the text's semantic role and size.
    pub fn weight(self, weight: TextWeight) -> Self {
        let (text, size, role) = match self {
            Self::Text(text) => (text, 16, TextRole::Body),
            Self::Title(text) => (text, 28, TextRole::Title),
            Self::Caption(text) => (text, 13, TextRole::Caption),
            Self::TextSized {
                text, size, role, ..
            }
            | Self::TextWeighted {
                text, size, role, ..
            } => (text, size, role),
            other => return other,
        };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
            line_height: None,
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

    fn with_text_role(self, role: TextRole) -> Self {
        let (text, size, weight) = match self {
            Self::Text(text) => (text, 16, TextWeight::Regular),
            Self::Title(text) => (text, 28, TextWeight::Regular),
            Self::Caption(text) => (text, 13, TextWeight::Regular),
            Self::TextSized { text, size, .. } => (text, size, TextWeight::Regular),
            Self::TextWeighted {
                text, size, weight, ..
            } => (text, size, weight),
            other => return other,
        };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
            line_height: None,
        }
    }
}
