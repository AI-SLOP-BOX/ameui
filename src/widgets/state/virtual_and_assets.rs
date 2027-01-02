use super::*;

impl WidgetRenderer {
    pub fn invalidate_asset(&mut self, asset: &AssetKey) {
        let Some(tree) = self.last_painted_tree.as_ref() else {
            return;
        };
        let mut dirty_paths = HashSet::new();
        collect_matching_asset_paths(&tree.root, asset, &mut Vec::new(), &mut dirty_paths);
        if dirty_paths.is_empty() {
            return;
        }
        self.node_scene_cache
            .retain(|path, _| !dirty_paths.contains(path));
        self.scene_cache_valid = false;
        self.asset_only_invalidation = true;
    }

    /// Clear retained node scenes for asset leaves that are still painted as
    /// placeholders. `AssetImage` leaves are otherwise replayed from the node
    /// scene cache, so once the four-job decode pool fills up the skipped
    /// leaves never re-enter `paint_image_or_svg` to request their own job —
    /// even after earlier jobs drain and free a slot. Returns whether any
    /// scene was invalidated.
    pub(super) fn invalidate_pending_asset_scene_caches(
        &mut self,
        tree: &ViewTree,
        scale_factor: f32,
    ) -> bool {
        fn walk(
            node: &ViewNode,
            ancestors: &mut Vec<crate::view::NodePath>,
            scale: f32,
            renderer: &WidgetRenderer,
            dirty: &mut HashSet<crate::view::NodePath>,
        ) {
            ancestors.push(node.identity.clone());
            if let ViewKind::AssetImage {
                asset_id,
                revision,
                width,
                height,
                fit,
            } = &node.kind
            {
                let key = AssetRenderKey {
                    asset: AssetKey {
                        id: asset_id.clone(),
                        revision: *revision,
                    },
                    width: ((*width as f32 * scale).ceil() as u32).max(1),
                    height: ((*height as f32 * scale).ceil() as u32).max(1),
                    fit: *fit,
                };
                if !renderer.asset_images.contains_key(&key)
                    && !renderer.asset_decode_in_flight.contains(&key)
                    && !renderer.asset_decode_failures.contains(&key)
                {
                    // Include ancestors: a cached static branch replays the
                    // placeholder leaves without calling their paint arm.
                    dirty.extend(ancestors.iter().cloned());
                }
            }
            for child in &node.children {
                walk(child, ancestors, scale, renderer, dirty);
            }
            ancestors.pop();
        }
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let mut dirty = HashSet::new();
        walk(&tree.root, &mut Vec::new(), scale, self, &mut dirty);
        if dirty.is_empty() {
            return false;
        }
        self.node_scene_cache
            .retain(|path, _| !dirty.contains(path));
        true
    }

