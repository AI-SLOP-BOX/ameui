use super::*;

impl ViewTree {
    pub const CURRENT_VERSION: u32 = 69;

    pub fn validate_version(&self) -> Result<(), UnsupportedViewTreeVersion> {
        if self.version == Self::CURRENT_VERSION {
            Ok(())
        } else {
            Err(UnsupportedViewTreeVersion {
                found: self.version,
                supported: Self::CURRENT_VERSION,
            })
        }
    }

    /// Validates invariants required by event routing, retained state, and the
    /// language-neutral tree contract before a host renders this snapshot.
    pub fn validate(&self) -> Result<(), String> {
        self.validate_internal(true)
    }

    pub(crate) fn compare_with_limits(
        &self,
        previous: Option<&Self>,
    ) -> Result<(bool, usize), String> {
        self.validate_version().map_err(|error| error.to_string())?;
        let previous = previous.filter(|tree| tree.version == self.version);
        let mut same = previous.is_some();
        let mut pending = vec![(&self.root, previous.map(|tree| &tree.root), 0usize)];
        let mut node_count = 0usize;
        while let Some((node, old_node, depth)) = pending.pop() {
            if depth > super::MAX_VIEW_TREE_DEPTH {
                return Err(format!(
                    "view tree exceeds the {}-level nesting limit",
                    super::MAX_VIEW_TREE_DEPTH
                ));
            }
            node_count = node_count
                .checked_add(1)
                .ok_or_else(|| "view tree node count overflowed".to_owned())?;
            if node_count > super::MAX_VIEW_TREE_NODES {
                return Err(format!(
                    "view tree exceeds the {}-node limit",
                    super::MAX_VIEW_TREE_NODES
                ));
            }
            if node_count
                .saturating_add(pending.len())
                .saturating_add(node.children.len())
                > super::MAX_VIEW_TREE_NODES
            {
                return Err(format!(
                    "view tree exceeds the {}-node limit",
                    super::MAX_VIEW_TREE_NODES
                ));
            }
            if let Some(old_node) = old_node {
                if node.id != old_node.id
                    || node.identity != old_node.identity
                    || node.dependencies != old_node.dependencies
                    || node.kind != old_node.kind
                    || node.accessibility != old_node.accessibility
                    || node.children.len() != old_node.children.len()
                {
                    same = false;
                }
            } else {
                same = false;
            }
            pending.extend(node.children.iter().enumerate().map(|(index, child)| {
                (
                    child,
                    old_node.and_then(|old| old.children.get(index)),
                    depth + 1,
                )
            }));
        }
        Ok((same, node_count))
    }

    pub(super) fn validate_built(&self) -> Result<(), String> {
        self.validate_internal(false)
    }

