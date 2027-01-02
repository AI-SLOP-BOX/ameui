use super::super::*;
use super::a11y_kind_state::{apply_kind_accessibility_state, resolve_accessibility_label};
use super::{
    canvas_item_accesskit_id, palette_command_accesskit_id, palette_query_accesskit_id,
    password_reveal_accesskit_id, select_option_accesskit_id, stable_accesskit_id,
};
use crate::view::{AccessibilityLive, AccessibilityRole, ViewKind, ViewNode};
use accesskit::{Action, Node, Rect, Role};
use std::collections::HashMap;

fn resolve_accessibility_role(view: &ViewNode, declared_role: Option<AccessibilityRole>) -> Role {
    if matches!(view.kind, ViewKind::TextField { password: true, .. })
        && matches!(declared_role, None | Some(AccessibilityRole::TextField))
    {
        return Role::PasswordInput;
    }
    declared_role.map_or_else(
        || match &view.kind {
            ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::Markdown { .. } => Role::Label,
            ViewKind::Button { .. } => Role::Button,
            ViewKind::Checkbox { .. } => Role::CheckBox,
            ViewKind::Switch { .. } => Role::Switch,
            ViewKind::TextField { password: true, .. } => Role::PasswordInput,
            ViewKind::TextField { .. } => Role::TextInput,
            ViewKind::TextArea { .. } => Role::MultilineTextInput,
            ViewKind::Slider { .. }
            | ViewKind::Knob { .. }
            | ViewKind::Timeline { .. }
            | ViewKind::Stepper { .. }
            | ViewKind::GradientPicker { .. }
            | ViewKind::CurveEditor { .. }
            | ViewKind::ColorPicker { .. } => Role::Slider,
            ViewKind::PieMenu { .. } => Role::Menu,
            ViewKind::SplitPane { .. } => Role::Splitter,
            ViewKind::FontPicker { .. } => Role::ListBox,
            ViewKind::Pagination { .. } => Role::SpinButton,
            ViewKind::Select { .. } => Role::ComboBox,
            ViewKind::SelectionItem { .. } => Role::ListItem,
            ViewKind::ProgressBar { .. } => Role::ProgressIndicator,
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                Role::Image
            }
            _ => Role::GenericContainer,
        },
        |role| match role {
            AccessibilityRole::Group => Role::Group,
            AccessibilityRole::Heading => Role::Heading,
            AccessibilityRole::Button => Role::Button,
            AccessibilityRole::Checkbox => Role::CheckBox,
            AccessibilityRole::RadioGroup => Role::RadioGroup,
            AccessibilityRole::RadioButton => Role::RadioButton,
            AccessibilityRole::TextField => Role::TextInput,
            AccessibilityRole::TextArea => Role::MultilineTextInput,
            AccessibilityRole::Slider => Role::Slider,
            AccessibilityRole::Select => Role::ComboBox,
            AccessibilityRole::Image => Role::Image,
            AccessibilityRole::Status => Role::Status,
            AccessibilityRole::Table => Role::Table,
            AccessibilityRole::Row => Role::Row,
            AccessibilityRole::Cell => Role::Cell,
            AccessibilityRole::ColumnHeader => Role::ColumnHeader,
            AccessibilityRole::Tree => Role::Tree,
            AccessibilityRole::TreeItem => Role::TreeItem,
            AccessibilityRole::Dialog => Role::Dialog,
            AccessibilityRole::AlertDialog => Role::AlertDialog,
            AccessibilityRole::Alert => Role::Alert,
            AccessibilityRole::TabList => Role::TabList,
            AccessibilityRole::Tab => Role::Tab,
            AccessibilityRole::TabPanel => Role::TabPanel,
            AccessibilityRole::Menu => Role::Menu,
            AccessibilityRole::MenuItem => Role::MenuItem,
            AccessibilityRole::Tooltip => Role::Tooltip,
            AccessibilityRole::Link => Role::Link,
        },
    )
}

pub(super) struct A11yWalkCtx<'a> {
    pub(super) view_state: Option<&'a ViewStateStore>,
    pub(super) scale: f32,
    pub(super) zoom_lod_scale: f32,
    pub(super) open_select: Option<&'a crate::view::NodePath>,
    pub(super) overlay_scope: Option<&'a crate::view::NodePath>,
    pub(super) bounds: &'a HashMap<ViewId, &'a InspectorNodeBounds>,
    pub(super) canvas_items: &'a HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
    pub(super) canvas_slots: &'a [(String, crate::app::CanvasBounds)],
    pub(super) canvas_transforms: &'a [vello::kurbo::Affine],
    pub(super) canvas_item_targets: &'a mut HashMap<accesskit::NodeId, (String, usize)>,
    pub(super) output: &'a mut Vec<(accesskit::NodeId, Node)>,
}