    pub(super) fn prepare_virtual_ranges(
        &mut self,
        root: &ViewNode,
        states: &mut ViewStateStore,
        viewport_width: f32,
    ) -> Result<bool, String> {
        fn collect(
            node: &ViewNode,
            states: &mut ViewStateStore,
            ranges: &mut HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            requested: &mut HashMap<String, std::ops::Range<usize>>,
            heights: &HashMap<(crate::view::NodePath, usize), f32>,
            heights_like_widths: &HashMap<(crate::view::NodePath, usize), f32>,
            viewport_width: f32,
            renderer: &WidgetRenderer,
        ) -> Result<(), String> {
            if let ViewKind::HorizontalVirtualList {
                width,
                item_width,
                overscan,
                total_count,
                start_index,
                source_id,
                variable_width,
                ..
            } = &node.kind
            {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let offset = motion.get().offset.max(0.0);
                let item_width = item_width.unwrap_or(128) as f32;
                let (global_start, global_end) = if *variable_width {
                    // Measured widths refine the extent; unmeasured rows use
                    // the declared default. Prefix-sum lookup localizes
                    // [offset, offset + width) to absolute row indices.
                    let width_at = |index: usize| -> f32 {
                        heights_like_widths
                            .get(&(node.identity.clone(), index))
                            .copied()
                            .unwrap_or(item_width)
                    };
                    let mut content_width = 0.0_f32;
                    for index in 0..*total_count {
                        content_width += width_at(index);
                    }
                    let max_offset = (content_width - *width as f32).max(0.0);
                    let offset = finite_scroll_offset(motion.get().offset, max_offset);
                    let viewport_right = offset + *width as f32;
                    let mut resolved_start = None;
                    let mut resolved_end = *total_count;
                    let mut prefix = 0.0_f32;
                    for index in 0..*total_count {
                        let item = width_at(index);
                        if resolved_start.is_none() && prefix + item > offset {
                            resolved_start = Some(index);
                        }
                        if resolved_start.is_some() && prefix >= viewport_right {
                            resolved_end = index;
                            break;
                        }
                        prefix += item;
                    }
                    let global_start =
                        resolved_start.unwrap_or_else(|| resolved_end.saturating_sub(1));
                    let global_start = global_start
                        .saturating_sub(*overscan as usize)
                        .min(*total_count);
                    let global_end = resolved_end
                        .saturating_add(*overscan as usize)
                        .min(*total_count);
                    (global_start, global_end)
                } else {
                    let item_width = item_width.max(1.0);
                    let first = (offset / item_width).floor().max(0.0) as usize;
                    let end = ((offset + *width as f32) / item_width).ceil().max(0.0) as usize;
                    let global_start = first.saturating_sub(*overscan as usize).min(*total_count);
                    let global_end = end
                        .saturating_add(*overscan as usize)
                        .min(*total_count)
                        .max(global_start);
                    (global_start, global_end)
                };
                if let Some(source_id) = source_id {
                    requested.insert(source_id.clone(), global_start..global_end);
                }
                let local_start = global_start
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                let local_end = global_end
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                let visible = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[visible] {
                    collect(
                        child,
                        states,
                        ranges,
                        requested,
                        heights,
                        heights_like_widths,
                        viewport_width,
                        renderer,
                    )?;
                }
                return Ok(());
            }
            if let ViewKind::VirtualList {
                height,
                row_height,
                overscan,
                total_count,
                start_index,
                source_id,
                grid,
                variable_height,
                ..
            } = &node.kind
            {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                // Grid virtualization wraps items into resolved columns, so the
                // scroll extent is rows-of-grid × estimated item height.
                let resolved_width = renderer
                    .layout_nodes
                    .get(&node.id)
                    .copied()
                    .and_then(|layout_node| renderer.layout_tree.layout(layout_node).ok())
                    .map(|bounds| bounds.size.width)
                    .filter(|width| width.is_finite() && *width > 0.0)
                    .unwrap_or_else(|| {
                        if viewport_width.is_finite() && viewport_width > 0.0 {
                            viewport_width
                        } else {
                            1200.0
                        }
                    });
                let columns = grid.as_ref().map_or(1, |spec| {
                    crate::layout::AdaptiveGridMetrics::resolve(
                        resolved_width,
                        spec.min_item_width,
                        spec.max_item_width,
                        spec.max_columns,
                        spec.spacing,
                        (*total_count).max(1),
                    )
                    .map_or(1, |metrics| metrics.columns)
                });
                let rows = (*total_count).div_ceil(columns.max(1));
                let spacing = grid.as_ref().map_or(0.0, |spec| spec.spacing as f32);
                let content_height = if rows == 0 {
                    0.0
                } else {
                    rows as f32 * *row_height as f32 + (rows - 1) as f32 * spacing
                };
                let max_offset = (content_height - *height as f32).max(0.0);
                let offset = finite_scroll_offset(motion.get().offset, max_offset);
                let row_height = (*row_height as f32).max(1.0);
                let (global_start, global_end) = if *variable_height && grid.is_none() {
                    // Variable-height rows: measured heights refine the extent,
                    // unmeasured rows use the declared estimate.
                    let height_at = |index: usize| -> f32 {
                        heights
                            .get(&(node.identity.clone(), index))
                            .copied()
                            .unwrap_or(row_height)
                    };
                    let mut content_height = 0.0_f32;
                    for index in 0..*total_count {
                        content_height += height_at(index);
                    }
                    let max_offset = (content_height - *height as f32).max(0.0);
                    let offset = finite_scroll_offset(motion.get().offset, max_offset);
                    let viewport_bottom = offset + *height as f32;
                    let mut global_start = None;
                    let mut global_end = *total_count;
                    let mut prefix = 0.0_f32;
                    for index in 0..*total_count {
                        let row_height_at = height_at(index);
                        if global_start.is_none() && prefix + row_height_at > offset {
                            global_start = Some(index);
                        }
                        if global_start.is_some() && prefix >= viewport_bottom {
                            global_end = index;
                            break;
                        }
                        prefix += row_height_at;
                    }
                    let global_start = global_start
                        .unwrap_or_else(|| global_end.saturating_sub(1))
                        .min(*total_count);
                    let global_end = global_end.max(global_start + 1).min(*total_count);
                    (
                        global_start.saturating_sub(*overscan as usize),
                        global_end
                            .saturating_add(*overscan as usize)
                            .min(*total_count),
                    )
                } else if grid.is_some() {
                    // One scroll row holds `columns` items: convert grid rows
                    // to item indices before slicing the window. Row stride
                    // includes the inter-row gap, and overscan is in rows.
                    let columns = columns.max(1);
                    let stride = (row_height + spacing).max(1.0);
                    let first_row = (offset / stride).floor() as usize;
                    let end_row = ((offset + *height as f32) / stride).ceil() as usize;
                    let first_item = first_row.saturating_mul(columns);
                    let end_item = end_row
                        .saturating_mul(columns)
                        .max(first_item.saturating_add(1));
                    let overscan_items = (*overscan as usize).saturating_mul(columns);
                    let global_start = first_item.saturating_sub(overscan_items).min(*total_count);
                    let global_end = end_item
                        .saturating_add(overscan_items)
                        .min(*total_count)
                        .max(global_start);
                    (global_start, global_end)
                } else {
                    let first = (offset / row_height).floor() as usize;
                    let end = ((offset + *height as f32) / row_height).ceil() as usize;
                    let global_start = first.saturating_sub(*overscan as usize).min(*total_count);
                    let global_end = end
                        .saturating_add(*overscan as usize)
                        .min(*total_count)
                        .max(global_start);
                    (global_start, global_end)
                };
                if let Some(source_id) = source_id {
                    requested.insert(source_id.clone(), global_start..global_end);
                }
                let local_start = global_start
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                let local_end = global_end
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                let visible = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[visible] {
                    collect(
                        child,
                        states,
                        ranges,
                        requested,
                        heights,
                        heights_like_widths,
                        viewport_width,
                        renderer,
                    )?;
                }
                return Ok(());
            }
            for child in &node.children {
                collect(
                    child,
                    states,
                    ranges,
                    requested,
                    heights,
                    heights_like_widths,
                    viewport_width,
                    renderer,
                )?;
            }
            Ok(())
        }

        let mut measure_signatures: Vec<(
            crate::view::NodePath,
            Vec<(crate::view::NodePath, u64)>,
        )> = Vec::new();
        fn collect_signatures(
            node: &ViewNode,
            out: &mut Vec<(crate::view::NodePath, Vec<(crate::view::NodePath, u64)>)>,
        ) {
            use std::hash::{Hash, Hasher};
            if matches!(
                node.kind,
                ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }
            ) {
                let mut children = Vec::with_capacity(node.children.len());
                for child in &node.children {
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    if let Ok(bytes) = serde_json::to_vec(&child.kind) {
                        bytes.hash(&mut hasher);
                    }
                    children.push((child.identity.clone(), hasher.finish()));
                }
                out.push((node.identity.clone(), children));
            }
            for child in &node.children {
                collect_signatures(child, out);
            }
        }
        collect_signatures(root, &mut measure_signatures);
        let active_lists: HashSet<crate::view::NodePath> = measure_signatures
            .iter()
            .map(|(identity, _)| identity.clone())
            .collect();
        for (identity, children) in measure_signatures {
            let signatures = self
                .virtual_measure_signatures
                .entry(identity.clone())
                .or_default();
            let mut changed = false;
            for (child_identity, signature) in children {
                if let Some(previous) = signatures.insert(child_identity, signature)
                    && previous != signature
                {
                    changed = true;
                }
            }
            if changed {
                self.virtual_row_heights
                    .retain(|(path, _), _| path != &identity);
                self.virtual_item_widths
                    .retain(|(path, _), _| path != &identity);
            }
        }
        self.virtual_measure_signatures
            .retain(|identity, _| active_lists.contains(identity));

