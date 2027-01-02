use super::*;

impl WidgetRenderer {
    pub(crate) fn retain_text_caches_for_tree(&mut self, tree: &ViewTree) {
        fn collect<'a>(
            node: &'a ViewNode,
            ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            active_borrowed: &mut HashSet<&'a str>,
            active_owned: &mut HashSet<String>,
        ) {
            match &node.kind {
                ViewKind::Text(text)
                | ViewKind::SelectableText(text)
                | ViewKind::Title(text)
                | ViewKind::Caption(text)
                | ViewKind::TextSized { text, .. }
                | ViewKind::TextWeighted { text, .. } => {
                    active_borrowed.insert(text.as_str());
                }
                ViewKind::Markdown { spans } => {
                    active_owned.insert(markdown_plain_text(spans));
                    active_owned.insert(markdown_cache_signature(spans));
                }
                ViewKind::Button { label, .. }
                | ViewKind::Checkbox { label, .. }
                | ViewKind::Switch { label, .. } => {
                    active_borrowed.insert(label.as_str());
                }
                ViewKind::Select { options, .. } => {
                    active_borrowed.extend(options.iter().map(|option| option.label.as_str()));
                }
                ViewKind::TextField {
                    value, placeholder, ..
                }
                | ViewKind::TextArea {
                    value, placeholder, ..
                } => {
                    active_borrowed.insert(value.as_str());
                    active_borrowed.insert(placeholder.as_str());
                }
                _ => {}
            }
            if matches!(
                node.kind,
                ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
            ) {
                let range = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[range] {
                    collect(child, ranges, active_borrowed, active_owned);
                }
            } else {
                for child in &node.children {
                    collect(child, ranges, active_borrowed, active_owned);
                }
            }
        }

        let mut active_borrowed = HashSet::new();
        let mut active_owned = HashSet::new();
        collect(
            &tree.root,
            &self.virtual_ranges,
            &mut active_borrowed,
            &mut active_owned,
        );
        self.text_buffers.retain(|(text, _), _| {
            active_borrowed.contains(text.as_str())
                || active_owned.contains(text.as_str())
                || text.starts_with("markdown:")
        });
        self.text_buffer_recency
            .retain(|key, _| self.text_buffers.contains_key(key));
        self.text_buffer_evict_heap
            .retain(|std::cmp::Reverse((_, key))| self.text_buffers.contains_key(key));
        self.text_measurements
            .retain(|TextMeasureKey(text, _, _), _| {
                active_borrowed.contains(text.as_str()) || active_owned.contains(text.as_str())
            });
        self.text_measurement_order
            .retain(|key| self.text_measurements.contains_key(key));
        self.text_measurement_cache_bytes = self
            .text_measurements
            .keys()
            .map(text_measurement_entry_bytes)
            .sum();
    }

    /// Total entries in the text measurement LRU — used by the harness to
    /// pin that a batch of prewarm measurements actually landed in the cache.
    #[doc(hidden)]
    pub fn text_measurement_cache_len(&self) -> usize {
        self.text_measurements.len()
    }

    pub(crate) fn touch_text_buffer(&mut self, key: &(String, u32)) {
        const TEXT_BUFFER_CACHE_CAPACITY: usize = 1024;
        self.text_buffer_clock = self.text_buffer_clock.wrapping_add(1);
        if let Some(used_at) = self.text_buffer_recency.get_mut(key) {
            *used_at = self.text_buffer_clock;
            return;
        }
        if !self.text_buffers.contains_key(key)
            && self.text_buffers.len() >= TEXT_BUFFER_CACHE_CAPACITY
        {
            while let Some(std::cmp::Reverse((stamp, candidate))) =
                self.text_buffer_evict_heap.pop()
            {
                match self.text_buffer_recency.get(&candidate).copied() {
                    Some(current_stamp) if current_stamp == stamp => {
                        self.text_buffers.remove(&candidate);
                        self.text_buffer_recency.remove(&candidate);
                        break;
                    }
                    Some(current_stamp) => {
                        self.text_buffer_evict_heap
                            .push(std::cmp::Reverse((current_stamp, candidate)));
                    }
                    None => {}
                }
            }
        }
        self.text_buffer_recency
            .insert(key.clone(), self.text_buffer_clock);
        self.text_buffer_evict_heap
            .push(std::cmp::Reverse((self.text_buffer_clock, key.clone())));
    }

    pub(crate) fn cache_text_measurement(&mut self, key: TextMeasureKey, measured: (f32, f32)) {
        const TEXT_MEASUREMENT_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
        let entry_bytes = text_measurement_entry_bytes(&key);
        if entry_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            return;
        }

        let replacing_bytes = self
            .text_measurements
            .get_key_value(&key)
            .map(|(existing, _)| text_measurement_entry_bytes(existing))
            .unwrap_or(0);
        let mut target_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        let mut replaced_key_was_queued = false;
        while target_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            let Some(oldest) = self.text_measurement_order.pop_front() else {
                break;
            };
            if oldest == key {
                replaced_key_was_queued = true;
                continue;
            }
            if let Some((removed, _)) = self.text_measurements.remove_entry(&oldest) {
                let removed_bytes = text_measurement_entry_bytes(&removed);
                target_bytes = target_bytes.saturating_sub(removed_bytes);
                self.text_measurement_cache_bytes = self
                    .text_measurement_cache_bytes
                    .saturating_sub(removed_bytes);
            }
        }

        if replacing_bytes == 0 || replaced_key_was_queued {
            self.text_measurement_order.push_back(key.clone());
        }
        self.text_measurement_cache_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        self.text_measurements.insert(key, measured);
    }
}