fn append_canvas_item_nodes(
    view_id: ViewId,
    canvas_id: &str,
    scale: f32,
    child_ids: &mut Vec<accesskit::NodeId>,
    ctx: &mut A11yWalkCtx<'_>,
) {
    let Some(items) = ctx.canvas_items.get(canvas_id) else {
        return;
    };
    let Some((slot_idx, (_, slot))) = ctx
        .canvas_slots
        .iter()
        .enumerate()
        .find(|(_, (id, _))| id == canvas_id)
    else {
        return;
    };
    let dpi_scale = if scale.is_finite() && scale > 0.0 {
        f64::from(scale)
    } else {
        1.0
    };
    let slot_transform = ctx
        .canvas_transforms
        .get(slot_idx)
        .copied()
        .unwrap_or(vello::kurbo::Affine::IDENTITY);
    for (item_index, item) in items.iter().enumerate() {
        let mut item_node = Node::new(match item.role {
            crate::app::CanvasItemRole::Button => Role::Button,
            crate::app::CanvasItemRole::Slider => Role::Slider,
            crate::app::CanvasItemRole::CheckBox => Role::CheckBox,
            crate::app::CanvasItemRole::Image => Role::Image,
            crate::app::CanvasItemRole::Label => Role::Label,
        });
        item_node.add_action(Action::Focus);
        match item.role {
            crate::app::CanvasItemRole::Button | crate::app::CanvasItemRole::CheckBox => {
                item_node.add_action(Action::Click);
            }
            crate::app::CanvasItemRole::Slider => {
                item_node.add_action(Action::Increment);
                item_node.add_action(Action::Decrement);
                item_node.add_action(Action::SetValue);
            }
            crate::app::CanvasItemRole::Image | crate::app::CanvasItemRole::Label => {}
        }
        item_node.set_label(item.label.clone());
        let x = f64::from(slot.x + item.x);
        let y = f64::from(slot.y + item.y);
        let width = f64::from(item.width.max(0.0));
        let height = f64::from(item.height.max(0.0));
        let p0 = slot_transform * vello::kurbo::Point::new(x, y);
        let p1 = slot_transform * vello::kurbo::Point::new(x + width, y + height);
        item_node.set_bounds(Rect {
            x0: p0.x.min(p1.x) * dpi_scale,
            y0: p0.y.min(p1.y) * dpi_scale,
            x1: p0.x.max(p1.x) * dpi_scale,
            y1: p0.y.max(p1.y) * dpi_scale,
        });
        if let Some(value) = &item.value {
            item_node.set_value(value.clone());
        }
        if let Some(selected) = item.selected {
            item_node.set_selected(selected);
        }
        if let Some(tooltip) = item
            .tooltip
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            item_node.set_description(tooltip.to_owned());
        }
        let item_id = canvas_item_accesskit_id(view_id, item_index);
        ctx.canvas_item_targets
            .insert(item_id, (canvas_id.to_owned(), item_index));
        child_ids.push(item_id);
        ctx.output.push((item_id, item_node));
    }
}

