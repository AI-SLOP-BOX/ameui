use super::*;

impl ViewTree {
    pub(super) fn validate_internal(&self, check_structure: bool) -> Result<(), String> {
        self.validate_version().map_err(|error| error.to_string())?;
        const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;
        struct ValidationState {
            ids: HashSet<ViewId>,
            paths: HashSet<NodePath>,
            selection_keys: HashMap<String, HashSet<String>>,
            selected_radio_groups: HashSet<String>,
            portal_anchor_ids: HashSet<String>,
            portal_references: HashSet<String>,
            scroll_view_ids: HashMap<String, NodePath>,
            scroll_sync_groups: Vec<(NodePath, Vec<String>)>,
            scroll_sync_members: HashSet<String>,
            node_count: usize,
        }

        fn valid_context_items(
            items: &[ContextMenuItem],
            depth: usize,
            budget: &mut usize,
        ) -> bool {
            if depth > 8 || items.is_empty() || items.len() > 64 {
                return false;
            }
            for (index, item) in items.iter().enumerate() {
                *budget = budget.saturating_add(1);
                if *budget > 256 {
                    return false;
                }
                if item.is_separator {
                    if !item.children.is_empty() {
                        return false;
                    }
                    continue;
                }
                if item.action_id.trim().is_empty()
                    || item.action_id.chars().count() > 256
                    || item.label.trim().is_empty()
                    || item.label.chars().count() > 256
                    || (item.children.is_empty() && item.action_id == "__submenu__")
                    || (!item.children.is_empty() && item.action_id != "__submenu__")
                    || (item.children.is_empty()
                        && items[index + 1..].iter().any(|other| {
                            !other.is_separator
                                && other.children.is_empty()
                                && other.action_id == item.action_id
                        }))
                {
                    return false;
                }
                if !item.children.is_empty()
                    && !valid_context_items(&item.children, depth + 1, budget)
                {
                    return false;
                }
            }
            true
        }

        fn walk(
            node: &ViewNode,
            expected_path: Option<NodePath>,
            check_structure: bool,
            depth: usize,
            state: &mut ValidationState,
        ) -> Result<(), String> {
            if depth > super::super::MAX_VIEW_TREE_DEPTH {
                return Err(format!(
                    "view tree exceeds the {}-level nesting limit",
                    super::super::MAX_VIEW_TREE_DEPTH
                ));
            }
            state.node_count = state.node_count.saturating_add(1);
            if state.node_count > super::super::MAX_VIEW_TREE_NODES {
                return Err(format!(
                    "view tree exceeds the {}-node limit",
                    super::super::MAX_VIEW_TREE_NODES
                ));
            }
            let selection_identity = match &node.kind {
                ViewKind::Button {
                    selection_group: Some(group),
                    selection_key: Some(key),
                    ..
                }
                | ViewKind::SelectionItem { group, key, .. } => Some((group, key)),
                ViewKind::RadioButton { group, key, .. } => Some((group, key)),
                _ => None,
            };
            if let Some((group, key)) = selection_identity
                && !state
                    .selection_keys
                    .entry(group.clone())
                    .or_default()
                    .insert(key.clone())
            {
                return Err(format!(
                    "selectable button group `{group}` contains duplicate key `{key}`"
                ));
            }
            match &node.kind {
                ViewKind::ScrollView { id: Some(id), .. }
                | ViewKind::HorizontalScrollView { id: Some(id), .. }
                | ViewKind::VirtualList {
                    source_id: Some(id),
                    ..
                } => {
                    if id.trim().is_empty() || id.chars().count() > 128 {
                        return Err("scroll identity must contain 1–128 characters".to_owned());
                    }
                    if state
                        .scroll_view_ids
                        .insert(id.clone(), node.identity.clone())
                        .is_some()
                    {
                        return Err(format!("duplicate scroll identity `{id}`"));
                    }
                }
                ViewKind::SyncScroll { views, .. } => {
                    // Virtualized tables can contain one synchronized viewport per row;
                    // cap membership by the enclosing tree budget, not an unrelated UI count.
                    if !(2..=super::super::MAX_VIEW_TREE_NODES).contains(&views.len()) {
                        return Err(format!(
                            "scroll sync requires 2–{} view IDs",
                            super::super::MAX_VIEW_TREE_NODES
                        ));
                    }
                    let mut unique = HashSet::new();
                    for id in views {
                        if id.trim().is_empty() || id.chars().count() > 128 {
                            return Err(
                                "scroll sync view IDs must contain 1–128 characters".to_owned()
                            );
                        }
                        if !unique.insert(id) {
                            return Err(format!("scroll sync contains duplicate view ID `{id}`"));
                        }
                        if !state.scroll_sync_members.insert(id.clone()) {
                            return Err(format!(
                                "scroll view `{id}` cannot belong to multiple SyncScroll groups"
                            ));
                        }
                    }
                    state
                        .scroll_sync_groups
                        .push((node.identity.clone(), views.clone()));
                }
                ViewKind::PortalAnchor { anchor_id } => {
                    if anchor_id.trim().is_empty() || anchor_id.len() > 128 {
                        return Err("portal anchor ID must contain 1–128 bytes".to_owned());
                    }
                    if !state.portal_anchor_ids.insert(anchor_id.clone()) {
                        return Err(format!("duplicate portal anchor ID `{anchor_id}`"));
                    }
                }
                ViewKind::Portal { anchor_id, .. } => {
                    if anchor_id.trim().is_empty() || anchor_id.len() > 128 {
                        return Err("portal anchor ID must contain 1–128 bytes".to_owned());
                    }
                    state.portal_references.insert(anchor_id.clone());
                }
                _ => {}
            }
            if matches!(&node.kind, ViewKind::SelectionItem { group, key, action_id, .. } if group.is_empty() || group.chars().count() > 128 || key.is_empty() || key.chars().count() > 1024 || action_id.is_empty())
            {
                return Err("selection item requires a valid group, key, and action ID".to_owned());
            }
            if matches!(&node.kind, ViewKind::RadioButton { group, key, label, action_id, .. } if group.trim().is_empty() || group.chars().count() > 128 || key.trim().is_empty() || key.chars().count() > 1024 || label.trim().is_empty() || label.chars().count() > 1024 || action_id.trim().is_empty() || action_id.chars().count() > 256)
            {
                return Err(
                    "radio button requires a valid group, key, label, and action ID".to_owned(),
                );
            }
            if let ViewKind::RadioButton {
                group,
                selected: true,
                ..
            } = &node.kind
                && !state.selected_radio_groups.insert(group.clone())
            {
                return Err(format!(
                    "radio group `{group}` contains more than one selected option"
                ));
            }
            if matches!(&node.kind, ViewKind::ActionCard { action_id, label } if action_id.is_empty() || action_id.chars().count() > 256 || label.trim().is_empty() || label.chars().count() > 1024)
                || matches!(&node.kind, ViewKind::ActionArea { action_id, label, .. } if action_id.is_empty() || action_id.chars().count() > 256 || label.trim().is_empty() || label.chars().count() > 1024)
            {
                return Err(
                    "action card requires a valid action ID and accessible label".to_owned(),
                );
            }
            if matches!(&node.kind, ViewKind::CardStyled { style } if style.radius.is_some_and(|radius| !radius.is_finite() || !(0.0..=256.0).contains(&radius)) || style.radius_left.is_some_and(|radius| !radius.is_finite() || !(0.0..=256.0).contains(&radius)) || style.radius_right.is_some_and(|radius| !radius.is_finite() || !(0.0..=256.0).contains(&radius)) || style.elevation.is_some_and(|elevation| !elevation.is_finite() || !(0.0..=64.0).contains(&elevation)) || style.border_style.is_some_and(|border| !border.is_valid()))
            {
                return Err(
                    "styled card radius, elevation, or border dash geometry is outside its valid range"
                        .to_owned(),
                );
            }
            if let Some(accessibility) = &node.accessibility {
                for (field, value) in [
                    ("name", accessibility.name.as_deref()),
                    ("description", accessibility.description.as_deref()),
                ] {
                    if value
                        .is_some_and(|text| text.trim().is_empty() || text.chars().count() > 4096)
                    {
                        return Err(format!(
                            "accessibility {field} must contain 1–4096 characters"
                        ));
                    }
                }
                if accessibility.role.is_none()
                    && accessibility.name.is_none()
                    && accessibility.description.is_none()
                    && accessibility.tab_order.is_none()
                    && accessibility.focus_policy.is_none()
                {
                    return Err(
                        "accessibility metadata must define at least one property".to_owned()
                    );
                }
            }
            if node.id.0 > MAX_SAFE_JSON_INTEGER {
                return Err(format!(
                    "node ID {} exceeds the safe JSON integer range",
                    node.id.0
                ));
            }
            if check_structure && !state.ids.insert(node.id) {
                return Err(format!("duplicate node ID {}", node.id.0));
            }
            if check_structure
                && let Some(expected) = expected_path
                && node.identity != expected
            {
                return Err(format!(
                    "node {} has an identity path inconsistent with its parent",
                    node.id.0
                ));
            }
            if check_structure && !state.paths.insert(node.identity.clone()) {
                return Err(format!(
                    "duplicate node identity path at node {}",
                    node.id.0
                ));
            }

            let animation = match &node.kind {
                ViewKind::Positioned { animation, .. }
                | ViewKind::Offset { animation, .. }
                | ViewKind::SplitPane { animation, .. }
                | ViewKind::Opacity { animation, .. }
                | ViewKind::Scale { animation, .. }
                | ViewKind::Frame { animation, .. }
                | ViewKind::RelativeFrame { animation, .. }
                | ViewKind::Padding { animation, .. } => animation.as_ref(),
                _ => None,
            };
            if animation.is_some_and(|animation| !animation.is_valid()) {
                return Err(
                    "animation duration or spring damping ratio is outside its supported range"
                        .to_owned(),
                );
            }

            match &node.kind {
                ViewKind::Canvas { canvas_id }
                    if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 =>
                {
                    return Err("canvas ID must contain 1–128 characters".to_owned());
                }
                ViewKind::DragSource { action_id, payload }
                    if action_id.is_empty() || payload.len() > 4096 =>
                {
                    return Err(
                        "drag source needs a non-empty action ID and payload up to 4096 bytes"
                            .to_owned(),
                    );
                }
                ViewKind::DropTarget {
                    action_id, accepts, ..
                } if action_id.is_empty()
                    || accepts.len() > 6
                    || accepts
                        .iter()
                        .enumerate()
                        .any(|(index, accept)| accepts[index + 1..].contains(accept)) =>
                {
                    return Err(
                        "drop target action ID or accepted payload types are invalid".to_owned(),
                    );
                }
                ViewKind::ContextMenu { items } if !valid_context_items(items, 0, &mut 0) => {
                    return Err("context menu items are invalid".to_owned());
                }
                ViewKind::Tooltip { text, delay_ms }
                    if text.trim().is_empty()
                        || text.chars().count() > 512
                        || *delay_ms > 10_000 =>
                {
                    return Err("tooltip text or delay is invalid".to_owned());
                }
                ViewKind::NotificationToast {
                    status,
                    message,
                    duration_ms,
                } if status.is_empty()
                    || status.chars().count() > 64
                    || message.as_ref().is_some_and(|text| {
                        text.trim().is_empty() || text.chars().count() > 512
                    })
                    || !(1_000..=30_000).contains(duration_ms) =>
                {
                    return Err(
                        "notification toast status, message, or duration is invalid".to_owned()
                    );
                }
                ViewKind::Grid {
                    columns, spacing, ..
                } if !(1..=16).contains(columns) || *spacing > 256 => {
                    return Err("grid columns must be 1–16 and spacing at most 256".to_owned());
                }
                ViewKind::AdaptiveGrid {
                    min_item_width,
                    max_item_width,
                    max_columns,
                    spacing,
                } if !(1..=8192).contains(min_item_width)
                    || max_item_width
                        .is_some_and(|width| width < *min_item_width || width > 8192)
                    || !(1..=32).contains(max_columns)
                    || *spacing > 256 =>
                {
                    return Err("adaptive grid requires item width 1–8192, columns 1–32 and spacing at most 256".to_owned());
                }
                ViewKind::Responsive {
                    breakpoint,
                    regular_breakpoint,
                    has_compact,
                    has_regular,
                } if !(1..=32_768).contains(breakpoint)
                    || regular_breakpoint
                        .is_some_and(|regular| regular <= *breakpoint || regular > 32_768)
                    || regular_breakpoint.is_some() != *has_regular
                    || node.children.len()
                        != 1 + usize::from(*has_compact) + usize::from(*has_regular) =>
                {
                    return Err(
                        "responsive breakpoints or compact/regular branches are inconsistent"
                            .to_owned(),
                    );
                }
                ViewKind::RelativeFrame {
                    width,
                    height,
                    min_width,
                    max_width,
                    min_height,
                    max_height,
                    ..
                } if (width.is_none() && height.is_none())
                    || width.is_some_and(|value| {
                        !value.is_finite() || !(0.0..=4.0).contains(&value)
                    })
                    || height.is_some_and(|value| {
                        !value.is_finite() || !(0.0..=4.0).contains(&value)
                    })
                    || min_width.is_some() != max_width.is_some()
                    || (min_width.is_some() && width.is_none())
                    || min_width.is_some_and(|value| value > 32_768)
                    || max_width.is_some_and(|value| value > 32_768)
                    || min_width
                        .zip(*max_width)
                        .is_some_and(|(min, max)| min > max)
                    || min_height.is_some() != max_height.is_some()
                    || (min_height.is_some() && height.is_none())
                    || min_height.is_some_and(|value| value > 32_768)
                    || max_height.is_some_and(|value| value > 32_768)
                    || min_height
                        .zip(*max_height)
                        .is_some_and(|(min, max)| min > max) =>
                {
                    return Err("relative frame dimensions must be finite fractions from 0 to 4; width and height bounds must be paired, ordered, and at most 32768".to_owned());
                }
                ViewKind::GridSpan {
                    column,
                    row,
                    columns,
                    rows,
                } if !(1..=16).contains(columns)
                    || !(1..=256).contains(rows)
                    || column.is_some_and(|value| !(1..=16).contains(&value))
                    || row.is_some_and(|value| !(1..=256).contains(&value)) =>
                {
                    return Err("grid spans must use 1–16 columns and 1–256 rows".to_owned());
                }
                ViewKind::SplitPane { ratio, .. }
                    if !ratio.is_finite() || !(0.05..=0.95).contains(ratio) =>
                {
                    return Err(
                        "split pane ratio must be finite and between 0.05 and 0.95".to_owned()
                    );
                }
                ViewKind::Opacity {
                    opacity,
                    initial_opacity,
                    ..
                } if !opacity.is_finite()
                    || !(0.0..=1.0).contains(opacity)
                    || initial_opacity.is_some_and(|value| {
                        !value.is_finite() || !(0.0..=1.0).contains(&value)
                    }) =>
                {
                    return Err(
                        "opacity and its initial value must be finite and between 0 and 1"
                            .to_owned(),
                    );
                }
                ViewKind::Scale { factor, .. }
                    if !factor.is_finite() || !(0.01..=100.0).contains(factor) =>
                {
                    return Err("scale factor must be finite and between 0.01 and 100".to_owned());
                }
                ViewKind::HoverAction {
                    enter_action_id,
                    exit_action_id,
                    exit_delay_ms,
                    hover_group_id,
                } if (enter_action_id.is_none() && exit_action_id.is_none())
                    || [enter_action_id, exit_action_id]
                        .into_iter()
                        .flatten()
                        .any(|action| action.trim().is_empty() || action.chars().count() > 128)
                    || *exit_delay_ms > 5_000
                    || hover_group_id.as_ref().is_some_and(|group| {
                        group.is_empty()
                            || group.len() > 128
                            || !group
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
                    }) =>
                {
                    return Err(
                        "hover action needs valid action IDs, a group ID, and an exit delay up to 5000 ms"
                            .to_owned(),
                    );
                }
                ViewKind::FocusAction {
                    enter_action_id,
                    exit_action_id,
                } if (enter_action_id.is_none() && exit_action_id.is_none())
                    || [enter_action_id, exit_action_id]
                        .into_iter()
                        .flatten()
                        .any(|action| action.trim().is_empty() || action.chars().count() > 128) =>
                {
                    return Err(
                        "focus action needs at least one valid enter or exit action ID".to_owned(),
                    );
                }
                ViewKind::AspectRatio { ratio }
                    if !ratio.is_finite() || !(0.01..=100.0).contains(ratio) =>
                {
                    return Err("aspect ratio must be finite and between 0.01 and 100".to_owned());
                }
                ViewKind::Material { spec } if !spec.is_valid() => {
                    return Err(
                        "material properties are outside their supported finite ranges".to_owned(),
                    );
                }
                ViewKind::Material { spec } if !spec.is_render_supported() => {
                    return Err(
                        "material kind or effect is not implemented by the renderer yet".to_owned(),
                    );
                }
                ViewKind::Positioned {
                    top,
                    right,
                    bottom,
                    left,
                    ..
                } if [top, right, bottom, left]
                    .into_iter()
                    .flatten()
                    .any(|offset| !(-32_768..=32_768).contains(offset))
                    || (top.is_none() && right.is_none() && bottom.is_none() && left.is_none()) =>
                {
                    return Err("Positioned requires at least one edge offset, each at most 32768 logical pixels".to_owned());
                }
                ViewKind::Positioned {
                    top,
                    right,
                    bottom,
                    left,
                    width,
                    height,
                    ..
                } if width.is_some_and(|value| value > 32_768)
                    || height.is_some_and(|value| value > 32_768)
                    || (width.is_some() && left.is_some() && right.is_some())
                    || (height.is_some() && top.is_some() && bottom.is_some()) =>
                {
                    return Err("Positioned dimensions must be at most 32768 and cannot conflict with both opposing edges".to_owned());
                }
                ViewKind::Offset {
                    x,
                    y,
                    initial_x,
                    initial_y,
                    ..
                } if !(-32_768..=32_768).contains(x)
                    || !(-32_768..=32_768).contains(y)
                    || initial_x.is_some_and(|value| !(-32_768..=32_768).contains(&value))
                    || initial_y.is_some_and(|value| !(-32_768..=32_768).contains(&value)) =>
                {
                    return Err(
                        "Offset values must be between -32768 and 32768 logical pixels".to_owned(),
                    );
                }
                ViewKind::Offset {
                    animation: Some(animation),
                    ..
                } if !(1..=10_000).contains(&animation.duration_ms) => {
                    return Err("offset animation duration must be 1–10,000 ms".to_owned());
                }
                ViewKind::Scale {
                    animation: Some(animation),
                    ..
                } if !(1..=10_000).contains(&animation.duration_ms) => {
                    return Err("scale animation duration must be 1–10,000 ms".to_owned());
                }
                ViewKind::SplitPane {
                    animation: Some(animation),
                    ..
                } if !(1..=10_000).contains(&animation.duration_ms) => {
                    return Err("split pane animation duration must be 1–10,000 ms".to_owned());
                }
                ViewKind::VirtualList {
                    height,
                    row_height,
                    row_heights,
                    row_heights_revision,
                    overscan,
                    total_count,
                    start_index,
                    scroll_to,
                    grid,
                    ..
                } if *height == 0
                    || *row_height == 0
                    || *row_height > 4096
                    || row_heights_revision.is_some_and(|revision| {
                        revision > 9_007_199_254_740_991 || row_heights.is_none()
                    })
                    || row_heights.as_ref().is_some_and(|heights| {
                        heights.len() != *total_count
                            || heights.iter().any(|height| !(1..=4096).contains(height))
                            || grid.is_some()
                    })
                    || *overscan > 64
                    || start_index.saturating_add(node.children.len()) > *total_count
                    || (*total_count as u128) > 9_007_199_254_740_991_u128
                    || scroll_to.is_some_and(|index| index > 9_007_199_254_740_991)
                    || scroll_to.is_some_and(|index| index >= *total_count as u64)
                    || grid.is_some_and(|spec| {
                        !(1..=8192).contains(&spec.min_item_width)
                            || spec
                                .max_item_width
                                .is_some_and(|width| width < spec.min_item_width || width > 8192)
                            || !(1..=32).contains(&spec.max_columns)
                            || spec.spacing > 256
                    }) =>
                {
                    return Err(
                        "virtual list dimensions or overscan are outside the supported range"
                            .to_owned(),
                    );
                }
                ViewKind::ScrollView {
                    height, scroll_to, ..
                } if *height == 0
                    || scroll_to
                        .is_some_and(|offset| !(-1..=9_007_199_254_740_991).contains(&offset)) =>
                {
                    return Err(
                        "scroll view height or command is outside the supported range".to_owned(),
                    );
                }
                ViewKind::HorizontalScrollView { width, .. } if *width == 0 || *width > 32768 => {
                    return Err(
                        "horizontal scroll view width must be between 1 and 32768".to_owned()
                    );
                }
                ViewKind::MaxWidth { width } if *width == 0 => {
                    return Err("maximum width must be greater than zero".to_owned());
                }
                ViewKind::Grow { weight } if !(1..=64).contains(weight) => {
                    return Err("grow weight must be between 1 and 64".to_owned());
                }
                ViewKind::TextArea { height, .. } if !(48..=4096).contains(height) => {
                    return Err("text area height must be between 48 and 4096".to_owned());
                }
                ViewKind::LayoutLimits {
                    min_width,
                    max_width,
                    min_height,
                    max_height,
                } if min_width
                    .zip(*max_width)
                    .is_some_and(|(min, max)| min > max)
                    || min_height
                        .zip(*max_height)
                        .is_some_and(|(min, max)| min > max) =>
                {
                    return Err("layout minimum cannot exceed its maximum".to_owned());
                }
                ViewKind::TextSized { size, .. } if !(1..=512).contains(size) => {
                    return Err("text size must be between 1 and 512".to_owned());
                }
                ViewKind::StyledText {
                    size,
                    line_height,
                    letter_spacing,
                    ..
                } if size.is_some_and(|size| !(1..=512).contains(&size))
                    || line_height.is_some_and(|value| {
                        !value.is_finite() || !(1.0..=512.0).contains(&value)
                    })
                    || letter_spacing.is_some_and(|value| {
                        !value.is_finite() || !(-10.0..=100.0).contains(&value)
                    }) =>
                {
                    return Err("styled text size, line height, or letter spacing is outside its valid range".to_owned());
                }
                ViewKind::ProgressBar { value } if *value > 100 => {
                    return Err("progress value must be between 0 and 100".to_owned());
                }
                ViewKind::Spinner { size } if !(8..=128).contains(size) => {
                    return Err("spinner size must be between 8 and 128".to_owned());
                }
                ViewKind::Slider {
                    value,
                    min,
                    max,
                    step,
                    ..
                } if !value.is_finite()
                    || !min.is_finite()
                    || !max.is_finite()
                    || min >= max
                    || !(max - min).is_finite()
                    || value < min
                    || value > max =>
                {
                    return Err("slider value and finite bounds are invalid".to_owned());
                }
                ViewKind::Slider {
                    step: Some(step), ..
                } if !step.is_finite() || *step <= 0.0 => {
                    return Err("slider step must be finite and greater than zero".to_owned());
                }
                ViewKind::Divider {
                    orientation: _,
                    thickness,
                } if !(super::DIVIDER_MIN_THICKNESS..=super::DIVIDER_MAX_THICKNESS)
                    .contains(thickness) =>
                {
                    return Err(format!(
                        "divider thickness must be between {} and {} logical pixels",
                        super::DIVIDER_MIN_THICKNESS,
                        super::DIVIDER_MAX_THICKNESS
                    ));
                }
                ViewKind::Select {
                    selected, options, ..
                } if options.is_empty()
                    || options.len() > 256
                    || !options.iter().any(|option| option.id == *selected)
                    || options.iter().any(|option| {
                        option.id.trim().is_empty()
                            || option.id.chars().count() > 256
                            || option.label.trim().is_empty()
                            || option.label.chars().count() > 1024
                    })
                    || options.iter().enumerate().any(|(index, option)| {
                        options[index + 1..]
                            .iter()
                            .any(|other| other.id == option.id)
                    }) =>
                {
                    return Err("select options or selected value are invalid".to_owned());
                }
                ViewKind::Svg {
                    width,
                    height,
                    source,
                    ..
                } if *width == 0
                    || *height == 0
                    || *width > 4096
                    || *height > 4096
                    || source.chars().count() > 4_194_304 =>
                {
                    return Err(
                        "SVG dimensions or source length are outside the supported range"
                            .to_owned(),
                    );
                }
                ViewKind::Image {
                    width,
                    height,
                    source,
                    ..
                } if *width == 0
                    || *height == 0
                    || *width > 4096
                    || *height > 4096
                    || source.chars().count() > 4_194_304 =>
                {
                    return Err(
                        "image dimensions or source length are outside the supported range"
                            .to_owned(),
                    );
                }
                ViewKind::AssetImage {
                    asset_id,
                    revision,
                    width,
                    height,
                    ..
                } if asset_id.is_empty()
                    || asset_id.chars().count() > 1024
                    || *revision > 9_007_199_254_740_991
                    || *width == 0
                    || *height == 0
                    || *width > 4096
                    || *height > 4096 =>
                {
                    return Err(
                        "asset image ID or dimensions are outside the supported range".to_owned(),
                    );
                }
                ViewKind::Button {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::Checkbox {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::Slider {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::Select {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::SplitPane {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::Switch {
                    action_id: Some(action_id),
                    ..
                } if action_id.is_empty() => {
                    return Err("action IDs must not be empty".to_owned());
                }
                ViewKind::Overlay {
                    dismiss_action_id: Some(action_id),
                    ..
                } if action_id.is_empty() => {
                    return Err("overlay dismissal action ID must not be empty".to_owned());
                }
                ViewKind::Button {
                    action_value: Some(_),
                    action_id: None,
                    ..
                } => {
                    return Err("button action values require an action ID".to_owned());
                }
                ViewKind::Button {
                    icon_name,
                    icon_stroke_width,
                    icon_gap,
                    padding_x,
                    padding_y,
                    ..
                } if icon_stroke_width.is_some_and(|width| {
                    icon_name.is_none()
                        || !width.is_finite()
                        || !(crate::icons::MIN_STROKE_WIDTH..=crate::icons::MAX_STROKE_WIDTH)
                            .contains(&width)
                }) =>
                {
                    return Err(
                        "button icon stroke width requires an icon and must be between 0.5 and 4.0"
                            .to_owned(),
                    );
                }
                ViewKind::Button {
                    icon_name,
                    icon_gap,
                    padding_x,
                    padding_y,
                    corner_radius,
                    border_width,
                    ..
                } if (icon_gap.is_some() && icon_name.is_none())
                    || icon_gap.is_some_and(|value| value > 64)
                    || padding_x.is_some_and(|value| value > 128)
                    || padding_y.is_some_and(|value| value > 128)
                    || corner_radius.is_some_and(|value| value > 128)
                    || border_width.is_some_and(|value| value > 8) =>
                {
                    return Err("button icon gap must be 0–64, padding and corner radius 0–128, and border width 0–8 logical pixels".to_owned());
                }
                ViewKind::Button {
                    tooltip: Some(text),
                    ..
                } if text.trim().is_empty() || text.chars().count() > 512 => {
                    return Err("button tooltips must contain 1–512 characters".to_owned());
                }
                ViewKind::Button {
                    action_id,
                    selection_group,
                    selection_key,
                    selected,
                    swatch_color,
                    ..
                } if selection_group.is_some() != selection_key.is_some()
                    || selection_group
                        .as_ref()
                        .is_some_and(|group| group.is_empty() || group.chars().count() > 128)
                    || selection_key
                        .as_ref()
                        .is_some_and(|key| key.is_empty() || key.chars().count() > 1024)
                    || (selection_group.is_some() && action_id.is_none())
                    || (*selected && selection_group.is_none() && swatch_color.is_none()) =>
                {
                    return Err(
                        "selectable buttons require an action and valid group/key metadata"
                            .to_owned(),
                    );
                }
                ViewKind::TextField {
                    change_action_id,
                    submit_action_id,
                    ..
                } if change_action_id.as_ref().is_some_and(String::is_empty)
                    || submit_action_id.as_ref().is_some_and(String::is_empty) =>
                {
                    return Err("text field action IDs must not be empty".to_owned());
                }
                ViewKind::Markdown { spans }
                    if spans.len() > 2_048
                        || spans.iter().any(|span| {
                            span.text.chars().count() > 32_768
                                || (span.style == super::TextSpanStyle::Link)
                                    != span.target.is_some()
                                || span.target.as_ref().is_some_and(|target| {
                                    target.is_empty()
                                        || target.chars().count() > 2_048
                                        || target.chars().any(char::is_control)
                                })
                        })
                        || spans
                            .iter()
                            .map(|span| span.text.chars().count())
                            .sum::<usize>()
                            > 32_768 =>
                {
                    return Err(
                        "Markdown nodes exceed their span, text, or link-target limits".to_owned(),
                    );
                }
                ViewKind::TextArea {
                    change_action_id,
                    submit_action_id,
                    ..
                } if change_action_id.as_ref().is_some_and(String::is_empty)
                    || submit_action_id.as_ref().is_some_and(String::is_empty) =>
                {
                    return Err("text area action IDs must not be empty".to_owned());
                }
                _ => {}
            }

            let (container, max_children) = match node.kind {
                ViewKind::VStack
                | ViewKind::HStack
                | ViewKind::Stack { .. }
                | ViewKind::AlignedStack { .. }
                | ViewKind::Wrap { .. }
                | ViewKind::ZStack
                | ViewKind::SplitPane { .. }
                | ViewKind::Grid { .. }
                | ViewKind::AdaptiveGrid { .. }
                | ViewKind::Responsive { .. }
                | ViewKind::GridSpan { .. }
                | ViewKind::VirtualList { .. }
                | ViewKind::Center
                | ViewKind::Overlay { .. }
                | ViewKind::Portal { .. }
                | ViewKind::Card
                | ViewKind::CardStyled { .. }
                | ViewKind::ScrollView { .. }
                | ViewKind::HorizontalScrollView { .. } => (
                    true,
                    if matches!(
                        node.kind,
                        ViewKind::Overlay { .. } | ViewKind::SplitPane { .. }
                    ) {
                        Some(2)
                    } else if matches!(node.kind, ViewKind::GridSpan { .. }) {
                        Some(1)
                    } else {
                        None
                    },
                ),
                ViewKind::Frame { .. }
                | ViewKind::PortalAnchor { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::AspectRatio { .. }
                | ViewKind::Positioned { .. }
                | ViewKind::Offset { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::Grow { .. }
                | ViewKind::TableColumnTrack { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::Opacity { .. }
                | ViewKind::IgnorePointer { .. }
                | ViewKind::Scale { .. }
                | ViewKind::HoverAction { .. }
                | ViewKind::FocusAction { .. }
                | ViewKind::SyncScroll { .. }
                | ViewKind::Material { .. }
                | ViewKind::TextAlignment { .. } => (true, Some(1)),
                ViewKind::DragSource { .. }
                | ViewKind::DropTarget { .. }
                | ViewKind::ContextMenu { .. }
                | ViewKind::Tooltip { .. }
                | ViewKind::CursorRegion { .. }
                | ViewKind::NotificationToast { .. }
                | ViewKind::FocusScope { .. }
                | ViewKind::SelectionItem { .. } => (true, Some(1)),
                ViewKind::ForEach | ViewKind::ActionCard { .. } => (true, None),
                ViewKind::ActionArea { .. } => (true, Some(1)),
                ViewKind::Conditional { .. } => (true, Some(1)),
                _ => (false, Some(0)),
            };
            if !container && !node.children.is_empty() {
                return Err(format!("leaf node {} cannot have children", node.id.0));
            }
            if max_children.is_some_and(|maximum| node.children.len() > maximum) {
                return Err(format!("node {} has too many children", node.id.0));
            }
            if matches!(node.kind, ViewKind::SplitPane { .. }) && node.children.len() != 2 {
                return Err("split pane must contain exactly two children".to_owned());
            }
            if matches!(node.kind, ViewKind::ZStack) && node.children.is_empty() {
                return Err("ZStack must contain at least one child".to_owned());
            }
            if matches!(
                node.kind,
                ViewKind::Frame { .. }
                    | ViewKind::PortalAnchor { .. }
                    | ViewKind::Portal { .. }
                    | ViewKind::RelativeFrame { .. }
                    | ViewKind::AspectRatio { .. }
                    | ViewKind::Positioned { .. }
                    | ViewKind::Offset { .. }
                    | ViewKind::Aligned { .. }
                    | ViewKind::MaxWidth { .. }
                    | ViewKind::TableColumnTrack { .. }
                    | ViewKind::LayoutLimits { .. }
                    | ViewKind::Padding { .. }
                    | ViewKind::Opacity { .. }
                    | ViewKind::IgnorePointer { .. }
                    | ViewKind::Scale { .. }
                    | ViewKind::HoverAction { .. }
                    | ViewKind::FocusAction { .. }
                    | ViewKind::SyncScroll { .. }
                    | ViewKind::Material { .. }
                    | ViewKind::TextAlignment { .. }
                    | ViewKind::DragSource { .. }
                    | ViewKind::DropTarget { .. }
                    | ViewKind::ContextMenu { .. }
                    | ViewKind::Tooltip { .. }
                    | ViewKind::CursorRegion { .. }
                    | ViewKind::NotificationToast { .. }
                    | ViewKind::FocusScope { .. }
                    | ViewKind::SelectionItem { .. }
                    | ViewKind::ActionArea { .. }
            ) && node.children.len() != 1
            {
                return Err(format!(
                    "single-child container {} must have exactly one child",
                    node.id.0
                ));
            }
            if matches!(node.kind, ViewKind::Conditional { .. }) && node.children.len() == 1 {
                let ViewKind::Conditional { branch } = node.kind else {
                    return Err(format!("node {} changed kind during validation", node.id.0));
                };
                let child_path = check_structure.then(|| {
                    let mut child_path = node.identity.clone();
                    child_path.segments.push(NodePathSegment::Branch(branch));
                    child_path
                });
                walk(
                    &node.children[0],
                    child_path,
                    check_structure,
                    depth + 1,
                    state,
                )?;
                return Ok(());
            }
            if matches!(node.kind, ViewKind::Overlay { .. }) && node.children.len() != 2 {
                return Err(format!(
                    "overlay node {} must have exactly two children",
                    node.id.0
                ));
            }

            for (index, child) in node.children.iter().enumerate() {
                if !check_structure {
                    walk(child, None, false, depth + 1, state)?;
                    continue;
                }
                let segment = match node.kind {
                    ViewKind::ForEach | ViewKind::VirtualList { .. } => {
                        match child.identity.segments.last() {
                            Some(NodePathSegment::Key(key)) => {
                                match key {
                                    StableKey::Integer(value)
                                        if value.unsigned_abs() > MAX_SAFE_JSON_INTEGER =>
                                    {
                                        return Err(
                                            "integer key exceeds the safe JSON integer range"
                                                .to_owned(),
                                        );
                                    }
                                    StableKey::Unsigned(value)
                                        if *value > MAX_SAFE_JSON_INTEGER =>
                                    {
                                        return Err(
                                            "unsigned key exceeds the safe JSON integer range"
                                                .to_owned(),
                                        );
                                    }
                                    _ => {}
                                }
                                NodePathSegment::Key(key.clone())
                            }
                            _ => {
                                return Err(
                                    "ForEach children must use stable key path segments".to_owned()
                                );
                            }
                        }
                    }
                    ViewKind::ZStack
                        if let Some(NodePathSegment::Key(key)) = child.identity.segments.last() =>
                    {
                        match key {
                            StableKey::Integer(value)
                                if value.unsigned_abs() > MAX_SAFE_JSON_INTEGER =>
                            {
                                return Err(
                                    "integer key exceeds the safe JSON integer range".to_owned()
                                );
                            }
                            StableKey::Unsigned(value) if *value > MAX_SAFE_JSON_INTEGER => {
                                return Err(
                                    "unsigned key exceeds the safe JSON integer range".to_owned()
                                );
                            }
                            _ => {}
                        }
                        NodePathSegment::Key(key.clone())
                    }
                    ViewKind::Conditional { .. } => {
                        return Err("conditional children must match the active branch".to_owned());
                    }
                    _ => NodePathSegment::Slot(
                        u32::try_from(index).map_err(|_| "container has too many children")?,
                    ),
                };
                let mut child_path = node.identity.clone();
                child_path.segments.push(segment);
                walk(child, Some(child_path), true, depth + 1, state)?;
            }
            Ok(())
        }

        if !self.root.identity.segments.is_empty() {
            return Err("root node identity must be empty".to_owned());
        }
        let mut state = ValidationState {
            ids: HashSet::new(),
            paths: HashSet::new(),
            selection_keys: HashMap::new(),
            selected_radio_groups: HashSet::new(),
            portal_anchor_ids: HashSet::new(),
            portal_references: HashSet::new(),
            scroll_view_ids: HashMap::new(),
            scroll_sync_groups: Vec::new(),
            scroll_sync_members: HashSet::new(),
            node_count: 0,
        };
        walk(
            &self.root,
            check_structure.then(NodePath::default),
            check_structure,
            0,
            &mut state,
        )?;
        if let Some(missing) = state
            .portal_references
            .difference(&state.portal_anchor_ids)
            .next()
        {
            return Err(format!("portal refers to missing anchor `{missing}`"));
        }
        for (group_path, ids) in &state.scroll_sync_groups {
            for id in ids {
                let Some(view_path) = state.scroll_view_ids.get(id) else {
                    return Err(format!("scroll sync refers to missing scroll view `{id}`"));
                };
                if !view_path.segments.starts_with(&group_path.segments) {
                    return Err(format!(
                        "scroll view `{id}` must be inside the SyncScroll wrapper that names it"
                    ));
                }
            }
        }
        Ok(())
    }
}
