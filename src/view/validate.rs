use super::validate_details::validate_kind_details;
use super::*;

impl ViewTree {
    pub(crate) fn validate_internal(&self, check_structure: bool) -> Result<(), String> {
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
                ViewKind::HorizontalVirtualList { source_id, .. }
                | ViewKind::VirtualList { source_id, .. } => source_id.as_deref(),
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
                    ("fallback_name", accessibility.fallback_name.as_deref()),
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
                    && accessibility.fallback_name.is_none()
                    && accessibility.expanded.is_none()
                    && accessibility.selected.is_none()
                    && accessibility.level.is_none()
                    && accessibility.row_index.is_none()
                    && accessibility.column_index.is_none()
                    && accessibility.row_count.is_none()
                    && accessibility.column_count.is_none()
                    && accessibility.live.is_none()
                    && accessibility.reading_order.is_none()
                    && accessibility.custom_actions.is_empty()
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

            validate_kind_details(node)?;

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
                | ViewKind::HorizontalVirtualList { .. }
                | ViewKind::Center
                | ViewKind::Overlay { .. }
                | ViewKind::ZoomLod { .. }
                | ViewKind::Card
                | ViewKind::CardStyled { .. }
                | ViewKind::ScrollView { .. }
                | ViewKind::HorizontalScrollView { .. }
                | ViewKind::Ledger { .. } => (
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
                ViewKind::TableColumnTrack { .. } => (true, Some(1)),
                ViewKind::Frame { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::RelativeWidth { .. }
                | ViewKind::Positioned { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::Grow { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::Opacity { .. }
                | ViewKind::Cursor { .. }
                | ViewKind::Tooltip { .. }
                | ViewKind::Offset { .. }
                | ViewKind::Scale { .. }
                | ViewKind::Spin { .. }
                | ViewKind::AutoHide
                | ViewKind::BottomSheetPanel { .. }
                | ViewKind::Magnify { .. }
                | ViewKind::Shimmer { .. }
                | ViewKind::Liquid { .. }
                | ViewKind::Pendulum { .. }
                | ViewKind::PressScale { .. }
                | ViewKind::Feel { .. }
                | ViewKind::Ripple { .. }
                | ViewKind::DragInertia { .. }
                | ViewKind::BorderTracer { .. }
                | ViewKind::MotionBlur { .. }
                | ViewKind::PageCurl { .. }
                | ViewKind::Chain { .. }
                | ViewKind::Collision { .. }
                | ViewKind::Flocking { .. }
                | ViewKind::HeightReveal { .. }
                | ViewKind::Minimize { .. }
                | ViewKind::RollingNumber { .. }
                | ViewKind::ChartLine { .. }
                | ViewKind::ProgressMorph { .. }
                | ViewKind::Haze { .. }
                | ViewKind::Glow { .. }
                | ViewKind::Float { .. }
                | ViewKind::Tilt { .. }
                | ViewKind::Orbit { .. }
                | ViewKind::Radiate { .. }
                | ViewKind::Typewriter { .. }
                | ViewKind::Reveal { .. }
                | ViewKind::Material { .. }
                | ViewKind::PointerLighting { .. }
                | ViewKind::HoverAction { .. }
                | ViewKind::AccessibleHitArea { .. } => (true, Some(1)),
                // The button remains the sole interaction owner; its optional
                // child supplies layout and pixels, not a second hit target.
                ViewKind::Button { .. } => (true, Some(1)),
                ViewKind::DragSource { .. }
                | ViewKind::DropTarget { .. }
                | ViewKind::GestureSurface { .. }
                | ViewKind::BackdropBlur { .. }
                | ViewKind::PaintEffect { .. }
                | ViewKind::Lottie { .. }
                | ViewKind::LevelMeter { .. }
                | ViewKind::ContextMenu { .. }
                | ViewKind::SelectionItem { .. } => (true, Some(1)),
                ViewKind::ForEach
                | ViewKind::AdaptiveGrid { .. }
                | ViewKind::KeepAlive { .. }
                | ViewKind::DeckSwitcher { .. } => (true, None),
                ViewKind::Accordion { .. } => (true, Some(1)),
                ViewKind::Conditional { .. } | ViewKind::AnimatedVisibility => (true, Some(1)),
                ViewKind::Static => (true, Some(1)),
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
            if matches!(node.kind, ViewKind::AnimatedVisibility) && node.children.is_empty() {
                return Err("animated visibility must contain exactly one child".to_owned());
            }
            if let ViewKind::KeepAlive { selected } = &node.kind {
                if node.children.is_empty() {
                    return Err("keep alive must contain at least one page".to_owned());
                }
                if usize::try_from(*selected).map_or(true, |index| index >= node.children.len()) {
                    return Err("keep alive selected page is out of range".to_owned());
                }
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
                    | ViewKind::Cursor { .. }
                    | ViewKind::Tooltip { .. }
                    | ViewKind::Scale { .. }
                    | ViewKind::Spin { .. }
                    | ViewKind::AutoHide
                    | ViewKind::BottomSheetPanel { .. }
                    | ViewKind::Magnify { .. }
                    | ViewKind::DragSource { .. }
                    | ViewKind::DropTarget { .. }
                    | ViewKind::GestureSurface { .. }
                    | ViewKind::BackdropBlur { .. }
                    | ViewKind::PaintEffect { .. }
                    | ViewKind::Lottie { .. }
                    | ViewKind::LevelMeter { .. }
                    | ViewKind::ContextMenu { .. }
                    | ViewKind::SelectionItem { .. }
                    | ViewKind::Accordion { .. }
                    | ViewKind::Shimmer { .. }
                    | ViewKind::Liquid { .. }
                    | ViewKind::Pendulum { .. }
                    | ViewKind::PressScale { .. }
                    | ViewKind::Feel { .. }
                    | ViewKind::Ripple { .. }
                    | ViewKind::DragInertia { .. }
                    | ViewKind::BorderTracer { .. }
                    | ViewKind::MotionBlur { .. }
                    | ViewKind::PageCurl { .. }
                    | ViewKind::Chain { .. }
                    | ViewKind::Collision { .. }
                    | ViewKind::Flocking { .. }
                    | ViewKind::HeightReveal { .. }
                    | ViewKind::Minimize { .. }
                    | ViewKind::RollingNumber { .. }
                    | ViewKind::ChartLine { .. }
                    | ViewKind::ProgressMorph { .. }
                    | ViewKind::Haze { .. }
                    | ViewKind::Glow { .. }
                    | ViewKind::Float { .. }
                    | ViewKind::Tilt { .. }
                    | ViewKind::Orbit { .. }
                    | ViewKind::Radiate { .. }
                    | ViewKind::Typewriter { .. }
                    | ViewKind::Reveal { .. }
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
                    ViewKind::ForEach
                    | ViewKind::VirtualList { .. }
                    | ViewKind::HorizontalVirtualList { .. } => {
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
}
