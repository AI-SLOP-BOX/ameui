use super::*;

impl View {
    /// Attaches typed extension modifiers to this view node without wrapping it
    /// in a `ViewKind::Cursor` marker or touching `accessibility.name`.
    pub fn with_modifiers(self, modifiers: ModifierBag) -> Self {
        View::WithModifiers {
            child: Box::new(self),
            modifiers,
        }
    }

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
        .with_modifiers(ModifierBag {
            inert: !active,
            ..Default::default()
        })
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

    /// REQ-449: attach shadow effects to a Card/Surface. Other views are
    /// wrapped in a quiet Surface so the inset has a border to attach to.
    fn with_shadow_effects(mut self, effects: ShadowEffects) -> Self {
        match &mut self {
            Self::CardStyled { shadows, .. } => {
                let slot = shadows.get_or_insert_with(ShadowEffects::default);
                if effects.inner.is_some() {
                    slot.inner = effects.inner;
                }
                if effects.soft.is_some() {
                    slot.soft = effects.soft;
                }
            }
            _ => {
                let mut surface = Self::surface(vec![self], None, None);
                if let Self::CardStyled { shadows, .. } = &mut surface {
                    *shadows = Some(effects);
                }
                return surface;
            }
        }
        self
    }

    /// REQ-449: paint an inset shadow just inside this surface's border.
    pub fn inner_shadow(self, color: impl Into<String>, blur: f32, offset: [f32; 2]) -> Self {
        self.with_shadow_effects(ShadowEffects {
            inner: Some(InnerShadowSpec::new(color, blur, offset)),
            soft: None,
        })
    }

    /// REQ-449: paint a two-layer (Key Light + Ambient Light) soft shadow.
    pub fn soft_shadow(self, spec: SoftShadowSpec) -> Self {
        self.with_shadow_effects(ShadowEffects {
            inner: None,
            soft: Some(spec),
        })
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

    /// Fills the parent's remaining main-axis space with optional pixel bounds
    /// and a priority weight. Integrates the `fill_available` contract with
    /// Taffy through the existing `Grow` and `LayoutLimits` layout primitives.
    pub fn fill_available(
        self,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
        priority: u32,
    ) -> Self {
        Self::Grow {
            weight: priority.clamp(1, 64),
            child: Box::new(Self::LayoutLimits {
                min_width: min_width.map(|value| value.clamp(1, 32_768)),
                max_width: max_width.map(|value| value.clamp(1, 32_768)),
                min_height: min_height.map(|value| value.clamp(1, 32_768)),
                max_height: max_height.map(|value| value.clamp(1, 32_768)),
                child: Box::new(self),
            }),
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
            scrollbar: ScrollbarVisibility::Auto,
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
            scrollbar: ScrollbarVisibility::Auto,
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
            scrollbar: ScrollbarVisibility::Auto,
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
            scrollbar: ScrollbarVisibility::Auto,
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
            scrollbar: ScrollbarVisibility::Auto,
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
}
