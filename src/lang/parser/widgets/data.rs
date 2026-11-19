//! data widget parser.

use super::*;

impl Parser {
    pub(super) fn parse_data_widget(
        &mut self,
        kind: &str,
        _line: usize,
        _column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "ForEach" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                let previous_visible_types = self.visible_types.clone();
                if self.visible_types.contains_key(&item_name) {
                    return Err(self.error_here(format!(
                        "ForEach item name `{item_name}` shadows an existing state or row"
                    )));
                }
                let record_name = self.collection_records.get(&collection).ok_or_else(|| {
                    self.error_here(format!(
                        "ForEach source `{collection}` must be a declared List<Record> state or binding"
                    ))
                })?;
                let row_fields = self.record_fields.get(record_name).ok_or_else(|| {
                    self.error_here(format!("unknown record type `{record_name}`"))
                })?;
                self.visible_types
                    .insert(item_name.clone(), AmeType::ListRecord);
                for (field, ty) in row_fields {
                    self.visible_types
                        .insert(format!("{item_name}.{field}"), *ty);
                    insert_record_path_types(
                        &format!("{item_name}.{field}"),
                        *ty,
                        &self.record_fields,
                        &mut self.visible_types,
                    );
                }
                let (mut filter, mut sort_by, mut sort_descending) = (None, None, false);
                let (mut height, mut row_height, mut overscan) = (None, None, None);
                let mut adaptive_grid: Option<AdaptiveGridOptions> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("ForEach option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!("sort_order must be `ascending` or `descending`, got `{other}`"),
                                    ));
                                }
                            };
                        }
                        "min_item_width" | "max_columns" | "max_item_width" | "spacing" => {
                            if height.is_none() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "grid options require `height`, `row_height`, and `overscan` first",
                                ));
                            }
                            match option.as_str() {
                                "min_item_width" => {
                                    let min_item_width =
                                        self.take_u32("minimum grid item width")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .min_item_width = min_item_width;
                                }
                                "max_columns" => {
                                    let max_columns = self.take_u32("maximum grid columns")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .max_columns = max_columns;
                                }
                                "max_item_width" => {
                                    let max_item_width =
                                        self.take_u32("maximum grid item width")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .max_item_width = Some(max_item_width);
                                }
                                "spacing" => {
                                    let spacing = self.parse_expression()?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .spacing = spacing;
                                }
                                _ => {}
                            }
                        }
                        "height" | "row_height" | "overscan" => {
                            let target = match option.as_str() {
                                "height" => &mut height,
                                "row_height" => &mut row_height,
                                _ => &mut overscan,
                            };
                            if target.is_some() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("duplicate ForEach option `{option}`"),
                                ));
                            }
                            *target = Some(self.take_u32("ForEach window value")?);
                        }
                        "where" | "sort_by" => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate ForEach option `{option}`"),
                            ));
                        }
                        _ => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown ForEach option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let window_option_count = [height, row_height, overscan]
                    .into_iter()
                    .filter(Option::is_some)
                    .count();
                if window_option_count != 0 && window_option_count != 3 {
                    return Err(self.error_here(
                        "windowed ForEach requires `height`, `row_height`, and `overscan`",
                    ));
                }
                if let (Some(height), Some(row_height), Some(overscan)) =
                    (height, row_height, overscan)
                    && (height == 0
                        || height > 16_384
                        || row_height == 0
                        || row_height > 4096
                        || overscan > 64)
                {
                    return Err(self.error_here(
                        "ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64",
                    ));
                }
                let source_id = format!("ame_foreach_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let body = self.parse_widget_block()?;
                self.visible_types = previous_visible_types;
                Ok(Widget::ForEach {
                    collection,
                    item_name,
                    key_field,
                    filter,
                    sort_by,
                    sort_descending,
                    height,
                    row_height,
                    overscan,
                    adaptive_grid,
                    source_id,
                    body: Box::new(body),
                })
            }
            "Tree" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("tree row collection")?;
                // Make the implicit `row` scope visible to the `where:`
                // expression while the options are parsed, mirroring the
                // ForEach item scope. Restored before this block returns.
                let previous_visible_types = self.visible_types.clone();
                if let Some(record_name) = self.collection_records.get(&collection).cloned()
                    && let Some(row_fields) = self.record_fields.get(&record_name).cloned()
                {
                    self.visible_types
                        .insert("row".to_owned(), AmeType::ListRecord);
                    for (field, ty) in row_fields {
                        self.visible_types.insert(format!("row.{field}"), ty);
                        insert_record_path_types(
                            &format!("row.{field}"),
                            ty,
                            &self.record_fields,
                            &mut self.visible_types,
                        );
                    }
                }
                let mut fields = HashMap::new();
                let mut actions = HashMap::new();
                let mut option_names = HashSet::new();
                let mut height = 360;
                let mut row_height = 28;
                let mut overscan = 3;
                let mut filter: Option<Expr> = None;
                let mut sort_by: Option<String> = None;
                let mut sort_descending = false;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("Tree field, action, or clause option")?;
                    if !option_names.insert(option.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    if option == "height" || option == "row_height" || option == "overscan" {
                        let value = self.take_u32("Tree layout value")?;
                        let target = match option.as_str() {
                            "height" => &mut height,
                            "row_height" => &mut row_height,
                            _ => &mut overscan,
                        };
                        *target = value;
                        continue;
                    }
                    if option == "where" {
                        if filter.is_some() {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                "duplicate Tree option `where`".to_owned(),
                            ));
                        }
                        filter = Some(self.parse_expression()?);
                        continue;
                    }
                    if option == "sort_by" {
                        if sort_by.is_some() {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                "duplicate Tree option `sort_by`".to_owned(),
                            ));
                        }
                        sort_by = Some(self.take_path("sort field")?);
                        continue;
                    }
                    if option == "sort_order" {
                        sort_descending = match self.take_ident("sort order")?.as_str() {
                            "ascending" => false,
                            "descending" => true,
                            other => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("sort_order must be `ascending` or `descending`, got `{other}`"),
                                ));
                            }
                        };
                        continue;
                    }
                    let is_action = matches!(option.as_str(), "select_action" | "toggle_action");
                    let is_field = matches!(
                        option.as_str(),
                        "key" | "depth" | "label" | "has_children" | "expanded" | "selected"
                    );
                    if !is_action && !is_field {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("unknown Tree option `{option}`"),
                        ));
                    }
                    let value = self.take_ident("Tree field or action name")?;
                    let target = if is_action { &mut actions } else { &mut fields };
                    if target.insert(option.clone(), value).is_some() {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                }
                self.expect_symbol(')')?;
                if height == 0 || row_height == 0 || overscan > 64 {
                    return Err(self.error_here(
                        "Tree height and row_height must be positive; overscan must be 0–64",
                    ));
                }
                let source_id = format!("ame_tree_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let required = |map: &HashMap<String, String>, key: &str| {
                    map.get(key)
                        .cloned()
                        .ok_or_else(|| self.error_here(format!("Tree requires `{key}: ...`")))
                };
                let tree = Widget::Tree {
                    collection,
                    height,
                    row_height,
                    overscan,
                    source_id,
                    key_field: required(&fields, "key")?,
                    depth_field: required(&fields, "depth")?,
                    label_field: required(&fields, "label")?,
                    has_children_field: required(&fields, "has_children")?,
                    expanded_field: required(&fields, "expanded")?,
                    selected_field: required(&fields, "selected")?,
                    select_action: required(&actions, "select_action")?,
                    toggle_action: required(&actions, "toggle_action")?,
                    filter,
                    sort_by,
                    sort_descending,
                };
                self.visible_types = previous_visible_types;
                Ok(tree)
            }
            "Table" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("table row collection")?;
                let mut key_field = None;
                let mut height = 480;
                let mut row_height = 34;
                let mut overscan = 4;
                let mut horizontal_scroll = None;
                let mut frozen_columns = 0usize;
                let mut sort_action = None;
                let mut sort_field = None;
                let mut sort_descending = None;
                let mut filter = None;
                let mut selected_field = None;
                let mut select_action = None;
                let mut selection = None;
                let mut column_widths = None;
                let mut depth_field = None;
                let mut has_children_field = None;
                let mut expanded_field = None;
                let mut fold_action = None;
                let mut options = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("Table option")?;
                    if !options.insert(option.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "key" => key_field = Some(self.take_ident("stable row key field")?),
                        "height" => height = self.take_u32("Table height")?,
                        "row_height" => row_height = self.take_u32("Table row height")?,
                        "overscan" => overscan = self.take_u32("Table overscan")?,
                        "horizontal_scroll" => {
                            horizontal_scroll =
                                Some(self.take_u32("Table horizontal viewport width")?)
                        }
                        "frozen_columns" => {
                            frozen_columns = self.take_u32("Table frozen column count")? as usize
                        }
                        "sort_action" => sort_action = Some(self.take_ident("Table sort action")?),
                        "sort_field" => {
                            sort_field = Some(self.take_ident("Table sort field binding")?)
                        }
                        "sort_descending" => {
                            sort_descending = Some(self.take_ident("Table sort direction binding")?)
                        }
                        "filter" => filter = Some(self.take_ident("Table filter text binding")?),
                        "selected" => {
                            selected_field = Some(self.take_ident("Table selected field")?)
                        }
                        "selection" => {
                            selection = Some(self.take_ident("Table selection binding")?)
                        }
                        "column_widths" => {
                            column_widths = Some(self.take_ident("Table column widths binding")?)
                        }
                        "select_action" => {
                            select_action = Some(self.take_ident("Table selection action")?)
                        }
                        "depth" => depth_field = Some(self.take_ident("Table fold depth field")?),
                        "has_children" => {
                            has_children_field =
                                Some(self.take_ident("Table fold has_children field")?)
                        }
                        "expanded" => {
                            expanded_field = Some(self.take_ident("Table fold expanded field")?)
                        }
                        "fold_action" => fold_action = Some(self.take_ident("Table fold action")?),
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown Table option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if height <= row_height || row_height == 0 || overscan > 64 {
                    return Err(self.error_here("Table height must exceed row_height; row_height must be positive and overscan 0–64"));
                }
                let fold_options = [
                    depth_field.as_deref(),
                    has_children_field.as_deref(),
                    expanded_field.as_deref(),
                    fold_action.as_deref(),
                ];
                let fold_count = fold_options.iter().filter(|value| value.is_some()).count();
                if fold_count > 0 && fold_count < 4 {
                    return Err(self.error_here(
                        "Table fold requires all of `depth:`, `has_children:`, `expanded:` and `fold_action:`",
                    ));
                }
                if fold_count == 4
                    && (sort_action.is_some()
                        || sort_field.is_some()
                        || sort_descending.is_some()
                        || filter.is_some())
                {
                    return Err(self
                        .error_here("Table fold cannot be combined with sort or filter binding"));
                }
                if horizontal_scroll.is_some_and(|width| width == 0 || width > 32768) {
                    return Err(
                        self.error_here("Table horizontal_scroll must be between 1 and 32768")
                    );
                }
                self.expect_symbol('{')?;
                let mut columns = Vec::new();
                let mut column_fields = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("Column")?;
                    self.expect_symbol('(')?;
                    let field = self.take_ident("Table record field")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("Table column heading")?;
                    let mut width = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("width")?;
                        self.expect_symbol(':')?;
                        width = Some(self.take_u32("Table column width")?);
                    }
                    self.expect_symbol(')')?;
                    if width == Some(0) || width.is_some_and(|width| width > 32768) {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table column width must be between 1 and 32768",
                        ));
                    }
                    if !column_fields.insert(field.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table column field `{field}`"),
                        ));
                    }
                    if label.trim().is_empty() || label.chars().count() > 128 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table headings must contain 1–128 characters",
                        ));
                    }
                    columns.push(TableColumn {
                        field,
                        label,
                        width,
                    });
                    // Keep the DSL limit aligned with the public Rust table
                    // builder, while bounding per-row layout and hit-test work.
                    if columns.len() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table supports at most 64 columns",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if columns.is_empty() {
                    return Err(self.error_here("Table requires at least one Column"));
                }
                if frozen_columns > 0
                    && (horizontal_scroll.is_none() || frozen_columns >= columns.len())
                {
                    return Err(self.error_here(
                        "Table frozen_columns requires horizontal_scroll and must leave at least one scrollable column",
                    ));
                }
                let source_id = format!("ame_table_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::Table {
                    collection,
                    key_field: key_field
                        .ok_or_else(|| self.error_here("Table requires `key: field`"))?,
                    height,
                    row_height,
                    overscan,
                    horizontal_scroll,
                    source_id,
                    sort_action,
                    sort_field,
                    sort_descending,
                    filter,
                    selected_field,
                    select_action,
                    selection,
                    column_widths,
                    columns,
                    frozen_columns,
                    depth_field,
                    has_children_field,
                    expanded_field,
                    fold_action,
                })
            }
            "GestureSurface" => {
                self.expect_symbol('(')?;
                let mut pinch = None;
                let mut pan_x = None;
                let mut pan_y = None;

                while !self.at_symbol(')') {
                    let key = self.take_ident("gesture surface option (pinch, pan_x, pan_y)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "pinch" => {
                            if pinch.replace(self.take_ident("pinch binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pinch` is repeated")
                                );
                            }
                        }
                        "pan_x" => {
                            if pan_x.replace(self.take_ident("pan x binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pan_x` is repeated")
                                );
                            }
                        }
                        "pan_y" => {
                            if pan_y.replace(self.take_ident("pan y binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pan_y` is repeated")
                                );
                            }
                        }
                        other => {
                            return Err(self.error_here(
                                format!("unknown gesture surface option `{other}`; expected `pinch`, `pan_x`, or `pan_y`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if pinch.is_none() && pan_x.is_none() && pan_y.is_none() {
                    return Err(self.error_here(
                        "GestureSurface requires at least one binding (`pinch`, `pan_x`, or `pan_y`)",
                    ));
                }
                let child = self.parse_widget_block()?;
                Ok(Widget::GestureSurface {
                    pinch,
                    pan_x,
                    pan_y,
                    child: Box::new(child),
                })
            }
            "DragSource" => {
                self.expect_symbol('(')?;
                let payload = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("drag start action")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DragSource {
                    payload,
                    action,
                    child: Box::new(child),
                })
            }
            "DropTarget" => {
                self.expect_symbol('(')?;
                let mut action = None;
                let mut accepts = Vec::new();
                let mut preview = None;
                let mut bind = None;

                while !self.at_symbol(')') {
                    let key =
                        self.take_ident("drop target option (action, accepts, preview, bind)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "bind" => {
                            if bind
                                .replace(self.take_ident("drop payload binding")?)
                                .is_some()
                            {
                                return Err(
                                    self.error_here("DropTarget property `bind` is repeated")
                                );
                            }
                        }
                        "action" => {
                            action = Some(self.take_ident("drop action")?);
                        }
                        "accepts" => {
                            if self.at_symbol('[') {
                                self.advance();
                                while !self.at_symbol(']') {
                                    accepts.push(self.take_ident("accepted type")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            } else {
                                accepts.push(self.take_ident("accepted type")?);
                            }
                        }
                        "preview" => {
                            preview = Some(
                                self.take_ident("preview style (e.g. insertion_marker, ghost)")?,
                            );
                        }
                        other => {
                            return Err(self.error_here(
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, `preview`, or `bind`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if action.is_none() && bind.is_none() {
                    return Err(self
                        .error_here("DropTarget requires `action: <name>` or `bind: <binding>`"));
                }
                if action.is_some() && bind.is_some() {
                    return Err(self.error_here(
                        "DropTarget `action` and `bind` are mutually exclusive (use `bind` to write the path into a binding directly, or `action` to invoke a declared host action)",
                    ));
                }
                let child = self.parse_widget_block()?;
                Ok(Widget::DropTarget {
                    action: action.unwrap_or_default(),
                    accepts,
                    preview,
                    bind,
                    child: Box::new(child),
                })
            }
            "HorizontalVirtualList" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                self.expect_symbol(',')?;
                self.expect_keyword("width")?;
                self.expect_symbol(':')?;
                let width = self.take_u32("horizontal virtual list viewport width")?;
                self.expect_symbol(',')?;
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let height = self.take_u32("horizontal virtual list row height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("item_width")?;
                self.expect_symbol(':')?;
                // Accept either a fixed item_width: N or the `auto` sentinel
                // to enable variable-width rows whose natural width is measured.
                let (item_width, variable_width) = if matches!(
                    &self.current().kind,
                    TokenKind::Ident(word) if word == "auto"
                ) {
                    self.advance();
                    (None, true)
                } else {
                    (
                        Some(self.take_u32("horizontal virtual list item width")?),
                        false,
                    )
                };
                self.expect_symbol(',')?;
                self.expect_keyword("overscan")?;
                self.expect_symbol(':')?;
                let overscan = self.take_u32("horizontal virtual list overscan")?;
                let mut lazy = false;
                let mut filter: Option<Expr> = None;
                let mut sort_by: Option<String> = None;
                let mut sort_descending = false;
                while self.at_symbol(',') {
                    self.advance();
                    let option_line = self.current().line;
                    let option_column = self.current().column;
                    let option = self.take_ident(
                        "horizontal virtual list option (lazy, where, sort_by, sort_order)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "lazy" => {
                            lazy = self.take_bool("lazy VirtualList window flag")?;
                        }
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!(
                                            "sort_order must be `ascending` or `descending`, got `{other}`"
                                        ),
                                    ));
                                }
                            };
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown horizontal virtual list option `{other}`; expected `lazy`, `where`, `sort_by`, or `sort_order`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                let source_id = format!("ame_hvirtual_list_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::HorizontalVirtualList {
                    collection,
                    item_name,
                    key_field,
                    width,
                    height,
                    item_width,
                    variable_width,
                    overscan,
                    filter,
                    sort_by,
                    sort_descending,
                    lazy,
                    source_id,
                    body: Box::new(body),
                })
            }
            "VirtualList" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                self.expect_symbol(',')?;
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let height = self.take_u32("virtual list height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("row_height")?;
                self.expect_symbol(':')?;
                let row_height = self.take_u32("virtual row height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("overscan")?;
                self.expect_symbol(':')?;
                let overscan = self.take_u32("virtual list overscan")?;
                let mut adaptive_grid = None;
                let mut variable_height: Option<Expr> = None;
                let mut lazy = false;
                let mut filter: Option<Expr> = None;
                let mut sort_by: Option<String> = None;
                let mut sort_descending = false;
                while self.at_symbol(',') {
                    self.advance();
                    let option_line = self.current().line;
                    let option_column = self.current().column;
                    let option = self.take_ident(
                        "virtual list option (min_item_width, max_columns, max_item_width, spacing, variable_height, where, sort_by, sort_order)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!(
                                            "sort_order must be `ascending` or `descending`, got `{other}`"
                                        ),
                                    ));
                                }
                            };
                        }
                        "variable_height" => {
                            variable_height = Some(self.parse_expression()?);
                            continue;
                        }
                        "lazy" => {
                            lazy = self.take_bool("lazy VirtualList window flag")?;
                            continue;
                        }
                        "min_item_width" => {
                            let min_item_width = self.take_u32("minimum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .min_item_width = min_item_width;
                        }
                        "max_columns" => {
                            let max_columns = self.take_u32("maximum grid columns")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_columns = max_columns;
                        }
                        "max_item_width" => {
                            let max_item_width = self.take_u32("maximum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_item_width = Some(max_item_width);
                        }
                        "spacing" => {
                            let spacing = self.parse_expression()?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .spacing = spacing;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown virtual list option `{other}`; expected min_item_width, max_columns, max_item_width, spacing, or variable_height"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                let source_id = format!("ame_virtual_list_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::VirtualList {
                    collection,
                    item_name,
                    key_field,
                    height,
                    row_height,
                    overscan,
                    filter,
                    sort_by,
                    sort_descending,
                    adaptive_grid,
                    variable_height,
                    lazy,
                    source_id,
                    body: Box::new(body),
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
