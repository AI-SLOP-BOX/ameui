use super::*;

fn percent_decode_data_uri(input: &str) -> Vec<u8> {
    let raw = input.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'%' && index + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[index + 1..index + 3])
                && let Ok(byte) = u8::from_str_radix(hex, 16)
            {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(raw[index]);
        index += 1;
    }
    out
}

impl ViewTree {
    pub const CURRENT_VERSION: u32 = 80;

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
        let mut pending = Vec::with_capacity(64);
        pending.push((&self.root, previous.map(|tree| &tree.root), 0usize));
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
            if same {
                if let Some(old_node) = old_node {
                    if node.id != old_node.id
                        || node.identity != old_node.identity
                        || node.dependencies != old_node.dependencies
                        || node.kind != old_node.kind
                        || node.modifiers != old_node.modifiers
                        || node.accessibility != old_node.accessibility
                        || node.children.len() != old_node.children.len()
                    {
                        same = false;
                    }
                } else {
                    same = false;
                }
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
                            let Ok(bytes) =
                                base64::engine::general_purpose::STANDARD.decode(data.trim())
                            else {
                                continue;
                            };
                            bytes
                        } else {
                            percent_decode_data_uri(data)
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
            ViewKind::AccessibleHitArea { action_id } => action_id.as_deref(),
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
            ViewKind::Slider { action_id, .. } | ViewKind::Knob { action_id, .. } => {
                action_id.as_deref()
            }
            // REQ-542: a compact DragValue is painted as a TextField but its
            // scrub gesture dispatches through the slider action path.
            ViewKind::TextField {
                change_action_id,
                scrub: Some(_),
                ..
            } => change_action_id.as_deref(),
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
                        || old.node.dependencies != new.node.dependencies
                        || old.node.modifiers != new.node.modifiers
                        || old.node.accessibility != new.node.accessibility =>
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