        let mut ranges = HashMap::new();
        let mut requested = HashMap::new();
        collect(
            root,
            states,
            &mut ranges,
            &mut requested,
            &self.virtual_row_heights,
            &self.virtual_item_widths,
            viewport_width,
            self,
        )?;
        let changed = ranges != self.last_virtual_ranges;
        if changed {
            let previous = self.last_virtual_ranges.clone();
            self.cancel_scrolled_out_thumbnails(&previous, &ranges);
        }
        self.virtual_ranges = ranges.clone();
        self.last_virtual_ranges = ranges;
        self.requested_virtual_ranges = requested;
        Ok(changed)
    }

    /// Recomputes the ranges needed for the current scroll offsets. The app
    /// runtime consumes these before producing the next tree snapshot.
    pub fn requested_virtual_list_ranges(
        &mut self,
        states: &mut ViewStateStore,
    ) -> Result<HashMap<String, std::ops::Range<usize>>, String> {
        if let Some(tree) = self.last_painted_tree.clone() {
            let viewport_width = self
                .last_painted_viewport
                .map_or(1200.0, |viewport| viewport.width as f32);
            self.prepare_virtual_ranges(&tree.root, states, viewport_width)?;
        }
        Ok(self.requested_virtual_ranges.clone())
    }

    pub fn take_asset_requests(&mut self) -> Vec<AssetKey> {
        std::mem::take(&mut self.pending_asset_requests)
    }

    /// Reports whether a referenced asset is waiting for its host, decoding,
    /// ready for painting, or failed to decode.
    pub fn asset_render_status(&self, asset: &AssetKey) -> AssetRenderStatus {
        if self.asset_images.keys().any(|key| &key.asset == asset) {
            AssetRenderStatus::Ready
        } else if self
            .asset_decode_failures
            .iter()
            .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Failed
        } else if self
            .asset_decode_in_flight
            .iter()
            .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Loading
        } else {
            AssetRenderStatus::Requested
        }
    }

    pub(super) fn cache_asset_image(&mut self, key: AssetRenderKey, image: ImageData) {
        const MAX_ASSET_CACHE_BYTES: usize = 64 * 1024 * 1024;
        const MAX_ASSET_CACHE_ENTRIES: usize = 24;
        let bytes = (key.width as usize)
            .saturating_mul(key.height as usize)
            .saturating_mul(4);
        if bytes > MAX_ASSET_CACHE_BYTES {
            return;
        }
        if self.asset_images.contains_key(&key) {
            self.asset_image_order.retain(|existing| existing != &key);
            self.asset_image_order.push_back(key);
            return;
        }
        while self.asset_images.len() >= MAX_ASSET_CACHE_ENTRIES
            || self.asset_image_bytes.saturating_add(bytes) > MAX_ASSET_CACHE_BYTES
        {
            let Some(oldest) = self.asset_image_order.pop_front() else {
                break;
            };
            if self.asset_images.remove(&oldest).is_some() {
                self.asset_image_bytes = self
                    .asset_image_bytes
                    .saturating_sub(oldest.width as usize * oldest.height as usize * 4);
            }
        }
        self.asset_image_bytes = self.asset_image_bytes.saturating_add(bytes);
        self.asset_image_order.push_back(key.clone());
        self.asset_images.insert(key, image);
    }
}

