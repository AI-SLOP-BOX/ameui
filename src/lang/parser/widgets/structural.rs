use super::*;

impl Parser {
    pub(super) fn parse_structural_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
    ) -> Option<Result<Widget, Diagnostic>> {
        match kind {
            "slot" if self.component_slot_allowed => Some(Ok(Widget::Slot)),
            "slot" => Some(Err(self.error_at(
                line,
                column,
                "`slot` is only valid in a component declaration",
            ))),
            "If" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let condition = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    let then_widget = self.parse_widget_block()?;
                    let else_widget = if matches!(&self.current().kind, TokenKind::Ident(word) if word == "else")
                    {
                        self.advance();
                        Some(Box::new(self.parse_widget_block()?))
                    } else {
                        None
                    };
                    Ok(Widget::If {
                        condition,
                        then_widget: Box::new(then_widget),
                        else_widget,
                    })
                }
            })()),
            "AdaptiveNavigationRail" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let mut collapse_breakpoint = None;
                let mut expanded_width = None;
                let mut compact_width = None;
                let mut seen = HashSet::new();
                while !self.at_symbol(')') {
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("AdaptiveNavigationRail option")?;
                    if !seen.insert(option.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate AdaptiveNavigationRail option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "collapse_breakpoint" => {
                            collapse_breakpoint = Some(self.take_u32("collapse breakpoint")?);
                        }
                        "expanded_width" => {
                            expanded_width = Some(self.take_u32("expanded rail width")?);
                        }
                        "compact_width" => {
                            compact_width = Some(self.take_u32("compact rail width")?);
                        }
                        _ => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown AdaptiveNavigationRail option `{option}`"),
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
                let collapse_breakpoint = collapse_breakpoint.ok_or_else(|| {
                    self.error_here("AdaptiveNavigationRail requires `collapse_breakpoint`")
                })?;
                let expanded_width = expanded_width.ok_or_else(|| {
                    self.error_here("AdaptiveNavigationRail requires `expanded_width`")
                })?;
                let compact_width = compact_width.ok_or_else(|| {
                    self.error_here("AdaptiveNavigationRail requires `compact_width`")
                })?;
                if !(320..=4096).contains(&collapse_breakpoint)
                    || !(129..=512).contains(&expanded_width)
                    || !(40..=128).contains(&compact_width)
                    || compact_width >= expanded_width
                {
                    return Err(self.error_here("AdaptiveNavigationRail requires collapse_breakpoint 320–4096, expanded_width 129–512, and compact_width 40–128 smaller than expanded_width"));
                }
                let mut children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_here(
                        "AdaptiveNavigationRail requires at least one NavigationItem",
                    ));
                }
                for child in &mut children {
                    let Widget::NavigationItem {
                        compact_width: item_compact_width,
                        collapse_breakpoint: item_breakpoint,
                        ..
                    } = child
                    else {
                        return Err(self.error_here(
                            "AdaptiveNavigationRail children must be NavigationItem widgets",
                        ));
                    };
                    if item_compact_width.is_some() || item_breakpoint.is_some() {
                        return Err(self.error_here("NavigationItem compact options are supplied by AdaptiveNavigationRail; do not repeat them on its children"));
                    }
                    *item_compact_width = Some(compact_width);
                    *item_breakpoint = Some(collapse_breakpoint);
                }
                Ok(Widget::AdaptiveNavigationRail {
                    collapse_breakpoint,
                    expanded_width,
                    compact_width,
                    children,
                })
            })()),
            "Responsive" | "Adaptive" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let mut breakpoint = 640;
                    let mut regular_breakpoint = None;
                    let mut width_binding = None;
                    while !self.at_symbol(')') {
                        let key = self.take_ident("breakpoint option")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "breakpoint" | "width" => {
                                breakpoint = self.take_u32("breakpoint width")?;
                            }
                            "regular_breakpoint" => {
                                regular_breakpoint =
                                    Some(self.take_u32("regular breakpoint width")?);
                            }
                            "width_binding" => {
                                width_binding = Some(self.take_ident("responsive width binding")?);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                "unknown Responsive option `{other}`; expected `breakpoint`, `regular_breakpoint`, or `width_binding`"
                            )));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut compact = None;
                    let mut regular = None;
                    let mut wide = None;
                    while !self.at_symbol('}') {
                        let branch =
                            self.take_ident("Responsive branch (compact, regular, or wide)")?;
                        self.expect_symbol(':')?;
                        let widget = self.parse_widget()?;
                        match branch.as_str() {
                            "narrow" | "compact" => {
                                if compact.is_some() {
                                    return Err(self.error_here(
                                        "duplicate compact/narrow branch in Responsive",
                                    ));
                                }
                                compact = Some(widget);
                            }
                            "regular" => {
                                if regular.is_some() {
                                    return Err(self
                                        .error_here("duplicate `regular:` branch in Responsive"));
                                }
                                regular = Some(widget);
                            }
                            "wide" => {
                                if wide.is_some() {
                                    return Err(
                                        self.error_here("duplicate `wide:` branch in Responsive")
                                    );
                                }
                                wide = Some(widget);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                "unknown Responsive branch `{other}`; expected `compact`/`narrow`, `regular`, or `wide`"
                            )));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    if compact.is_none() && regular.is_none() {
                        return Err(self.error_here(
                        "Responsive requires a `compact:`, `regular:`, or legacy `narrow:` branch",
                    ));
                    }
                    if regular_breakpoint.is_some() && regular.is_none() {
                        return Err(self.error_here(
                            "Responsive `regular_breakpoint` requires a `regular:` branch",
                        ));
                    }
                    if regular.is_some() {
                        let regular_limit = regular_breakpoint.unwrap_or(1000);
                        if compact.is_some() && breakpoint >= regular_limit {
                            return Err(self.error_here(
                                "Responsive `regular_breakpoint` must be greater than `breakpoint`",
                            ));
                        }
                        regular_breakpoint = Some(regular_limit);
                    }
                    let wide = wide
                        .ok_or_else(|| self.error_here("Responsive requires `wide: <Widget>`"))?;
                    Ok(Widget::Responsive {
                        breakpoint,
                        regular_breakpoint,
                        width_binding,
                        compact: compact.map(Box::new),
                        regular: regular.map(Box::new),
                        wide: Box::new(wide),
                    })
                }
            })()),
            "Async" | "AsyncBoundary" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let binding = self.take_ident("async binding identifier")?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut loading = None;
                    let mut error = None;
                    let mut cancelled = None;
                    let mut timeout = None;
                    let mut content = None;
                    while !self.at_symbol('}') {
                        let branch = self.take_ident(
                            "async branch (loading, error, cancelled, timeout, content)",
                        )?;
                        self.expect_symbol(':')?;
                        let widget = self.parse_widget()?;
                        match branch.as_str() {
                            "loading" => {
                                if loading.is_some() {
                                    return Err(
                                        self.error_here("duplicate `loading:` branch in Async")
                                    );
                                }
                                loading = Some(widget);
                            }
                            "error" => {
                                if error.is_some() {
                                    return Err(
                                        self.error_here("duplicate `error:` branch in Async")
                                    );
                                }
                                error = Some(widget);
                            }
                            "cancelled" => {
                                if cancelled.is_some() {
                                    return Err(
                                        self.error_here("duplicate `cancelled:` branch in Async")
                                    );
                                }
                                cancelled = Some(widget);
                            }
                            "timeout" => {
                                if timeout.is_some() {
                                    return Err(
                                        self.error_here("duplicate `timeout:` branch in Async")
                                    );
                                }
                                timeout = Some(widget);
                            }
                            "content" | "ready" => {
                                if content.is_some() {
                                    return Err(
                                        self.error_here("duplicate `content:` branch in Async")
                                    );
                                }
                                content = Some(widget);
                            }
                            other => {
                                return Err(self.error_here(format!("unknown Async branch `{other}`; expected `loading`, `error`, `cancelled`, `timeout`, or `content`")));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    let loading = loading
                        .ok_or_else(|| self.error_here("Async requires `loading: <Widget>`"))?;
                    let content = content
                        .ok_or_else(|| self.error_here("Async requires `content: <Widget>`"))?;
                    Ok(Widget::AsyncBoundary {
                        binding,
                        loading: Box::new(loading),
                        error: error.map(Box::new),
                        cancelled: cancelled.map(Box::new),
                        timeout: timeout.map(Box::new),
                        content: Box::new(content),
                    })
                }
            })()),
            "EditableText" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let binding = self.take_ident("editable text binding")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("commit action")?;
                    let mut cancel_action = None;
                    let mut non_empty = true;
                    while self.at_symbol(',') {
                        self.advance();
                        let key =
                            self.take_ident("editable text option (cancel_action, non_empty)")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "cancel" | "cancel_action" => {
                                cancel_action = Some(self.take_ident("cancel action")?);
                            }
                            "non_empty" => {
                                non_empty = self.take_bool("non_empty boolean")?;
                            }
                            other => {
                                return Err(self
                                    .error_here(format!("unknown EditableText option `{other}`")));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    Ok(Widget::EditableText {
                        binding,
                        action,
                        cancel_action,
                        non_empty,
                    })
                }
            })()),
            "SyncScroll" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_symbol('[')?;
                    let mut views = Vec::new();
                    while !self.at_symbol(']') {
                        views.push(self.take_ident("synced view identifier")?);
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(']')?;
                    let mut proportional = true;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("mode")?;
                        self.expect_symbol(':')?;
                        let mode = self.take_ident("scroll sync mode")?;
                        proportional = match mode.as_str() {
                            "proportional" => true,
                            "pixels" => false,
                            _ => {
                                return Err(self.error_here(
                                    "scroll sync mode must be `proportional` or `pixels`",
                                ));
                            }
                        };
                    }
                    self.expect_symbol(')')?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::SyncScroll {
                        views,
                        proportional,
                        child: Box::new(child),
                    })
                }
            })()),
            "ManagedOverlay" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let id = self.take_ident("overlay id")?;
                    let mut modal = true;
                    let mut escape_dismiss = true;
                    let mut focus_return = true;
                    let mut dismiss_action = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let key = self.take_ident(
                            "overlay option (modal, escape_dismiss, focus_return, dismiss_action)",
                        )?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "modal" | "modality" => modal = self.take_bool("modal boolean")?,
                            "escape" | "escape_dismiss" => {
                                escape_dismiss = self.take_bool("escape_dismiss boolean")?
                            }
                            "focus_return" => {
                                focus_return = self.take_bool("focus_return boolean")?
                            }
                            "dismiss" | "dismiss_action" => {
                                dismiss_action = Some(self.take_ident("dismiss action name")?)
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown ManagedOverlay option `{other}`"
                                )));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut base = None;
                    let mut overlay = None;
                    while !self.at_symbol('}') {
                        let branch = self.take_ident("ManagedOverlay branch (base, overlay)")?;
                        self.expect_symbol(':')?;
                        let w = self.parse_widget()?;
                        match branch.as_str() {
                            "base" => base = Some(w),
                            "overlay" => overlay = Some(w),
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown ManagedOverlay branch `{other}`"
                                )));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    let base = base.ok_or_else(|| {
                        self.error_here("ManagedOverlay requires `base: <Widget>`")
                    })?;
                    let overlay = overlay.ok_or_else(|| {
                        self.error_here("ManagedOverlay requires `overlay: <Widget>`")
                    })?;
                    Ok(Widget::ManagedOverlay {
                        id,
                        modal,
                        escape_dismiss,
                        focus_return,
                        dismiss_action,
                        base: Box::new(base),
                        overlay: Box::new(overlay),
                    })
                }
            })()),
            "CompositeInput" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let label = if self.at_symbol(')') {
                        String::new()
                    } else {
                        self.take_string("composite input label")?
                    };
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        children.push(self.parse_widget()?);
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    Ok(Widget::CompositeInput { label, children })
                }
            })()),
            "EmptyState" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let collection = self.take_ident("collection identifier")?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut on_empty = None;
                    let mut content = None;
                    while !self.at_symbol('}') {
                        let branch = self.take_ident("EmptyState branch (empty, content)")?;
                        self.expect_symbol(':')?;
                        let w = self.parse_widget()?;
                        match branch.as_str() {
                            "empty" | "on_empty" | "onboarding" => on_empty = Some(w),
                            "content" | "items" => content = Some(w),
                            other => {
                                return Err(
                                    self.error_here(format!("unknown EmptyState branch `{other}`"))
                                );
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    let on_empty = on_empty
                        .ok_or_else(|| self.error_here("EmptyState requires `empty: <Widget>`"))?;
                    let content = content.ok_or_else(|| {
                        self.error_here("EmptyState requires `content: <Widget>`")
                    })?;
                    Ok(Widget::EmptyState {
                        collection,
                        on_empty: Box::new(on_empty),
                        content: Box::new(content),
                    })
                }
            })()),
            "ForEach" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
                    let mut row_height_field = None;
                    let mut row_heights_revision = None;
                    let mut height_binding = None;
                    let mut scroll_to = None;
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
                            "height" => {
                                if height.is_some() || height_binding.is_some() {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        "duplicate ForEach option `height`",
                                    ));
                                }
                                if matches!(&self.current().kind, TokenKind::Ident(_)) {
                                    height_binding =
                                        Some(self.take_ident("ForEach height binding")?);
                                } else {
                                    height = Some(self.take_u32("ForEach window value")?);
                                }
                            }
                            "row_height" | "overscan" => {
                                let target = if option == "row_height" {
                                    &mut row_height
                                } else {
                                    &mut overscan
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
                            "row_height_field" if row_height_field.is_none() => {
                                row_height_field =
                                    Some(self.take_ident("ForEach row-height field")?);
                            }
                            "row_height_field" => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "duplicate ForEach option `row_height_field`",
                                ));
                            }
                            "row_heights_revision" if row_heights_revision.is_none() => {
                                row_heights_revision =
                                    Some(self.take_ident("ForEach row-heights revision binding")?);
                            }
                            "row_heights_revision" => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "duplicate ForEach option `row_heights_revision`",
                                ));
                            }
                            "scroll_to" if scroll_to.is_none() => {
                                scroll_to = Some(self.take_ident("ForEach scroll target binding")?);
                            }
                            "scroll_to" => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "duplicate ForEach option `scroll_to`",
                                ));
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
                    let window_option_count = [
                        height.is_some() || height_binding.is_some(),
                        row_height.is_some(),
                        overscan.is_some(),
                    ]
                    .into_iter()
                    .filter(|present| *present)
                    .count();
                    if window_option_count != 0 && window_option_count != 3 {
                        return Err(self.error_here(
                            "windowed ForEach requires `height`, `row_height`, and `overscan`",
                        ));
                    }
                    if scroll_to.is_some() && window_option_count == 0 {
                        return Err(self.error_here("ForEach `scroll_to` requires a windowed list"));
                    }
                    if row_heights_revision.is_some()
                        && (window_option_count == 0 || row_height_field.is_none())
                    {
                        return Err(self.error_here(
                            "ForEach `row_heights_revision` requires a windowed list with `row_height_field`",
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
                        height_binding,
                        row_height,
                        row_height_field,
                        row_heights_revision,
                        overscan,
                        scroll_to,
                        adaptive_grid: None,
                        source_id,
                        body: Box::new(body),
                    })
                }
            })()),
            "Tree" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let collection = self.take_ident("tree row collection")?;
                    let mut fields = HashMap::new();
                    let mut actions = HashMap::new();
                    let mut option_names = HashSet::new();
                    let mut height = 360;
                    let mut row_height = 28;
                    let mut overscan = 3;
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("Tree field or action option")?;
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
                        let is_action =
                            matches!(option.as_str(), "select_action" | "toggle_action");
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
                    Ok(Widget::Tree {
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
                    })
                }
            })()),
            "Table" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let collection = self.take_ident("table row collection")?;
                    let mut key_field = None;
                    let mut height = 480;
                    let mut row_height = 34;
                    let mut overscan = 4;
                    let mut sort_action = None;
                    let mut selected_field = None;
                    let mut select_action = None;
                    let mut horizontal_scroll = None;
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
                            "sort_action" => {
                                sort_action = Some(self.take_ident("Table sort action")?)
                            }
                            "selected" => {
                                selected_field = Some(self.take_ident("Table selected field")?)
                            }
                            "select_action" => {
                                select_action = Some(self.take_ident("Table selection action")?)
                            }
                            "horizontal_scroll" => {
                                let id = self.take_ident("Table horizontal scroll ID")?;
                                self.expect_symbol(',')?;
                                self.expect_keyword("viewport_width")?;
                                self.expect_symbol(':')?;
                                let width = self.take_u32("Table horizontal viewport width")?;
                                if id.is_empty() || id.len() > 128 {
                                    return Err(self.error_at(
                                        line,
                                        column,
                                        "Table horizontal scroll ID must contain 1–128 bytes",
                                    ));
                                }
                                if !(1..=32_768).contains(&width) {
                                    return Err(self.error_at(
                                        line,
                                        column,
                                        "Table horizontal viewport width must be between 1 and 32768 logical pixels",
                                    ));
                                }
                                horizontal_scroll = Some((id, width));
                            }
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
                        let width = if self.at_symbol(',') {
                            self.advance();
                            self.expect_keyword("width")?;
                            self.expect_symbol(':')?;
                            let width = self.take_u32("Table column width")?;
                            if !(1..=16_384).contains(&width) {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Table column width must be between 1 and 16384 logical pixels",
                                ));
                            }
                            Some(width)
                        } else {
                            None
                        };
                        self.expect_symbol(')')?;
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
                        if columns.len() > 16 {
                            return Err(self.error_at(
                                line,
                                column,
                                "Table supports at most 16 columns",
                            ));
                        }
                    }
                    self.expect_symbol('}')?;
                    if columns.is_empty() {
                        return Err(self.error_here("Table requires at least one Column"));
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
                        source_id,
                        sort_action,
                        selected_field,
                        select_action,
                        horizontal_scroll,
                        columns,
                    })
                }
            })()),
            "DragSource" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
            })()),
            "DropTarget" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let mut action = None;
                    let mut accepts = Vec::new();
                    let mut preview = None;

                    while !self.at_symbol(')') {
                        let key =
                            self.take_ident("drop target option (action, accepts, preview)")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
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
                                preview =
                                    Some(self.take_ident(
                                        "preview style (e.g. insertion_marker, ghost)",
                                    )?);
                            }
                            other => {
                                return Err(self.error_here(
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, or `preview`"),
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
                    let action = action
                        .ok_or_else(|| self.error_here("DropTarget requires `action: <name>`"))?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::DropTarget {
                        action,
                        accepts,
                        preview,
                        child: Box::new(child),
                    })
                }
            })()),
            "VirtualList" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
                    self.expect_symbol(')')?;
                    let body = self.parse_widget_block()?;
                    Ok(Widget::VirtualList {
                        collection,
                        item_name,
                        key_field,
                        height,
                        row_height,
                        overscan,
                        body: Box::new(body),
                    })
                }
            })()),
            _ => None,
        }
    }
}