pub(super) fn append_accessibility_nodes(
    view: &ViewNode,
    inherited_name: Option<&str>,
    ctx: &mut A11yWalkCtx<'_>,
) {
    let declared_role = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.role);
    let mut node = Node::new(resolve_accessibility_role(view, declared_role));
    if matches!(
        declared_role,
        Some(AccessibilityRole::Dialog | AccessibilityRole::AlertDialog)
    ) {
        node.set_modal();
    }
    if let Some(overlay_scope) = ctx.overlay_scope
        && !crate::dsl_runtime_parity::scope_contains(&view.identity, overlay_scope)
        && !crate::dsl_runtime_parity::scope_contains(overlay_scope, &view.identity)
    {
        node.set_hidden();
    }
    let position = ctx.bounds.get(&view.id).copied();
    let logical_rect = position.map_or((0.0, 0.0, 0.0, 0.0), |position| {
        if position.is_clipped {
            (
                position.clip_x,
                position.clip_y,
                position.clip_width,
                position.clip_height,
            )
        } else {
            (position.x, position.y, position.width, position.height)
        }
    });
    let scale = if ctx.scale.is_finite() && ctx.scale > 0.0 {
        ctx.scale
    } else {
        1.0
    };
    let (x, y, width, height) = logical_rect;
    let physical = |value: f32| {
        let value = value * scale;
        if value.is_finite() {
            f64::from(value)
        } else {
            0.0
        }
    };
    node.set_bounds(Rect {
        x0: physical(x),
        y0: physical(y),
        x1: physical(x + width),
        y1: physical(y + height),
    });
    // Explicit reading_order overrides document order among siblings.
    // Stable: unordered children keep their paint-order among themselves.
    let selected_child = match view.kind {
        ViewKind::KeepAlive { selected } => Some(selected as usize),
        ViewKind::Responsive {
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
        } => Some(crate::view::responsive_selected_child_index(
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
            view.children.len(),
            width,
        )),
        ViewKind::ZoomLod {
            min_scale,
            max_scale,
        } => Some(usize::from(!crate::widgets::zoom_lod::lod_allows(
            min_scale,
            max_scale,
            ctx.zoom_lod_scale,
        ))),
        _ => None,
    };
    let mut indexed: Vec<(usize, Option<u32>, ViewId)> = view
        .children
        .iter()
        .enumerate()
        .filter(|(index, _)| selected_child.is_none_or(|sel| *index == sel))
        .map(|(index, child)| {
            (
                index,
                child
                    .accessibility
                    .as_ref()
                    .and_then(|properties| properties.reading_order),
                child.id,
            )
        })
        .collect();
    indexed.sort_by_key(|(_, order, _)| order.unwrap_or(u32::MAX));
    let mut child_ids = indexed
        .into_iter()
        .filter_map(|(_, _, id)| view.children.iter().find(|c| c.id == id))
        .map(|child| stable_accesskit_id(&child.identity))
        .collect::<Vec<_>>();
    if matches!(
        view.kind,
        ViewKind::TextField {
            allow_reveal: true,
            ..
        }
    ) {
        child_ids.push(password_reveal_accesskit_id(view.id));
    }
    // Host-declared canvas content: one labeled region per item, offset by
    // the slot's on-screen position so screen readers can navigate canvas
    // content even though pixels are not views.
    if let ViewKind::Canvas { canvas_id } = &view.kind {
        append_canvas_item_nodes(view.id, canvas_id, scale, &mut child_ids, ctx);
    }
    let palette_children = if let ViewKind::CommandPalette {
        commands,
        placeholder,
        ..
    } = &view.kind
    {
        let palette_state = ctx
            .view_state
            .and_then(|states| states.existing::<crate::view::CommandPaletteState>(&view.identity))
            .map(|state| state.get())
            .unwrap_or_default();
        let (query_label, query_rect, rows) = crate::widgets::palette_visible_layout(
            commands,
            placeholder.as_deref(),
            [x, y, width, height],
            &palette_state.query,
            palette_state.selected,
            &palette_state.recent,
        );
        let query_id = palette_query_accesskit_id(view.id);
        child_ids.push(query_id);
        let mut row_ids = Vec::with_capacity(rows.len());
        for (idx, _) in rows.iter().enumerate() {
            let row_id = palette_command_accesskit_id(view.id, idx);
            child_ids.push(row_id);
            row_ids.push(row_id);
        }
        Some((query_id, query_label, query_rect, rows, row_ids))
    } else {
        None
    };
    node.set_children(child_ids);

    let explicit_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.as_deref())
        .filter(|s| !s.trim().is_empty());
    let fallback_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.fallback_name.as_deref())
        .filter(|s| !s.trim().is_empty());
    let child_inherited = explicit_name.or(inherited_name);
    let child_fallback = child_inherited.or(fallback_name);
    let resolved_label =
        resolve_accessibility_label(view, explicit_name, fallback_name, child_inherited);
    if let Some(label) = resolved_label.as_ref() {
        node.set_label(label.clone());
    }
    // Apply widget-derived state before explicit accessibility metadata so a
    // caller-provided description is never overwritten by fallback text such
    // as "Read-only" or "No selection".
    apply_kind_accessibility_state(&view.kind, &mut node);
    if let Some(description) = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.description.clone())
    {
        node.set_description(description);
    } else if let ViewKind::Button {
        tooltip: Some(tooltip),
        ..
    } = &view.kind
    {
        let trimmed = tooltip.trim();
        if !trimmed.is_empty() && resolved_label.as_deref() != Some(trimmed) {
            node.set_description(trimmed.to_owned());
        }
    }

    // Live-region announcements for assistive tech. An explicit
    // `view.accessibility.live` declaration wins; plain Status rows keep the
    // documented polite default so dynamic status text announces politely.
    match view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.live)
    {
        Some(AccessibilityLive::Off) => node.set_live(accesskit::Live::Off),
        Some(AccessibilityLive::Polite) => node.set_live(accesskit::Live::Polite),
        Some(AccessibilityLive::Assertive) => node.set_live(accesskit::Live::Assertive),
        None => {
            if matches!(declared_role, Some(AccessibilityRole::Status)) {
                node.set_live(accesskit::Live::Polite);
            } else if matches!(declared_role, Some(AccessibilityRole::Alert)) {
                node.set_live(accesskit::Live::Assertive);
            }
        }
    }

    // Form-control invalid state maps onto AccessKit's aria-invalid
    // expression (`True` — we cannot distinguish grammar vs spelling) so a
    // screen reader announces "invalid" for the failing field.
    if matches!(&view.kind, ViewKind::TextField { invalid: true, .. }) {
        node.set_invalid(accesskit::Invalid::True);
    }

    if let Some(properties) = view.accessibility.as_ref() {
        if let Some(expanded) = properties.expanded {
            node.set_expanded(expanded);
            node.add_action(Action::Expand);
            node.add_action(Action::Collapse);
        }
        if let Some(selected) = properties.selected {
            node.set_selected(selected);
        }
        if let Some(level) = properties.level {
            node.set_level(level as usize);
        }
        if let Some(row_index) = properties.row_index {
            node.set_row_index(row_index as usize);
        }
        if let Some(column_index) = properties.column_index {
            node.set_column_index(column_index as usize);
        }
        if let Some(row_count) = properties.row_count {
            node.set_row_count(row_count as usize);
        }
        if let Some(column_count) = properties.column_count {
            node.set_column_count(column_count as usize);
        }
        if !properties.custom_actions.is_empty() {
            node.set_custom_actions(
                properties
                    .custom_actions
                    .iter()
                    .enumerate()
                    .map(|(index, action)| accesskit::CustomAction {
                        id: index as i32,
                        description: action.name.clone(),
                    })
                    .collect::<Vec<_>>(),
            );
            node.add_action(Action::CustomAction);
        }
    }

    apply_table_semantics(&mut node);
    if node.role() == Role::RadioButton
        && let ViewKind::Button { selected, .. } = &view.kind
    {
        node.set_toggled(accesskit::Toggled::from(*selected));
    }
    let select_popup_options = if ctx.open_select == Some(&view.identity)
        && let ViewKind::Select {
            selected, options, ..
        } = &view.kind
    {
        let mut opt_ids = Vec::with_capacity(options.len());
        for idx in 0..options.len() {
            opt_ids.push(select_option_accesskit_id(view.id, idx));
        }
        Some((selected.clone(), options.clone(), opt_ids))
    } else {
        None
    };
    if node.role() == Role::ComboBox {
        node.set_expanded(ctx.open_select == Some(&view.identity));
    }
    if let Some((_, _, ref opt_ids)) = select_popup_options {
        let mut combined = node.children().to_vec();
        combined.extend(opt_ids.iter().copied());
        node.set_children(combined);
    }

    ctx.output.push((stable_accesskit_id(&view.identity), node));
    if let Some((selected, options, opt_ids)) = select_popup_options {
        for (option, opt_id) in options.into_iter().zip(opt_ids) {
            let mut opt_node = Node::new(Role::ListBoxOption);
            opt_node.set_label(option.label);
            opt_node.set_selected(option.id == selected);
            if option.disabled {
                opt_node.set_disabled();
            } else {
                opt_node.add_action(Action::Click);
                opt_node.add_action(Action::Focus);
            }
            ctx.output.push((opt_id, opt_node));
        }
    }
    if let Some((query_id, query_label, query_rect, rows, row_ids)) = palette_children {
        let mut query_node = Node::new(Role::TextInput);
        query_node.set_label(query_label);
        query_node.set_bounds(Rect {
            x0: physical(query_rect[0]),
            y0: physical(query_rect[1]),
            x1: physical(query_rect[0] + query_rect[2]),
            y1: physical(query_rect[1] + query_rect[3]),
        });
        query_node.add_action(Action::Focus);
        query_node.add_action(Action::SetValue);
        ctx.output.push((query_id, query_node));
        for ((entry, row_rect), row_id) in rows.into_iter().zip(row_ids) {
            let mut item_node = Node::new(Role::ListItem);
            item_node.set_label(crate::widgets::palette_command_accessible_name(entry));
            item_node.set_bounds(Rect {
                x0: physical(row_rect[0]),
                y0: physical(row_rect[1]),
                x1: physical(row_rect[0] + row_rect[2]),
                y1: physical(row_rect[1] + row_rect[3]),
            });
            if entry.disabled {
                item_node.set_disabled();
            } else {
                item_node.add_action(Action::Click);
                item_node.add_action(Action::Focus);
            }
            ctx.output.push((row_id, item_node));
        }
    }
    if matches!(
        view.kind,
        ViewKind::TextField {
            allow_reveal: true,
            ..
        }
    ) {
        let mut reveal = Node::new(Role::Button);
        reveal.set_label("Toggle password visibility");
        reveal.set_bounds(Rect {
            x0: physical(x + (width - 38.0).max(0.0)),
            y0: physical(y),
            x1: physical(x + width),
            y1: physical(y + height),
        });
        reveal.add_action(Action::Click);
        ctx.output
            .push((password_reveal_accesskit_id(view.id), reveal));
    }
    for (index, child) in view.children.iter().enumerate() {
        if selected_child.is_some_and(|sel| index != sel) {
            continue;
        }
        append_accessibility_nodes(child, child_fallback, ctx);
    }
}