    fn validate_internal(&self, check_structure: bool) -> Result<(), String> {
        self.validate_version().map_err(|error| error.to_string())?;
        const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;
        struct ValidationState {
            ids: HashSet<ViewId>,
            paths: HashSet<NodePath>,
            selection_keys: HashMap<String, HashSet<String>>,
            scroll_ids: HashSet<String>,
            sync_groups: Vec<Vec<String>>,
            node_count: usize,
        }

        fn walk(
            node: &ViewNode,
            expected_path: Option<NodePath>,
            check_structure: bool,
            depth: usize,
            state: &mut ValidationState,
        ) -> Result<(), String> {
            if depth > super::MAX_VIEW_TREE_DEPTH {
                return Err(format!(
                    "view tree exceeds the {}-level nesting limit",
                    super::MAX_VIEW_TREE_DEPTH
                ));
            }
            state.node_count = state.node_count.saturating_add(1);
            if state.node_count > MAX_VIEW_TREE_NODES {
                return Err(format!(
                    "view tree exceeds the {}-node limit",
                    super::MAX_VIEW_TREE_NODES
                ));
            }
            let selection_identity = match &node.kind {
                ViewKind::Button {
                    selection_group: Some(group),
                    selection_key: Some(key),
                    ..
                }
                | ViewKind::SelectionItem { group, key, .. } => Some((group, key)),
                _ => None,
            };
            let scroll_id = match &node.kind {
                ViewKind::HorizontalScrollView { id, .. } => id.as_deref(),
                ViewKind::VirtualList { source_id, .. } => source_id.as_deref(),
                _ => None,
            };
            if let Some(scroll_id) = scroll_id
                && (scroll_id.trim().is_empty()
                    || scroll_id.chars().count() > 128
                    || !state.scroll_ids.insert(scroll_id.to_owned()))
            {
                return Err(
                    "scroll viewport IDs must be unique and contain 1–128 characters".to_owned(),
                );
            }
            if let ViewKind::SyncScroll { views, .. } = &node.kind {
                let unique = views.iter().collect::<HashSet<_>>();
                if views.len() < 2 || unique.len() != views.len() {
                    return Err(
                        "SyncScroll must name at least two distinct viewport IDs".to_owned()
                    );
                }
                state.sync_groups.push(views.clone());
            }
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
            if matches!(&node.kind, ViewKind::SelectionItem { group, key, action_id, .. } if group.is_empty() || group.chars().count() > 128 || key.is_empty() || key.chars().count() > 1024 || action_id.is_empty())
            {
                return Err("selection item requires a valid group, key, and action ID".to_owned());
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

            match &node.kind {
                ViewKind::CardStyled {
                    padding, spacing, ..
                } if padding.is_some_and(|value| value > 256)
                    || spacing.is_some_and(|value| value > 256) =>
                {
                    return Err(
                        "styled Card padding and spacing must be between 0 and 256".to_owned()
                    );
                }
                ViewKind::CardStyled {
                    hover_color,
                    hover_border_color,
                    hover_strength,
                    ..
                } if [hover_color.as_deref(), hover_border_color.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|value| {
                        let Some(hex) = value.strip_prefix('#') else {
                            return true;
                        };
                        hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                    || hover_strength.is_some_and(|value| {
                        !value.is_finite() || !(0.0..=1.0).contains(&value)
                    }) =>
                {
                    return Err("Card hover color or strength is invalid".to_owned());
                }
                ViewKind::CardStyled { hover_scale, .. }
                    if hover_scale.is_some_and(|value| {
                        !value.is_finite() || !(0.8..=1.2).contains(&value)
                    }) =>
                {
                    return Err("Card hover scale must be between 0.8 and 1.2".to_owned());
                }
                ViewKind::CardStyled {
                    hover_duration_ms, ..
                } if hover_duration_ms.is_some_and(|value| !(1..=10_000).contains(&value)) => {
                    return Err("Card hover duration must be between 1 and 10000 ms".to_owned());
                }
                ViewKind::CardStyled {
                    hover_elevation, ..
                } if hover_elevation
                    .is_some_and(|value| !value.is_finite() || !(0.0..=64.0).contains(&value)) =>
                {
                    return Err("Card hover elevation must be between 0 and 64".to_owned());
                }
                ViewKind::Button {
                    sort_field_binding,
                    sort_descending_binding,
                    ..
                } if sort_field_binding
                    .as_ref()
                    .is_some_and(|binding| binding.is_empty() || binding.len() > 128)
                    || sort_descending_binding
                        .as_ref()
                        .is_some_and(|binding| binding.is_empty() || binding.len() > 128)
                    || (sort_descending_binding.is_some() && sort_field_binding.is_none()) =>
                {
                    return Err("Table sort button bindings are invalid".to_owned());
                }
                ViewKind::Button {
                    swatch_color: Some(color),
                    action_id,
                    action_value,
                    ..
                } if color.strip_prefix('#').is_none_or(|hex| {
                    hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                }) || action_id.is_none()
                    || action_value.as_ref() != Some(color) =>
                {
                    return Err(
                        "ColorSwatches button color or binding action is invalid".to_owned()
                    );
                }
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
                ViewKind::DropTarget { action_id, .. } if action_id.is_empty() => {
                    return Err("drop target action ID must not be empty".to_owned());
                }
                ViewKind::ContextMenu { items }
                    if items.is_empty()
                        || items.len() > 64
                        || items.iter().any(|item| {
                            item.action_id.trim().is_empty()
                                || item.action_id.chars().count() > 256
                                || item.label.trim().is_empty()
                                || item.label.chars().count() > 256
                        })
                        || items.iter().enumerate().any(|(index, item)| {
                            items[index + 1..]
                                .iter()
                                .any(|other| other.action_id == item.action_id)
                        }) =>
                {
                    return Err("context menu items are invalid".to_owned());
                }
                ViewKind::Grid {
                    columns, spacing, ..
                } if !(1..=16).contains(columns) || *spacing > 256 => {
                    return Err("grid columns must be 1–16 and spacing at most 256".to_owned());
                }
                ViewKind::RelativeFrame {
                    height,
                    min_height,
                    max_height,
                } if !height.is_finite()
                    || !(0.0..=4.0).contains(height)
                    || min_height.is_some_and(|value| !(1..=32_768).contains(&value))
                    || max_height.is_some_and(|value| !(1..=32_768).contains(&value))
                    || matches!((min_height, max_height), (Some(min), Some(max)) if min > max) =>
                {
                    return Err("relative frame height must be a finite fraction from 0 to 4 with ordered 1–32768 pixel bounds".to_owned());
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
                ViewKind::Opacity { opacity, .. }
                    if !opacity.is_finite() || !(0.0..=1.0).contains(opacity) =>
                {
                    return Err("opacity must be finite and between 0 and 1".to_owned());
                }
                ViewKind::Scale { factor, .. }
                    if !factor.is_finite() || !(0.01..=100.0).contains(factor) =>
                {
                    return Err("scale factor must be finite and between 0.01 and 100".to_owned());
                }
                ViewKind::Positioned {
                    top,
                    right,
                    bottom,
                    left,
                } if [top, right, bottom, left]
                    .into_iter()
                    .flatten()
                    .any(|offset| *offset > 32768)
                    || (top.is_none() && right.is_none() && bottom.is_none() && left.is_none()) =>
                {
                    return Err("Positioned requires at least one edge offset, each at most 32768 logical pixels".to_owned());
                }
                ViewKind::Offset { x, y }
                    if !(-32_768..=32_768).contains(x) || !(-32_768..=32_768).contains(y) =>
                {
                    return Err("Offset shifts must stay within ±32768 logical pixels".to_owned());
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
                    overscan,
                    total_count,
                    start_index,
                    ..
                } if *height == 0
                    || *row_height == 0
                    || *row_height > 4096
                    || *overscan > 64
                    || start_index.saturating_add(node.children.len()) > *total_count
                    || (*total_count as u128) > 9_007_199_254_740_991_u128 =>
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
                ViewKind::TextWeighted { size, .. } if !(1..=512).contains(size) => {
                    return Err("text size must be between 1 and 512".to_owned());
                }
                ViewKind::ProgressBar { value } if *value > 100 => {
                    return Err("progress value must be between 0 and 100".to_owned());
                }
                ViewKind::Slider {
                    value, min, max, ..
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
                ViewKind::CommandPalette {
                    commands,
                    placeholder,
                    ..
                } if commands.is_empty()
                    || placeholder
                        .as_ref()
                        .is_some_and(|p| p.chars().count() > 256)
                    || commands.len() > 1024
                    || commands.iter().any(|command| {
                        command.id.trim().is_empty()
                            || command.id.chars().count() > 256
                            || command.label.trim().is_empty()
                            || command.label.chars().count() > 1024
                            || command.hint.as_ref().is_some_and(|hint| {
                                hint.trim().is_empty() || hint.chars().count() > 256
                            })
                    })
                    || commands.iter().enumerate().any(|(index, command)| {
                        commands[index + 1..]
                            .iter()
                            .any(|other| other.id == command.id)
                    }) =>
                {
                    return Err("command palette commands are invalid".to_owned());
                }
                ViewKind::FontPicker { selected, .. } if selected.chars().count() > 256 => {
                    return Err("font picker selected family is invalid".to_owned());
                }
                ViewKind::GradientPicker { angle, stops, .. }
                    if *angle > 359
                        || !(2..=32).contains(&stops.len())
                        || stops.iter().any(|stop| {
                            !stop.position.is_finite()
                                || !(0.0..=100.0).contains(&stop.position)
                                || !stop.color.starts_with('#')
                                || (stop.color.len() != 7 && stop.color.len() != 9)
                                || !stop
                                    .color
                                    .bytes()
                                    .skip(1)
                                    .all(|byte| byte.is_ascii_hexdigit())
                        }) =>
                {
                    return Err("gradient picker angle or stops are invalid".to_owned());
                }
                ViewKind::CurveEditor { points, .. }
                    if {
                        let in_range = points.iter().all(|point| {
                            point.x.is_finite()
                                && point.y.is_finite()
                                && (0.0..=1.0).contains(&point.x)
                                && (0.0..=1.0).contains(&point.y)
                        });
                        let min_x = points
                            .iter()
                            .map(|point| point.x)
                            .fold(f32::INFINITY, f32::min);
                        let max_x = points
                            .iter()
                            .map(|point| point.x)
                            .fold(f32::NEG_INFINITY, f32::max);
                        !(2..=128).contains(&points.len())
                            || !in_range
                            || min_x.abs() > 1e-3
                            || (max_x - 1.0).abs() > 1e-3
                    } =>
                {
                    return Err("curve editor points are invalid".to_owned());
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
                | ViewKind::CommandPalette {
                    action_id: Some(action_id),
                    ..
                }
                | ViewKind::SplitPane {
                    action_id: Some(action_id),
                    ..
                } if action_id.is_empty() => {
                    return Err("action IDs must not be empty".to_owned());
                }
                ViewKind::Overlay {
                    dismiss_action_id: Some(action_id),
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
                    icon_name: Some(name),
                    ..
                } if name.is_empty()
                    || name.len() > 64
                    || !crate::icons::names().any(|known| known == name) =>
                {
                    return Err(format!("button icon `{name}` is not a built-in Ame icon"));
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
                    // A color swatch derives selection from its color binding instead of a button group.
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
                | ViewKind::Responsive { .. }
                | ViewKind::GridSpan { .. }
                | ViewKind::VirtualList { .. }
                | ViewKind::Center
                | ViewKind::Overlay { .. }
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
                ViewKind::SyncScroll { .. } => (true, Some(1)),
                ViewKind::Frame { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::Positioned { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::Grow { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::Opacity { .. }
                | ViewKind::Offset { .. }
                | ViewKind::Scale { .. }
                | ViewKind::Material { .. }
                | ViewKind::PointerLighting { .. }
                | ViewKind::HoverAction { .. } => (true, Some(1)),
                // The button remains the sole interaction owner; its optional
                // child supplies layout and pixels, not a second hit target.
                ViewKind::Button { .. } => (true, Some(1)),
                ViewKind::DragSource { .. }
                | ViewKind::DropTarget { .. }
                | ViewKind::ContextMenu { .. }
                | ViewKind::SelectionItem { .. } => (true, Some(1)),
                ViewKind::ForEach | ViewKind::AdaptiveGrid { .. } => (true, None),
                ViewKind::Accordion { .. } => (true, Some(1)),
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
            if let ViewKind::Responsive {
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
            } = node.kind
                && (!(1..=32_768).contains(&breakpoint)
                    || regular_breakpoint
                        .is_some_and(|value| value <= breakpoint || value > 32_768)
                    || regular_breakpoint.is_some() != has_regular
                    || node.children.len()
                        != 1 + usize::from(has_compact) + usize::from(has_regular))
            {
                return Err("responsive branches or breakpoints are inconsistent".to_owned());
            }
            if matches!(node.kind, ViewKind::ZStack) && node.children.is_empty() {
                return Err("ZStack must contain at least one child".to_owned());
            }
            if matches!(
                node.kind,
                ViewKind::Frame { .. }
                    | ViewKind::RelativeFrame { .. }
                    | ViewKind::Positioned { .. }
                    | ViewKind::Aligned { .. }
                    | ViewKind::MaxWidth { .. }
                    | ViewKind::LayoutLimits { .. }
                    | ViewKind::Padding { .. }
                    | ViewKind::Opacity { .. }
                    | ViewKind::Scale { .. }
                    | ViewKind::DragSource { .. }
                    | ViewKind::DropTarget { .. }
                    | ViewKind::ContextMenu { .. }
                    | ViewKind::SelectionItem { .. }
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
            scroll_ids: HashSet::new(),
            sync_groups: Vec::new(),
            node_count: 0,
        };
        walk(
            &self.root,
            check_structure.then(NodePath::default),
            check_structure,
            0,
            &mut state,
        )?;
        if state
            .sync_groups
            .iter()
            .flatten()
            .any(|id| !state.scroll_ids.contains(id))
        {
            return Err("SyncScroll references a missing scroll viewport ID".to_owned());
        }
        Ok(())
    }

    pub fn node_paths(&self) -> impl Iterator<Item = &NodePath> {
        let mut paths = Vec::new();
        let mut pending = vec![&self.root];
        while let Some(node) = pending.pop() {
            paths.push(&node.identity);
            pending.extend(node.children.iter().rev());
        }
        paths.into_iter()
    }

    pub fn asset_keys(&self) -> HashSet<crate::asset::AssetKey> {
        let mut keys = HashSet::new();
        let mut pending = vec![&self.root];
        while let Some(node) = pending.pop() {
            if let ViewKind::AssetImage {
                asset_id, revision, ..
            } = &node.kind
            {
                keys.insert(crate::asset::AssetKey {
                    id: asset_id.clone(),
                    revision: *revision,
                });
            }
            pending.extend(node.children.iter());
        }
        keys
    }

    /// Extracts all inline SVG and image assets defined across this view tree.
    /// Returns pairs of `(suggested_filename, content_bytes)`.
    pub fn extract_assets(&self) -> Vec<(String, Vec<u8>)> {
        let mut assets = Vec::new();
        let mut pending = vec![&self.root];
        let mut svg_index = 0usize;
        let mut image_index = 0usize;
        while let Some(node) = pending.pop() {
            match &node.kind {
                ViewKind::Svg { source, .. } => {
                    svg_index += 1;
                    let filename = format!("svg_asset_{svg_index:03}.svg");
                    assets.push((filename, source.as_bytes().to_vec()));
                }
                ViewKind::Image { source, .. } if source.starts_with("data:image/") => {
                    image_index += 1;
                    if let Some((header, data)) = source.split_once(',') {
                        let ext = if header.contains("image/png") {
                            "png"
                        } else if header.contains("image/jpeg") || header.contains("image/jpg") {
                            "jpg"
                        } else if header.contains("image/svg+xml") {
                            "svg"
                        } else if header.contains("image/webp") {
                            "webp"
                        } else {
                            "bin"
                        };
                        let filename = format!("image_asset_{image_index:03}.{ext}");
                        let bytes = if header.contains(";base64") {
                            // Decode base64 if standard padding/chars or raw
                            use base64::Engine;
                            base64::engine::general_purpose::STANDARD
                                .decode(data.trim())
                                .unwrap_or_else(|_| data.as_bytes().to_vec())
                        } else {
                            data.as_bytes().to_vec()
                        };
                        assets.push((filename, bytes));
                    }
                }
                _ => {}
            }
            pending.extend(node.children.iter().rev());
        }
        assets
    }

    /// Finds a node by its event-routing ID in this snapshot.
    pub fn node(&self, id: ViewId) -> Option<&ViewNode> {
        let mut pending = vec![&self.root];
        while let Some(node) = pending.pop() {
            if node.id == id {
                return Some(node);
            }
            pending.extend(node.children.iter());
        }
        None
    }

    /// Returns the language-neutral button action attached to this snapshot node.
    pub fn button_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Button { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns an overlay's optional backdrop/Escape dismissal action.
    pub fn overlay_dismiss_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Overlay { dismiss_action_id } => dismiss_action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral checkbox change action on a node.
    pub fn checkbox_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Checkbox { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral slider change action on a node.
    /// Returns the language-neutral stepper-change action on a node.
    pub fn stepper_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Stepper { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral timeline scrub action on a node.
    pub fn timeline_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Timeline { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral pagination-change action on a node.
    pub fn pagination_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Pagination { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral date-change action on a node.
    pub fn date_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::DatePicker { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral color-change action on a node.
    pub fn color_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::ColorPicker { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    pub fn slider_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Slider { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral selection-change action on a node.
    pub fn select_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::Select { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the curve-edit action on a curve editor node.
    pub fn curve_editor_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::CurveEditor { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the gradient-edit action on a gradient picker node.
    pub fn gradient_picker_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::GradientPicker { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the font-choice action on a font picker node.
    pub fn font_picker_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::FontPicker { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the command-selection action on a command palette node.
    pub fn command_palette_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::CommandPalette { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    pub fn split_pane_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::SplitPane { action_id, .. } => action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral text-change action attached to this snapshot node.
    pub fn text_change_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::TextField {
                change_action_id, ..
            }
            | ViewKind::TextArea {
                change_action_id, ..
            } => change_action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns the language-neutral text-submit action attached to this snapshot node.
    pub fn text_submit_action_id(&self, target: ViewId) -> Option<&str> {
        match &self.node(target)?.kind {
            ViewKind::TextField {
                submit_action_id, ..
            }
            | ViewKind::TextArea {
                submit_action_id, ..
            } => submit_action_id.as_deref(),
            _ => None,
        }
    }

    /// Returns nodes whose declarative expressions read any of the changed states.
    pub fn nodes_depending_on(
        &self,
        changed: &HashSet<StateId>,
    ) -> impl Iterator<Item = &ViewNode> {
        fn collect<'a>(
            node: &'a ViewNode,
            changed: &HashSet<StateId>,
            found: &mut Vec<&'a ViewNode>,
        ) {
            if node
                .dependencies
                .iter()
                .any(|dependency| changed.contains(dependency))
            {
                found.push(node);
            }
            for child in &node.children {
                collect(child, changed, found);
            }
        }

        let mut nodes = Vec::new();
        collect(&self.root, changed, &mut nodes);
        nodes.into_iter()
    }

    /// Compares two built snapshots by persistent identity, never by transient `ViewId`.
    /// This is a conservative invalidation diff: changed node content invalidates both
    /// layout and paint until those systems provide more precise property-level tracking.
    pub fn diff(&self, next: &Self) -> TreeDiff {
        #[derive(Clone, Copy)]
        struct Position<'a> {
            node: &'a ViewNode,
            parent: Option<&'a NodePath>,
            index: usize,
        }

        fn flatten<'a>(
            node: &'a ViewNode,
            parent: Option<&'a NodePath>,
            index: usize,
            into: &mut HashMap<NodePath, Position<'a>>,
        ) {
            into.insert(
                node.identity.clone(),
                Position {
                    node,
                    parent,
                    index,
                },
            );
            for (index, child) in node.children.iter().enumerate() {
                flatten(child, Some(&node.identity), index, into);
            }
        }

        let mut old_nodes = HashMap::new();
        let mut new_nodes = HashMap::new();
        flatten(&self.root, None, 0, &mut old_nodes);
        flatten(&next.root, None, 0, &mut new_nodes);

        let mut changes = Vec::new();
        for (identity, old) in &old_nodes {
            match new_nodes.get(identity) {
                None => changes.push(NodeChange {
                    identity: identity.clone(),
                    kind: NodeChangeKind::Removed,
                    layout_dirty: true,
                    paint_dirty: true,
                }),
                Some(new)
                    if old.node.kind != new.node.kind
                        || old.node.dependencies != new.node.dependencies =>
                {
                    changes.push(NodeChange {
                        identity: identity.clone(),
                        kind: NodeChangeKind::Updated,
                        layout_dirty: true,
                        paint_dirty: true,
                    })
                }
                Some(new) if old.parent != new.parent || old.index != new.index => {
                    changes.push(NodeChange {
                        identity: identity.clone(),
                        kind: NodeChangeKind::Moved,
                        layout_dirty: true,
                        paint_dirty: true,
                    });
                }
                _ => {}
            }
        }
        for identity in new_nodes.keys() {
            if !old_nodes.contains_key(identity) {
                changes.push(NodeChange {
                    identity: identity.clone(),
                    kind: NodeChangeKind::Inserted,
                    layout_dirty: true,
                    paint_dirty: true,
                });
            }
        }
        changes.sort_by(|a, b| {
            a.identity
                .segments
                .len()
                .cmp(&b.identity.segments.len())
                .then_with(|| format!("{:?}", a.identity).cmp(&format!("{:?}", b.identity)))
        });
        TreeDiff {
            from_version: self.version,
            to_version: next.version,
            requires_full_rebuild: self.version != next.version,
            changes,
        }
    }
}
