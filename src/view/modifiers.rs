//! Fluent layout and presentation modifiers on `View`.

use super::*;

impl View {
    /// Aligns this view's rendered text within the width allocated by its parent.
    /// The modifier affects glyph placement without changing intrinsic sizing.
    pub fn text_align(self, alignment: TextAlignment) -> Self {
        Self::TextAlignment {
            alignment,
            child: Box::new(self),
        }
    }

    /// Changes the pointer shape while it is over this view's bounds.
    pub fn cursor(self, cursor: CursorShape) -> Self {
        Self::cursor_region(cursor, self)
    }

    /// Animates opacity from an explicit initial value to its target.
    /// Useful when a newly mounted subtree should fade in or out.
    pub fn animated_opacity_from(
        self,
        initial_opacity: f32,
        opacity: f32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::Opacity {
            opacity,
            initial_opacity: Some(initial_opacity),
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Constrains this view to a fixed width and/or height, in logical pixels.
    pub fn frame(self, width: Option<u32>, height: Option<u32>) -> Self {
        Self::Frame {
            width,
            height,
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

    pub(crate) fn table_column_track(self, index: usize, width: Option<u32>, header: bool) -> Self {
        Self::TableColumnTrack {
            index: index.min(u32::MAX as usize) as u32,
            width,
            header,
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

    /// Shifts this view in logical pixels without moving its siblings.
    pub fn offset(self, x: i32, y: i32) -> Self {
        Self::Offset {
            x: x.clamp(-32_768, 32_768),
            y: y.clamp(-32_768, 32_768),
            initial_x: None,
            initial_y: None,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Animates a visual offset while the view keeps its original layout slot.
    pub fn animated_offset(self, x: i32, y: i32, duration_ms: u32, easing: Easing) -> Self {
        Self::Offset {
            x: x.clamp(-32_768, 32_768),
            y: y.clamp(-32_768, 32_768),
            initial_x: None,
            initial_y: None,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Animates from an explicit initial offset to the requested offset.
    /// This is useful for a newly mounted page, whose identity has no previous
    /// frame from which the renderer could infer a starting position.
    pub fn animated_offset_from(
        self,
        x: i32,
        y: i32,
        initial_x: i32,
        initial_y: i32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::Offset {
            x: x.clamp(-32_768, 32_768),
            y: y.clamp(-32_768, 32_768),
            initial_x: Some(initial_x.clamp(-32_768, 32_768)),
            initial_y: Some(initial_y.clamp(-32_768, 32_768)),
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Scales this subtree around its center without changing sibling layout.
    pub fn scale(self, factor: f32) -> Self {
        Self::Scale {
            factor,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Animates a center anchored scale while preserving the layout slot and hit target.
    pub fn animated_scale(self, factor: f32, duration_ms: u32, easing: Easing) -> Self {
        Self::Scale {
            factor,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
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
    pub fn grid(columns: u32, spacing: u32, children: impl IntoIterator<Item = View>) -> Self {
        Self::Grid {
            columns,
            spacing,
            children: children.into_iter().collect(),
        }
    }

    /// Places children in an auto-fitting grid. The number of columns follows
    /// the available width while each item stays at least `min_item_width`;
    /// `max_columns` caps the grid's track count on wide desktop windows.
    pub fn adaptive_grid(
        min_item_width: u32,
        max_columns: u32,
        spacing: u32,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::AdaptiveGrid {
            min_item_width: min_item_width.max(1),
            max_item_width: None,
            max_columns: max_columns.clamp(1, 32),
            spacing: spacing.min(256),
            children: children.into_iter().collect(),
        }
    }

    /// Adaptive grid with a bounded card width. Tracks grow from their minimum
    /// toward `max_item_width`, then leave unused space after the final column.
    pub fn adaptive_grid_bounded(
        min_item_width: u32,
        max_item_width: u32,
        max_columns: u32,
        spacing: u32,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        let mut view = Self::adaptive_grid(min_item_width, max_columns, spacing, children);
        if let Self::AdaptiveGrid {
            max_item_width: max,
            ..
        } = &mut view
        {
            *max = Some(max_item_width.max(min_item_width.max(1)));
        }
        view
    }

    /// Builds a width-aware layout switch. The renderer measures this
    /// container after its parent has been laid out, then activates one branch.
    pub fn responsive(
        breakpoint: u32,
        regular_breakpoint: Option<u32>,
        compact: Option<View>,
        regular: Option<View>,
        wide: View,
    ) -> Self {
        Self::Responsive {
            breakpoint,
            regular_breakpoint,
            compact: compact.map(Box::new),
            regular: regular.map(Box::new),
            wide: Box::new(wide),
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
            row_heights: None,
            row_heights_revision: None,
            overscan,
            grid: None,
            total_count: children.len(),
            start_index: 0,
            source_id: None,
            scroll_to: None,
            children,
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
        Self::virtual_list_windowed_to(
            VirtualListWindowSpec {
                height,
                row_height,
                overscan,
                total_count,
                start_index,
                source_id: source_id.into(),
                scroll_to: None,
            },
            children,
        )
    }

    /// Builds a windowed list with a one-shot row index to reveal.
    pub fn virtual_list_windowed_to(
        spec: VirtualListWindowSpec,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::VirtualList {
            height: spec.height,
            row_height: spec.row_height,
            row_heights: None,
            row_heights_revision: None,
            overscan: spec.overscan,
            grid: None,
            total_count: spec.total_count,
            start_index: spec.start_index,
            source_id: Some(spec.source_id),
            scroll_to: spec.scroll_to,
            children: children.into_iter().collect(),
        }
    }

    /// Builds a lazy adaptive grid whose column count is resolved from the
    /// renderer's measured viewport width.
    pub fn virtual_grid_windowed(
        spec: VirtualGridWindowSpec,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let mut view = Self::virtual_list_windowed_to(spec.list, children);
        if let Self::VirtualList { grid: layout, .. } = &mut view {
            *layout = Some(spec.grid);
        }
        view
    }

    /// Supplies exact per-row heights for a non-grid virtual list. The vector
    /// must contain one valid logical-pixel height for every source row.
    pub fn with_virtual_row_heights(self, row_heights: Vec<u32>) -> Self {
        self.with_shared_virtual_row_heights(row_heights.into())
    }

    pub(crate) fn with_shared_virtual_row_heights(
        mut self,
        row_heights: std::sync::Arc<[u32]>,
    ) -> Self {
        if let Self::VirtualList {
            row_heights: heights,
            ..
        } = &mut self
        {
            *heights = Some(row_heights);
        }
        self
    }

    /// Supplies a stable cache revision for the virtual row heights.
    ///
    /// Keep this value unchanged while the derived row-height vector is
    /// unchanged, and increment or replace it whenever a height, row membership,
    /// or row order changes. A stable revision lets the runtime reuse the
    /// vector and renderer metrics without scanning every source row. Without a
    /// revision, the runtime safely rebuilds the vector and compares its values.
    /// The revision is part of the shared ViewTree, so host frontends can use
    /// the same optimization contract.
    pub fn with_virtual_row_heights_revision(mut self, revision: u64) -> Self {
        if let Self::VirtualList {
            row_heights_revision,
            ..
        } = &mut self
        {
            *row_heights_revision = Some(revision);
        }
        self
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
        Self::table_inner(None, None, height, row_height, columns, rows)
    }

    /// Constructs a virtualized table whose header and body share one horizontal
    /// scroll position. Every column must have an explicit width so header and
    /// cells use identical geometry.
    pub fn table_with_horizontal_scroll(
        id: impl Into<String>,
        viewport_width: u32,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        if columns.is_empty() || columns.iter().any(|column| column.width.is_none()) {
            return Err(
                "horizontally scrollable tables require an explicit width for every column"
                    .to_owned(),
            );
        }
        Ok(Self::table_inner(
            Some(id.into()),
            Some(viewport_width.max(1)),
            height,
            row_height,
            columns,
            rows,
        ))
    }

    fn table_inner(
        scroll_id: Option<String>,
        viewport_width: Option<u32>,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Self {
        let columns_count = columns.len().max(1);

        // Build header row
        let mut header_cells = Vec::with_capacity(columns_count);
        for (index, col) in columns.iter().enumerate() {
            let label_view = View::accessible(
                View::Caption(col.title.clone()),
                AccessibilityRole::ColumnHeader,
                col.title.clone(),
            );
            header_cells.push(label_view.table_column_track(index, col.width, true));
        }
        let header_row = View::accessible(
            View::Card(vec![View::HStack(header_cells)]),
            AccessibilityRole::Row,
            "Column headers",
        );

        // Build virtual rows
        let row_views = rows.into_iter().map(|(key, cells)| {
            let mut row_cells = Vec::with_capacity(cells.len());
            for (idx, cell) in cells.into_iter().enumerate() {
                if let Some(column) = columns.get(idx) {
                    row_cells.push(
                        cell.with_accessibility_role(AccessibilityRole::Cell)
                            .table_column_track(idx, column.width, false),
                    );
                } else {
                    row_cells.push(cell.with_accessibility_role(AccessibilityRole::Cell));
                }
            }
            (
                key,
                View::HStack(row_cells).with_accessibility_role(AccessibilityRole::Row),
            )
        });

        let body_height = height.saturating_sub(row_height.max(32));
        let virtual_body = Self::virtual_list(body_height, row_height, 2, row_views)
            .with_accessibility_role(AccessibilityRole::RowGroup);

        let table_content = if let (Some(id), Some(width)) = (scroll_id, viewport_width) {
            let header_id = format!("{id}.header");
            let body_id = format!("{id}.body");
            let content_width = columns
                .iter()
                .filter_map(|column| column.width)
                .fold(0_u32, u32::saturating_add)
                .max(width);
            View::SyncScroll {
                views: vec![header_id.clone(), body_id.clone()],
                proportional: false,
                child: Box::new(View::VStack(vec![
                    crate::view::horizontal_scroll_view(width, Some(header_id), vec![header_row]),
                    crate::view::horizontal_scroll_view(
                        width,
                        Some(body_id),
                        // VirtualList normally fills its viewport. Give it the
                        // full row width so the horizontal viewport can measure
                        // overflow and keep it aligned with the header.
                        vec![virtual_body.frame(Some(content_width), None)],
                    ),
                ])),
            }
        } else {
            View::VStack(vec![header_row, virtual_body])
        };

        View::accessible(table_content, AccessibilityRole::Table, "Table")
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

    /// Animates changes to this view's surrounding padding using logical pixels.
    pub fn animated_padding(self, insets: EdgeInsets, duration_ms: u32, easing: Easing) -> Self {
        Self::AnimatedPadding {
            insets,
            animation: AnimationSpec::new(duration_ms, easing),
            child: Box::new(self),
        }
    }

    /// Positions a child against its nearest ZStack and animates signed edge offsets.
    pub fn animated_positioned(
        child: View,
        top: Option<i32>,
        right: Option<i32>,
        bottom: Option<i32>,
        left: Option<i32>,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::Positioned {
            top,
            right,
            bottom,
            left,
            width: None,
            height: None,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(child),
        }
    }

    /// Animates changes to a child's explicit logical-pixel frame dimensions.
    /// The child keeps its normal layout and hit-test bounds at every frame.
    pub fn animated_frame(
        child: impl Into<View>,
        width: Option<u32>,
        height: Option<u32>,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::AnimatedFrame {
            width,
            height,
            animation: AnimationSpec::new(duration_ms, easing),
            child: Box::new(child.into()),
        }
    }

    /// Sizes this view as a fraction of its immediate parent's content box.
    /// Each supplied fraction must be finite and in the range 0.0..=4.0.
    pub fn relative_frame(self, width: Option<f32>, height: Option<f32>) -> Self {
        Self::RelativeFrame {
            width,
            height,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            child: Box::new(self),
        }
    }

    /// Sizes this view to a fraction of its immediate parent's width while
    /// clamping the result to logical-pixel bounds.
    pub fn bounded_relative_width(self, fraction: f32, min_width: u32, max_width: u32) -> Self {
        Self::RelativeFrame {
            width: Some(fraction),
            height: None,
            min_width: Some(min_width),
            max_width: Some(max_width),
            min_height: None,
            max_height: None,
            child: Box::new(self),
        }
    }

    /// Animates parent-relative frame fractions when the values change.
    pub fn animated_relative_frame(
        child: impl Into<View>,
        width: Option<f32>,
        height: Option<f32>,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::AnimatedRelativeFrame {
            width,
            height,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            animation: AnimationSpec::new(duration_ms, easing),
            child: Box::new(child.into()),
        }
    }

    /// Sizes this view to parent-relative fractions and optionally clamps its
    /// width to logical-pixel bounds. Bounds require a width fraction.
    pub fn bounded_relative_frame(
        self,
        width: Option<f32>,
        height: Option<f32>,
        min_width: u32,
        max_width: u32,
    ) -> Self {
        Self::RelativeFrame {
            width,
            height,
            min_width: Some(min_width),
            max_width: Some(max_width),
            min_height: None,
            max_height: None,
            child: Box::new(self),
        }
    }

    /// Sizes this view to parent-relative fractions and clamps either axis to
    /// optional logical-pixel bounds. Bounds require the matching fraction.
    pub fn bounded_relative_frame_constraints(
        self,
        width: Option<f32>,
        height: Option<f32>,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
    ) -> Self {
        Self::RelativeFrame {
            width,
            height,
            min_width,
            max_width,
            min_height,
            max_height,
            child: Box::new(self),
        }
    }

    /// Animates a parent-relative width fraction while clamping its size to
    /// logical-pixel bounds.
    pub fn animated_bounded_relative_width(
        child: impl Into<View>,
        fraction: f32,
        min_width: u32,
        max_width: u32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::AnimatedRelativeFrame {
            width: Some(fraction),
            height: None,
            min_width: Some(min_width),
            max_width: Some(max_width),
            min_height: None,
            max_height: None,
            animation: AnimationSpec::new(duration_ms, easing),
            child: Box::new(child.into()),
        }
    }

    /// Animates parent-relative width and height fractions while clamping the
    /// width to logical-pixel bounds.
    pub fn animated_bounded_relative_frame(
        child: impl Into<View>,
        width: Option<f32>,
        height: Option<f32>,
        min_width: u32,
        max_width: u32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::AnimatedRelativeFrame {
            width,
            height,
            min_width: Some(min_width),
            max_width: Some(max_width),
            min_height: None,
            max_height: None,
            animation: AnimationSpec::new(duration_ms, easing),
            child: Box::new(child.into()),
        }
    }

    /// Animates parent-relative fractions while clamping either axis to
    /// optional logical-pixel bounds. Bounds require the matching fraction.
    pub fn animated_bounded_relative_frame_constraints(
        child: impl Into<View>,
        constraints: AnimatedRelativeFrameConstraints,
    ) -> Self {
        Self::AnimatedRelativeFrame {
            width: constraints.width,
            height: constraints.height,
            min_width: constraints.min_width,
            max_width: constraints.max_width,
            min_height: constraints.min_height,
            max_height: constraints.max_height,
            animation: AnimationSpec::new(constraints.duration_ms, constraints.easing),
            child: Box::new(child.into()),
        }
    }

    /// Fills the available width and derives the child's height from the ratio.
    /// Values must be finite and between 0.01 and 100.
    pub fn aspect_ratio(self, ratio: f32) -> Self {
        Self::AspectRatio {
            ratio,
            child: Box::new(self),
        }
    }

    /// Positions and sizes a child against its nearest ZStack, animating all
    /// supplied edge offsets and explicit dimensions together.
    pub fn animated_positioned_sized(child: View, spec: AnimatedPositionedSpec) -> Self {
        Self::Positioned {
            top: spec.top,
            right: spec.right,
            bottom: spec.bottom,
            left: spec.left,
            width: spec.width,
            height: spec.height,
            animation: Some(AnimationSpec::new(spec.duration_ms, spec.easing)),
            child: Box::new(child),
        }
    }

    /// Sets the logical-pixel font size of text.
    pub fn font_size(self, size: u32) -> Self {
        let (text, role) = match self {
            Self::Text(text) => (text, TextRole::Body),
            Self::Title(text) => (text, TextRole::Title),
            Self::Caption(text) => (text, TextRole::Caption),
            Self::TextSized { text, role, .. } => (text, role),
            other => return other,
        };
        Self::TextSized {
            text,
            size: size.clamp(1, 512),
            role,
        }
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
        let (text, size) = match self {
            Self::Text(text) => (text, 16),
            Self::Title(text) => (text, 28),
            Self::Caption(text) => (text, 13),
            Self::TextSized { text, size, .. } => (text, size),
            other => return other,
        };
        Self::TextSized { text, size, role }
    }
}