pub(crate) fn paint_asset_placeholder(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.secondary_button,
        None,
        &rect,
    );
}

pub(crate) fn paint_asset_error(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.destructive_button,
        None,
        &rect,
    );
}

pub(crate) fn decode_asset_data(
    asset: &AssetData,
    width: u32,
    height: u32,
    fit: crate::view::ImageFit,
) -> Result<ImageData, String> {
    if asset.mime == AssetMime::Svg {
        let source = std::str::from_utf8(&asset.bytes).map_err(|error| error.to_string())?;
        return SvgRasterizer::default().rasterize(source, width, height, fit);
    }
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&asset.bytes);
    let uri = format!("data:{};base64,{encoded}", asset.mime.as_str());
    ImageDecoder::default().decode(&uri, width, height, fit)
}

pub(crate) fn collect_matching_asset_paths(
    node: &ViewNode,
    target: &AssetKey,
    ancestors: &mut Vec<crate::view::NodePath>,
    dirty: &mut HashSet<crate::view::NodePath>,
) {
    ancestors.push(node.identity.clone());
    if matches!(&node.kind, ViewKind::AssetImage { asset_id, revision, .. } if asset_id == &target.id && *revision == target.revision)
    {
        dirty.extend(ancestors.iter().cloned());
    }
    for child in &node.children {
        collect_matching_asset_paths(child, target, ancestors, dirty);
    }
    ancestors.pop();
}
