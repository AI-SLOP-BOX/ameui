//! Visual geometry and layout summaries for the built-in inspector.

use super::*;

#[cfg(feature = "accessibility")]
fn context_menu_accessibility_id(
    wrapper: ViewId,
    path: &[usize],
    used: &mut HashSet<accesskit::NodeId>,
) -> accesskit::NodeId {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wrapper.hash(&mut hasher);
    path.hash(&mut hasher);
    let mut candidate = accesskit::NodeId((1_u64 << 62) | (hasher.finish() & ((1_u64 << 62) - 1)));
    while !used.insert(candidate) {
        candidate.0 = (candidate.0 + 1) | (1_u64 << 62);
    }
    candidate
}

#[allow(clippy::too_many_arguments)]
#[cfg(feature = "accessibility")]
fn append_context_menu_accessibility_items(
    items: &[crate::view::ContextMenuItem],
    parent_path: &[usize],
    wrapper_id: ViewId,
    open: &OpenContextMenu,
    scale: f32,
    font_size: f32,
    used_ids: &mut HashSet<accesskit::NodeId>,
    targets: &mut HashMap<accesskit::NodeId, ContextMenuAccessibilityTarget>,
    focused: &mut Option<accesskit::NodeId>,
    output: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) -> Vec<accesskit::NodeId> {
    use accesskit::{Action, Node, Rect, Role};

    let mut child_ids = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.is_separator {
            continue;
        }
        let mut path = parent_path.to_vec();
        path.push(index);
        let id = context_menu_accessibility_id(wrapper_id, &path, used_ids);
        let expanded = !item.children.is_empty() && open.submenu_path.starts_with(&path);
        let descendants = if expanded {
            append_context_menu_accessibility_items(
                &item.children,
                &path,
                wrapper_id,
                open,
                scale,
                font_size,
                used_ids,
                targets,
                focused,
                output,
            )
        } else {
            Vec::new()
        };
        let mut node = Node::new(Role::MenuItem);
        node.set_label(item.label.clone());
        if item.disabled {
            node.set_disabled();
        }
        if !item.children.is_empty() {
            node.set_expanded(expanded);
            node.add_action(if expanded {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
        if !item.disabled {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        node.set_children(descendants);
        if let Some(panel) = open.panels.iter().find(|panel| panel.path == parent_path)
            && let Some(visible_index) = (index >= panel.start_index
                && index < panel.start_index + panel.visible_rows)
                .then_some(index - panel.start_index)
        {
            let row_height = crate::widgets::menu_item_row_height(font_size);
            let x = (panel.x + 5.0) * scale;
            let y = (panel.y + 6.0 + visible_index as f32 * row_height) * scale;
            let width = (panel.width - 10.0) * scale;
            let height = (row_height - 2.0) * scale;
            node.set_bounds(Rect {
                x0: f64::from(x),
                y0: f64::from(y),
                x1: f64::from(x + width),
                y1: f64::from(y + height),
            });
        }
        if open.submenu_path == *parent_path && open.selected == index {
            *focused = Some(id);
        }
        targets.insert(id, ContextMenuAccessibilityTarget { wrapper_id, path });
        output.push((id, node));
        child_ids.push(id);
    }
    child_ids
}

#[path = "inspector/geometry.rs"]
mod geometry;
#[path = "inspector/metrics.rs"]
mod metrics;
#[path = "inspector/overlay.rs"]
mod overlay;
pub(super) use geometry::*;

impl WidgetRenderer {
    pub(crate) fn set_repaint_flash_enabled(&mut self, enabled: bool) {
        self.repaint_flash_enabled = enabled;
        if !enabled {
            self.repaint_flash_regions.clear();
        }
    }

    pub(crate) fn draw_repaint_flash_overlay(&mut self, scene: &mut Scene) {
        if !self.repaint_flash_enabled {
            return;
        }
        let now = Instant::now();
        self.repaint_flash_regions
            .retain(|region| now.duration_since(region.started).as_millis() < 240);
        for region in &self.repaint_flash_regions {
            let age = now.duration_since(region.started).as_secs_f32();
            let alpha = ((1.0 - age / 0.24).clamp(0.0, 1.0) * 105.0) as u8;
            let [x, y, width, height] = region.bounds;
            let rect = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + width),
                f64::from(y + height),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(255, 91, 102, alpha),
                None,
                &rect,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                Color::from_rgba8(255, 135, 113, alpha.saturating_add(70)),
                None,
                &rect,
            );
        }
    }

    pub(crate) fn set_accessibility_enabled(&mut self, enabled: bool) {
        if self.accessibility_enabled != enabled {
            self.accessibility_enabled = enabled;
            self.inspector_nodes.clear();
            self.invalidate_paint_cache();
        }
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn accessibility_node_center(&self, id: ViewId) -> Option<(f64, f64)> {
        self.inspector_nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| {
                let (x, y, width, height) = if node.is_clipped {
                    (node.clip_x, node.clip_y, node.clip_width, node.clip_height)
                } else {
                    (node.x, node.y, node.width, node.height)
                };
                (f64::from(x + width / 2.0), f64::from(y + height / 2.0))
            })
    }

    #[cfg(feature = "testing")]
    pub(crate) fn accessibility_clip_diagnostics(&self) -> Vec<(ViewId, [f32; 4], [f32; 4])> {
        self.inspector_nodes
            .iter()
            .filter(|node| node.is_clipped)
            .map(|node| {
                (
                    node.id,
                    [node.x, node.y, node.width, node.height],
                    [node.clip_x, node.clip_y, node.clip_width, node.clip_height],
                )
            })
            .collect()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn measured_paint_nodes(&self) -> Vec<(ViewId, [f32; 4], String)> {
        self.inspector_nodes
            .iter()
            .map(|node| {
                (
                    node.id,
                    [node.x, node.y, node.width, node.height],
                    node.label.clone(),
                )
            })
            .collect()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn measured_visual_bounds(&self) -> Vec<(ViewId, [f32; 4])> {
        self.inspector_nodes
            .iter()
            .map(|node| {
                (
                    node.id,
                    [
                        node.paint_x,
                        node.paint_y,
                        node.paint_width,
                        node.paint_height,
                    ],
                )
            })
            .collect()
    }

    pub(crate) fn cache_metrics(&self) -> crate::app::CacheMetrics {
        let (raster_entries, raster_bytes) = self.image_decoder.cache_stats();
        let (svg_entries, svg_bytes) = self.svg_rasterizer.cache_stats();
        crate::app::CacheMetrics {
            text_bytes: self
                .text_measurement_cache_bytes
                .saturating_add(self.text_image_cache_bytes),
            image_bytes: raster_bytes.saturating_add(svg_bytes),
            asset_bytes: self.asset_image_bytes,
            entries: self
                .text_measurements
                .len()
                .saturating_add(self.text_images.len())
                .saturating_add(raster_entries)
                .saturating_add(svg_entries)
                .saturating_add(self.asset_images.len()),
            scene_entries: self.node_scene_cache.len(),
            text_buffers: self.text_buffers.len(),
        }
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn accessibility_tree_update(
        &mut self,
        tree: &ViewTree,
        window_title: &str,
    ) -> accesskit::TreeUpdate {
        let bounds = self
            .inspector_nodes
            .iter()
            .map(|node| (node.id, node))
            .collect::<HashMap<_, _>>();
        let mut root = accesskit::Node::new(accesskit::Role::Window);
        root.set_label(window_title.to_owned());
        let mut root_children = if accessibility_subtree_excluded(&tree.root) {
            Vec::new()
        } else {
            vec![accesskit_id(tree.root.id)]
        };
        let mut nodes = vec![(accesskit::NodeId(0), root)];
        let focused_text_selection = self.focused_field().map(|field| {
            let editor = field.editor.get();
            (field.id, editor.anchor, editor.cursor)
        });
        append_accessibility_nodes(
            &tree.root,
            self.scale_factor,
            &bounds,
            focused_text_selection,
            &mut nodes,
        );
        self.accessibility_context_menu_targets.clear();
        self.accessibility_context_menu_focus = None;
        if let Some(open) = self.open_context_menu.clone()
            && let Some(menu) = self
                .context_menu_bounds
                .iter()
                .find(|menu| menu.identity == open.identity)
            && let Some(root_panel) = open.panels.iter().find(|panel| panel.path.is_empty())
        {
            use accesskit::{Node, Rect, Role};
            let mut used_ids = nodes.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
            let menu_id = context_menu_accessibility_id(menu.id, &[usize::MAX], &mut used_ids);
            let items = append_context_menu_accessibility_items(
                &menu.items,
                &[],
                menu.id,
                &open,
                self.scale_factor,
                self.theme.typography.body_size as f32,
                &mut used_ids,
                &mut self.accessibility_context_menu_targets,
                &mut self.accessibility_context_menu_focus,
                &mut nodes,
            );
            let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                self.scale_factor
            } else {
                1.0
            };
            let mut menu_node = Node::new(Role::Menu);
            menu_node.set_label("Context menu");
            menu_node.set_children(items);
            menu_node.set_bounds(Rect {
                x0: f64::from(root_panel.x * scale),
                y0: f64::from(root_panel.y * scale),
                x1: f64::from((root_panel.x + root_panel.width) * scale),
                y1: f64::from((root_panel.y + root_panel.height) * scale),
            });
            nodes.push((menu_id, menu_node));
            root_children.push(menu_id);
        }
        nodes[0].1.set_children(root_children);
        let focused_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref());
        let focus = self
            .accessibility_context_menu_focus
            .or_else(|| {
                focused_identity
                    .and_then(|identity| {
                        self.focus_order
                            .iter()
                            .find(|target| &target.identity == identity)
                    })
                    .map(|target| accesskit_id(target.id))
            })
            .unwrap_or(accesskit::NodeId(0));
        accesskit::TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(accesskit::NodeId(0))),
            focus,
        }
    }

    pub(crate) fn set_layout_inspector_enabled(&mut self, enabled: bool) {
        if self.inspector_enabled != enabled {
            self.inspector_enabled = enabled;
            self.inspector_nodes.clear();
            self.inspector_hovered = None;
            self.inspector_selected = None;
            self.inspector_compare_anchor = None;
            self.inspector_compare_button = None;
            self.inspector_panel = None;
            self.inspector_visible_rows.clear();
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn update_inspector_pointer(&mut self, x: f32, y: f32) -> bool {
        self.inspector_pointer = Some((x, y));
        self.refresh_inspector_hover()
    }

    pub(crate) fn clear_inspector_pointer(&mut self) -> bool {
        self.inspector_pointer = None;
        self.inspector_hovered.take().is_some()
    }

    pub(crate) fn select_inspector_at(&mut self, x: f32, y: f32) -> bool {
        if let Some(button) = self.inspector_compare_button
            && x >= button.x
            && y >= button.y
            && x < button.x + button.width
            && y < button.y + button.height
        {
            if let Some(selected) = self
                .inspector_selected
                .clone()
                .or_else(|| self.inspector_hovered.clone())
            {
                if self.inspector_compare_anchor.as_ref() == Some(&selected) {
                    self.inspector_compare_anchor = None;
                } else {
                    self.inspector_compare_anchor = Some(selected);
                }
                self.invalidate_paint_cache();
            }
            return true;
        }
        let Some(panel) = self.inspector_panel else {
            return false;
        };
        if x >= panel.x && y >= panel.y && x < panel.x + panel.width && y < panel.y + panel.height {
            if y >= panel.rows_y {
                let row = ((y - panel.rows_y) / panel.row_height) as usize;
                if let Some(identity) = self.inspector_visible_rows.get(row) {
                    self.inspector_selected = Some(identity.clone());
                    self.invalidate_paint_cache();
                }
            }
            return true;
        }

        // Clicking a rendered view pins it in the inspector. The inspector is
        // an opt-in developer mode, so consume hits on actual views instead of
        // also activating the application control underneath the pointer.
        let Some(identity) = self
            .inspector_node_at(x, y)
            .map(|node| node.identity.clone())
        else {
            return false;
        };
        if self.inspector_selected.as_ref() != Some(&identity) {
            self.inspector_selected = Some(identity);
            self.invalidate_paint_cache();
        }
        true
    }

    pub(crate) fn move_inspector_selection(&mut self, direction: i32) -> bool {
        if !self.inspector_enabled || self.inspector_nodes.is_empty() || direction == 0 {
            return false;
        }
        let current = self
            .inspector_selected
            .as_ref()
            .or(self.inspector_hovered.as_ref())
            .and_then(|identity| {
                self.inspector_nodes
                    .iter()
                    .position(|node| &node.identity == identity)
            });
        let next = match (current, direction.signum()) {
            (Some(index), 1) => index.saturating_add(1).min(self.inspector_nodes.len() - 1),
            (Some(index), -1) => index.saturating_sub(1),
            (None, 1) => 0,
            (None, -1) => self.inspector_nodes.len() - 1,
            _ => return false,
        };
        self.inspector_selected = Some(self.inspector_nodes[next].identity.clone());
        if let Some(panel) = self.inspector_panel {
            let visible_rows = panel.visible_rows.max(1);
            if next < self.inspector_scroll {
                self.inspector_scroll = next;
            } else if next >= self.inspector_scroll.saturating_add(visible_rows) {
                self.inspector_scroll = next + 1 - visible_rows;
            }
        }
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn clear_inspector_selection(&mut self) -> bool {
        if self.inspector_selected.take().is_none() {
            return false;
        }
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn scroll_inspector_at(&mut self, x: f32, y: f32, delta_y: f64) -> bool {
        let Some(panel) = self.inspector_panel else {
            return false;
        };
        if x < panel.x
            || y < panel.y
            || x >= panel.x + panel.width
            || y >= panel.y + panel.height
            || self.inspector_nodes.len() <= panel.visible_rows
        {
            return false;
        }
        let max_scroll = self
            .inspector_nodes
            .len()
            .saturating_sub(panel.visible_rows);
        let next = if delta_y < 0.0 {
            self.inspector_scroll.saturating_add(3).min(max_scroll)
        } else if delta_y > 0.0 {
            self.inspector_scroll.saturating_sub(3)
        } else {
            self.inspector_scroll
        };
        if next == self.inspector_scroll {
            return true;
        }
        self.inspector_scroll = next;
        self.invalidate_paint_cache();
        true
    }

    fn refresh_inspector_hover(&mut self) -> bool {
        if !self.inspector_enabled {
            return false;
        }
        let next = self.inspector_pointer.and_then(|(x, y)| {
            if let Some(panel) = self.inspector_panel
                && x >= panel.x
                && y >= panel.rows_y
                && x < panel.x + panel.width
                && y < panel.y + panel.height
            {
                let row = ((y - panel.rows_y) / panel.row_height) as usize;
                if let Some(identity) = self.inspector_visible_rows.get(row) {
                    return Some(identity.clone());
                }
            }
            self.inspector_node_at(x, y)
                .map(|node| node.identity.clone())
        });
        if next == self.inspector_hovered {
            false
        } else {
            self.inspector_hovered = next;
            true
        }
    }

    pub(super) fn inspector_node_at(&self, x: f32, y: f32) -> Option<&InspectorNodeBounds> {
        let mut best: Option<(&InspectorNodeBounds, f32)> = None;
        for node in &self.inspector_nodes {
            // Inspector picking follows what was actually painted. Layout
            // bounds remain the ordinary hit-test region, but transforms can
            // move visible pixels outside that region.
            let inside = x >= node.paint_x
                && y >= node.paint_y
                && x < node.paint_x + node.paint_width
                && y < node.paint_y + node.paint_height
                && node.clips.iter().all(|clip| {
                    x >= clip.x
                        && y >= clip.y
                        && x < clip.x + clip.width
                        && y < clip.y + clip.height
                });
            if inside {
                let area = node.paint_width * node.paint_height;
                if best.is_none_or(|(_, best_area)| area <= best_area) {
                    best = Some((node, area));
                }
            }
        }
        best.map(|(node, _)| node)
    }

    pub(super) fn inspector_motion_summary(
        &self,
        identity: &crate::view::NodePath,
        now: Instant,
    ) -> String {
        self.animation_progress(identity, now).map_or_else(
            || "motion · idle".to_owned(),
            |progress| {
                format!(
                    "motion · {} {:.0}%→{:.0}% / {}ms · {:?}",
                    progress.property,
                    progress.time_fraction * 100.0,
                    progress.eased_fraction * 100.0,
                    progress.duration_ms,
                    progress.easing,
                )
            },
        )
    }
}
