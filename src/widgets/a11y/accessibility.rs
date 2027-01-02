use super::*;
use std::collections::HashMap;

#[path = "a11y_kind_state.rs"]
mod a11y_kind_state;
#[path = "a11y_nodes.rs"]
mod a11y_nodes;

impl WidgetRenderer {
    pub(crate) fn is_accessibility_enabled(&self) -> bool {
        self.accessibility_enabled
    }

    pub(crate) fn set_accessibility_enabled(&mut self, enabled: bool) {
        if self.accessibility_enabled != enabled {
            self.accessibility_enabled = enabled;
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
            self.invalidate_paint_cache();
        }
    }

    /// Returns a view node's local logical-pixel rectangle from the most
    /// recent layout. Coordinates are relative to the node's parent.
    #[doc(hidden)]
    pub fn layout_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        let layout_node = *self.layout_nodes.get(&id)?;
        if self.layout_tree.is_display_none(layout_node) {
            return None;
        }
        let bounds = self.layout_tree.layout(layout_node).ok()?;
        Some([
            bounds.location.x,
            bounds.location.y,
            bounds.size.width,
            bounds.size.height,
        ])
    }

    /// Origin used when painting the root layout into the logical viewport.
    #[doc(hidden)]
    pub(crate) fn layout_origin(&self) -> Option<[f32; 2]> {
        let shell = self.layout_tree.layout(self.layout_shell?).ok()?;
        Some([shell.location.x, shell.location.y + 28.0])
    }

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

    /// Clip diagnostics for every node recorded while accessibility capture
    /// was enabled: `(node, layout bounds, visible bounds after clips)`.
    #[doc(hidden)]
    pub fn accessibility_clip_diagnostics(&self) -> Vec<(ViewId, [f32; 4], [f32; 4])> {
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

    /// Axis-aligned painted bounds after presentation transforms, recorded
    /// while accessibility capture was enabled.
    #[doc(hidden)]
    pub fn measured_visual_bounds(&self) -> Vec<(ViewId, [f32; 4])> {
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

    /// Painted bounds and accessibility labels recorded while accessibility
    /// capture was enabled.
    #[doc(hidden)]
    pub fn measured_paint_nodes(&self) -> Vec<(ViewId, [f32; 4], String)> {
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

    pub(crate) fn accessibility_tree_update(
        &mut self,
        tree: &ViewTree,
        window_title: &str,
        canvas_items: &HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
    ) -> accesskit::TreeUpdate {
        self.accessibility_tree_update_with_state(tree, window_title, canvas_items, None)
    }

    pub(crate) fn accessibility_tree_update_with_state(
        &mut self,
        tree: &ViewTree,
        window_title: &str,
        canvas_items: &HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
        view_state: Option<&ViewStateStore>,
    ) -> accesskit::TreeUpdate {
        let bounds = self
            .inspector_nodes
            .iter()
            .map(|node| (node.id, node))
            .collect::<HashMap<_, _>>();
        let mut root = accesskit::Node::new(accesskit::Role::Window);
        root.set_label(window_title.to_owned());
        root.set_children(vec![stable_accesskit_id(&tree.root.identity)]);
        let mut nodes = vec![(accesskit::NodeId(0), root)];
        self.canvas_item_a11y_targets.clear();
        let mut walk_ctx = a11y_nodes::A11yWalkCtx {
            view_state,
            scale: self.scale_factor,
            zoom_lod_scale: self.zoom_lod_scale,
            open_select: self.open_select.as_ref(),
            overlay_scope: self.overlay_dismiss_bounds.last().map(|b| &b.identity),
            bounds: &bounds,
            canvas_items,
            canvas_slots: &self.canvas_bounds,
            canvas_transforms: &self.canvas_paint_transforms,
            canvas_item_targets: &mut self.canvas_item_a11y_targets,
            output: &mut nodes,
        };
        a11y_nodes::append_accessibility_nodes(&tree.root, None, &mut walk_ctx);
        let focused_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref());
        let focus = self
            .focused_canvas_item
            .as_ref()
            .and_then(|(canvas_id, idx)| {
                self.canvas_item_a11y_targets
                    .iter()
                    .find(|(_, target)| target.0 == *canvas_id && target.1 == *idx)
                    .map(|(node_id, _)| *node_id)
            })
            .unwrap_or_else(|| {
                focused_identity
                    .and_then(|identity| {
                        self.focus_order
                            .iter()
                            .find(|target| &target.identity == identity)
                    })
                    .map_or(accesskit::NodeId(0), |target| {
                        stable_accesskit_id(&target.identity)
                    })
            });
        let mut stable_to_view = HashMap::new();
        collect_stable_id_map(&tree.root, &mut stable_to_view);
        for (ak_id, ak_node) in &nodes {
            if ak_id.0 == 0 || (ak_id.0 & (1_u64 << 63)) != 0 {
                continue;
            }
            let Some(live) = ak_node.live() else {
                continue;
            };
            let Some(&view_id) = stable_to_view.get(ak_id) else {
                continue;
            };
            let policy = match live {
                accesskit::Live::Off => crate::a11y_bridge::LivePolicy::Off,
                accesskit::Live::Polite => crate::a11y_bridge::LivePolicy::Polite,
                accesskit::Live::Assertive => crate::a11y_bridge::LivePolicy::Assertive,
            };
            let fallback_value = tree
                .node(view_id)
                .and_then(a11y_nodes::announcement_value)
                .unwrap_or_default();
            let label = ak_node.label().unwrap_or("");
            let value = match ak_node.value() {
                Some(value) => value,
                None if label.is_empty() || fallback_value != label => fallback_value.as_str(),
                None => "",
            };
            let current =
                crate::a11y_bridge::A11yNode::new(format!("{:?}", ak_node.role()), label, value);
            let decision = crate::a11y_bridge::announce(
                &current,
                policy,
                self.a11y_last_announced.get(&view_id),
            );
            if decision.is_delivered() {
                self.a11y_last_announced
                    .insert(view_id, decision.node().clone());
                let cap = crate::a11y_bridge::DEFAULT_ANNOUNCEMENT_QUEUE_CAP;
                if self.a11y_announcements.len() >= cap {
                    let drop_count = self.a11y_announcements.len() + 1 - cap;
                    self.a11y_announcements.drain(..drop_count);
                }
                self.a11y_announcements.push((view_id, decision));
            }
        }
        self.a11y_last_announced.retain(|view_id, _| {
            stable_to_view.iter().any(|(node_id, mapped)| {
                mapped == view_id && nodes.iter().any(|(id, _)| id == node_id)
            })
        });
        accesskit::TreeUpdate {
            nodes,
            tree: Some(accesskit::TreeInfo::new(accesskit::NodeId(0))),
            tree_id: accesskit::TreeId::ROOT,
            focus,
        }
    }

    /// Drains live-region announcements emitted since the previous call.
    pub fn take_a11y_announcements(&mut self) -> Vec<(ViewId, crate::a11y_bridge::Announcement)> {
        std::mem::take(&mut self.a11y_announcements)
    }

    /// Clears pending live-region announcements and deduplication bookkeeping.
    pub(crate) fn clear_a11y_announcements(&mut self) {
        self.a11y_announcements.clear();
        self.a11y_last_announced.clear();
    }

    /// Whether `id` was registered in the latest frame's Tab focus order.
    pub fn is_focusable(&self, id: ViewId) -> bool {
        self.focus_order.iter().any(|target| target.id == id)
    }
}

/// Computes a stable semantic NodeId from a node's logical NodePath.
/// Reserves bit 63 for synthetic child IDs (canvas items, palette rows, reveal buttons).
fn collect_stable_id_map(
    node: &crate::view::ViewNode,
    map: &mut HashMap<accesskit::NodeId, ViewId>,
) {
    map.insert(stable_accesskit_id(&node.identity), node.id);
    for child in &node.children {
        collect_stable_id_map(child, map);
    }
}

pub(crate) fn stable_accesskit_id(identity: &crate::view::NodePath) -> accesskit::NodeId {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    identity.hash(&mut hasher);
    let raw = hasher.finish() & !(1_u64 << 63);
    accesskit::NodeId(raw.max(1))
}

pub(crate) fn password_reveal_accesskit_id(id: ViewId) -> accesskit::NodeId {
    // Reserve the high-bit namespace for synthetic controls so they cannot
    // collide with ViewIds emitted by the declarative tree.
    accesskit::NodeId((1_u64 << 63) | id.0.saturating_add(1))
}

/// Stable auxiliary node IDs for canvas content items, offset past the
/// password-reveal range so they never collide with real view nodes.
pub(super) fn canvas_item_accesskit_id(view_id: ViewId, item_index: usize) -> accesskit::NodeId {
    let canvas_slot = (view_id.0.saturating_add(1)) & 0x3FFF_FFFF;
    let item_slot = (item_index as u64) & 0xFFFF_FFFF;
    accesskit::NodeId(0x8000_0000_0000_0000 | (canvas_slot << 32) | item_slot)
}

/// Stable auxiliary node ID for a `CommandPalette` query input.
pub(crate) fn palette_query_accesskit_id(view_id: ViewId) -> accesskit::NodeId {
    let slot = (view_id.0.saturating_add(1)) & 0x3FFF_FFFF;
    accesskit::NodeId(0xC000_0000_0000_0000 | (slot << 32))
}

/// Stable auxiliary node ID for an option row inside an open `Select` popup.
pub(crate) fn select_option_accesskit_id(
    view_id: ViewId,
    option_index: usize,
) -> accesskit::NodeId {
    let slot = (view_id.0.saturating_add(1)) & 0x3FFF_FFFF;
    let item_slot = (option_index.saturating_add(1) as u64) & 0xFFFF_FFFF;
    accesskit::NodeId(0xA000_0000_0000_0000 | (slot << 32) | item_slot)
}

/// Stable auxiliary node ID for a visible `CommandPalette` row.
pub(crate) fn palette_command_accesskit_id(view_id: ViewId, row_index: usize) -> accesskit::NodeId {
    let slot = (view_id.0.saturating_add(1)) & 0x3FFF_FFFF;
    let item_slot = (row_index.saturating_add(1) as u64) & 0xFFFF_FFFF;
    accesskit::NodeId(0xC000_0000_0000_0000 | (slot << 32) | item_slot)
}

/// Synthetic accessibility nodes that map back to a declarative view and a
/// child index inside that view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyntheticAccessibilityTarget {
    SelectOption {
        view_id: ViewId,
        option_index: usize,
    },
    PaletteQuery {
        view_id: ViewId,
    },
    PaletteCommand {
        view_id: ViewId,
        row_index: usize,
    },
}

