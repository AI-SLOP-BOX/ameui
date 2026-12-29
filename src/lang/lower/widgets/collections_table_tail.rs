use crate::view::View;

pub(super) struct TableViewSpec<'a> {
    pub(super) source_id: &'a str,
    pub(super) height: u32,
    pub(super) row_height: u32,
    pub(super) overscan: u32,
    pub(super) filtered_count: usize,
    pub(super) start_index: usize,
    pub(super) first_visible_id: String,
    pub(super) columns_len: usize,
    pub(super) frozen_columns: usize,
    pub(super) horizontal_scroll: Option<u32>,
    pub(super) pinned_width: u32,
    pub(super) scrolling_content_width: u32,
    pub(super) table_content_width: u32,
    pub(super) header_cell_views: Vec<View>,
    pub(super) row_scroll_ids: Vec<String>,
    pub(super) rows: Vec<(crate::view::StableKey, View)>,
}

pub(super) fn assemble_table_view(spec: TableViewSpec<'_>) -> View {
    let TableViewSpec {
        source_id,
        height,
        row_height,
        overscan,
        filtered_count,
        start_index,
        first_visible_id,
        columns_len,
        frozen_columns,
        horizontal_scroll,
        pinned_width,
        scrolling_content_width,
        table_content_width,
        mut header_cell_views,
        mut row_scroll_ids,
        rows,
    } = spec;
    let header_cells = if let Some(viewport_width) = horizontal_scroll {
        if frozen_columns > 0 {
            let split_at = frozen_columns.min(header_cell_views.len());
            let scrolling = header_cell_views.split_off(split_at);
            let pinned = header_cell_views;
            let header_scroll_id = format!("{source_id}.header.scroll");
            row_scroll_ids.insert(0, header_scroll_id.clone());
            View::HStack(vec![
                View::HStack(pinned),
                View::horizontal_scroll_view_synced(
                    viewport_width
                        .saturating_sub(pinned_width)
                        .saturating_sub(10)
                        .max(1),
                    header_scroll_id,
                    vec![View::HStack(scrolling).frame(Some(scrolling_content_width), None)],
                ),
            ])
        } else {
            View::HStack(header_cell_views)
        }
    } else {
        View::grid(columns_len as u32, 8, header_cell_views)
    };
    let header = if let (Some(width), true) = (horizontal_scroll, frozen_columns > 0) {
        View::MaxWidth {
            width,
            child: Box::new(View::Frame {
                width: None,
                height: Some(row_height),
                animation: None,
                child: Box::new(header_cells),
            }),
        }
    } else {
        View::Frame {
            width: horizontal_scroll.map(|_| table_content_width),
            height: Some(row_height),
            animation: None,
            child: Box::new(header_cells),
        }
    };
    let list = View::virtual_list_windowed(
        height.saturating_sub(row_height).max(1),
        row_height,
        overscan,
        filtered_count,
        start_index,
        first_visible_id,
        rows,
    );
    let header = View::accessible(
        header,
        crate::view::AccessibilityRole::Row,
        "Header row".to_owned(),
    );
    let table_content = if let Some(viewport_width) = horizontal_scroll {
        let header_id = format!("{source_id}.header");
        let body_id = format!("{source_id}.body");
        if frozen_columns > 0 {
            if row_scroll_ids.len() > 1 {
                View::sync_scroll(row_scroll_ids, false, View::VStack(vec![header, list]))
            } else {
                // An empty table has no row viewport to synchronize yet.
                View::VStack(vec![header, list])
            }
        } else {
            View::sync_scroll(
                [header_id.clone(), body_id.clone()],
                false,
                View::VStack(vec![
                    View::horizontal_scroll_view_synced(viewport_width, header_id, vec![header]),
                    View::horizontal_scroll_view_synced(
                        viewport_width,
                        body_id,
                        vec![list.frame(Some(table_content_width), None)],
                    ),
                ]),
            )
        }
    } else {
        View::VStack(vec![header, list])
    };
    View::accessible(
        table_content,
        crate::view::AccessibilityRole::Table,
        "Table",
    )
    .with_accessibility_table_counts(filtered_count as u32 + 1, columns_len as u32)
    .with_accessibility_description(format!(
        "Table, {filtered_count} rows, {columns_len} columns"
    ))
}