pub(super) fn announcement_value(view: &ViewNode) -> Option<String> {
    let own = match &view.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        _ => None,
    };
    own.or_else(|| collect_descendant_text(&view.children))
}

pub(super) fn collect_descendant_text(children: &[ViewNode]) -> Option<String> {
    let mut parts = Vec::new();
    fn walk(node: &ViewNode, parts: &mut Vec<String>) {
        if let Some(name) = node
            .accessibility
            .as_ref()
            .and_then(|p| p.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(name.to_owned());
            return;
        }
        match &node.kind {
            ViewKind::Text(t)
            | ViewKind::SelectableText(t)
            | ViewKind::Title(t)
            | ViewKind::Caption(t)
            | ViewKind::TextSized { text: t, .. }
            | ViewKind::TextWeighted { text: t, .. } => {
                let t = t.trim();
                if !t.is_empty() {
                    parts.push(t.to_owned());
                }
            }
            _ => {
                for child in &node.children {
                    walk(child, parts);
                }
            }
        }
    }
    for child in children {
        walk(child, &mut parts);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn apply_table_semantics(node: &mut Node) {
    match node.role() {
        Role::Table => {
            if node.row_count().is_some() && node.column_count().is_some() {
                return;
            }
            // Legacy/declarative tables carry "Table, {rows} rows, {cols}
            // columns" in the description (the label is just "Table").
            let source = node
                .description()
                .filter(|text| text.starts_with("Table, "))
                .or_else(|| node.label());
            let Some(source) = source else {
                return;
            };
            if let Some(rest) = source.strip_prefix("Table, ") {
                let mut parts = rest.split(", ");
                let rows = parts
                    .next()
                    .and_then(|s| s.strip_suffix(" rows"))
                    .and_then(|s| s.parse::<usize>().ok());
                let cols = parts
                    .next()
                    .and_then(|s| s.strip_suffix(" columns"))
                    .and_then(|s| s.parse::<usize>().ok());
                if let Some(rows) = rows
                    && node.row_count().is_none()
                {
                    node.set_row_count(rows);
                }
                if let Some(cols) = cols
                    && node.column_count().is_none()
                {
                    node.set_column_count(cols);
                }
            }
        }
        Role::Row => {
            if node.row_index().is_some() {
                return;
            }
            let Some(label) = node.label() else {
                return;
            };
            if label == "Header row" {
                node.set_row_index(0);
            } else if let Some(rest) = label.strip_prefix("Row ")
                && let Some(idx) = rest.first_word_index()
            {
                node.set_row_index(idx);
            }
        }
        _ => {}
    }
}

trait FirstWordIndex {
    fn first_word_index(&self) -> Option<usize>;
}

impl FirstWordIndex for str {
    fn first_word_index(&self) -> Option<usize> {
        self.split_whitespace()
            .next()
            .and_then(|s| s.parse::<usize>().ok())
    }
}