/// Every path the view-state store may address for a node in `tree`: the
/// node's own structural identity plus the derived pressed-state path that
/// button-like controls ask for.
pub(crate) fn collect_view_state_paths(root: &ViewNode) -> HashSet<crate::view::NodePath> {
    fn walk(node: &ViewNode, paths: &mut HashSet<crate::view::NodePath>) {
        paths.insert(node.identity.clone());
        paths.insert(button_pressed_path(&node.identity));
        for child in &node.children {
            walk(child, paths);
        }
    }
    let mut paths = HashSet::new();
    walk(root, &mut paths);
    paths
}

/// Paths of every node in `tree` whose kind matches `matches`.
pub(crate) fn collect_view_paths_matching(
    root: &ViewNode,
    matches: impl Fn(&ViewKind) -> bool,
) -> HashSet<crate::view::NodePath> {
    fn walk(
        node: &ViewNode,
        matches: &impl Fn(&ViewKind) -> bool,
        paths: &mut HashSet<crate::view::NodePath>,
    ) {
        if matches(&node.kind) {
            paths.insert(node.identity.clone());
        }
        for child in &node.children {
            walk(child, matches, paths);
        }
    }
    let mut paths = HashSet::new();
    walk(root, &matches, &mut paths);
    paths
}

pub(crate) fn collect_cacheable_scene_paths(
    node: &ViewNode,
    virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
) -> HashSet<crate::view::NodePath> {
    const MAX_RETAINED_BRANCH_NODES: usize = 128;
    fn walk(
        node: &ViewNode,
        virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
        paths: &mut HashSet<crate::view::NodePath>,
        forced_static: bool,
    ) -> Option<usize> {
        if matches!(&node.kind, ViewKind::Image { source, .. } if source.starts_with("data:image/"))
        {
            // Animated data-URI images (GIF/APNG/WebP) must be repainted every
            // frame; a cached leaf would freeze frame one.
            return None;
        }
        if matches!(
            &node.kind,
            ViewKind::Feel { spec }
                if matches!(
                    spec,
                    crate::feel_modifiers::FeelModifier::TextStagger { .. }
                )
        ) {
            // `.text_stagger` reveals characters inside the wrapped text leaf
            // based on a time-varying context; caching that leaf would replay
            // the first frame and freeze the reveal.
            return None;
        }
        // REQ-386: an explicit `static { ... }` subtree opts in to retained
        // scene reuse even for kinds the heuristic otherwise excludes (e.g.
        // Card/CardStyled interactive chrome). GIF/active-motion stays live.
        let forced_static = forced_static || matches!(node.kind, ViewKind::Static);
        if node.children.is_empty() {
            let is_cacheable = forced_static
                || matches!(
                    node.kind,
                    ViewKind::Text(_)
                        | ViewKind::SelectableText(_)
                        | ViewKind::TextSized { .. }
                        | ViewKind::TextWeighted { .. }
                        | ViewKind::Title(_)
                        | ViewKind::Caption(_)
                        | ViewKind::ProgressBar { .. }
                        | ViewKind::Svg { .. }
                        | ViewKind::Image { .. }
                        | ViewKind::AssetImage { .. }
                );
            if is_cacheable {
                paths.insert(node.identity.clone());
                return Some(1);
            }
            return None;
        }

        // Interactive Card/CardStyled chrome depends on pointer/focus state;
        // only explicitly static surfaces (hover strength and elevation <= 0)
        // may replay a retained scene (#719).
        let is_static_card = matches!(
            &node.kind,
            ViewKind::CardStyled {
                hover_strength: Some(strength),
                hover_elevation: Some(elevation),
                ..
            } if *strength <= 0.0 && *elevation <= 0.0
        );
        let is_static_container = forced_static
            || is_static_card
            || matches!(
                node.kind,
                ViewKind::VStack
                | ViewKind::HStack
                | ViewKind::Stack { .. }
                | ViewKind::AlignedStack { .. }
                | ViewKind::Wrap { .. }
                | ViewKind::Grid { .. }
                | ViewKind::Center
                // Card/CardStyled are interactive chrome: their halo depends on
                // pointer/focus state, so they must not replay a retained scene.
                | ViewKind::Frame { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::RelativeWidth { .. }
                | ViewKind::Grow { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::ForEach
                | ViewKind::KeepAlive { .. }
                | ViewKind::AnimatedVisibility
                | ViewKind::Conditional { .. }
            );
        let children = if matches!(
            node.kind,
            ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
        ) {
            let range = virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..node.children.len().min(1));
            &node.children[range]
        } else {
            &node.children
        };
        let mut subtree_size = 1usize;
        let mut cacheable = is_static_container;
        for child in children {
            match walk(child, virtual_ranges, paths, forced_static) {
                Some(child_size) => {
                    subtree_size = subtree_size.saturating_add(child_size);
                    cacheable &= subtree_size <= MAX_RETAINED_BRANCH_NODES;
                }
                None => cacheable = false,
            }
        }
        if cacheable && !children.is_empty() {
            paths.insert(node.identity.clone());
            Some(subtree_size)
        } else {
            None
        }
    }

    let mut paths = HashSet::new();
    let _ = walk(node, virtual_ranges, &mut paths, false);
    paths
}