/// Decodes the synthetic NodeId namespaces emitted for select options and
/// command-palette query/rows. Canvas items and password-reveal buttons keep
/// their own handling paths.
pub(crate) fn decode_synthetic_accessibility_target(
    node_id: accesskit::NodeId,
) -> Option<SyntheticAccessibilityTarget> {
    let tag = node_id.0 & 0xF000_0000_0000_0000;
    // The 0xA select-option tag shares bit 61 with the 30-bit slot, so its
    // slot payload only carries 29 bits (view ids up to 2^29).
    let slot_mask = if tag == 0xA000_0000_0000_0000 {
        0x1FFF_FFFF
    } else {
        0x3FFF_FFFF
    };
    let slot = ((node_id.0 >> 32) & slot_mask) as usize;
    let slot = slot.checked_sub(1)?;
    let view_id = ViewId(slot as u64);
    let item = (node_id.0 & 0xFFFF_FFFF) as usize;
    match tag {
        0xA000_0000_0000_0000 if item >= 1 => Some(SyntheticAccessibilityTarget::SelectOption {
            view_id,
            option_index: item - 1,
        }),
        0xC000_0000_0000_0000 if item == 0 => {
            Some(SyntheticAccessibilityTarget::PaletteQuery { view_id })
        }
        0xC000_0000_0000_0000 => Some(SyntheticAccessibilityTarget::PaletteCommand {
            view_id,
            row_index: item - 1,
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/accessibility_a11y_label_fallback_tests.rs"]
mod a11y_label_fallback_tests;

#[cfg(test)]
#[path = "tests/accessibility_a11y_bridge_wiring_tests.rs"]
mod a11y_bridge_wiring_tests;

#[cfg(test)]
#[path = "tests/accessibility_synthetic_accessibility_id_tests.rs"]
mod synthetic_accessibility_id_tests;

#[cfg(test)]
#[path = "tests/accessibility_tests.rs"]
mod slider_like_widget_a11y_tests;
