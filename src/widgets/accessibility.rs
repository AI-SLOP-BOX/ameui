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

pub(super) fn password_reveal_accesskit_id(id: ViewId) -> accesskit::NodeId {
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
mod a11y_label_fallback_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn custom_content_and_icon_buttons_derive_accessible_labels() {
        let tree = View::VStack(vec![
            View::Button(
                crate::view::ButtonView::new("").content(View::Text("Open file".to_owned())),
            ),
            View::Button(
                crate::view::ButtonView::new("")
                    .icon("trash")
                    .tooltip("Delete item"),
            ),
            View::Button(crate::view::ButtonView::new("").icon("settings")),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Test", &HashMap::new());
        let labels: Vec<Option<String>> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Button)
            .map(|(_, n)| n.label().map(str::to_owned))
            .collect();
        assert_eq!(
            labels,
            vec![
                Some("Open file".to_owned()),
                Some("Delete item".to_owned()),
                Some("settings".to_owned()),
            ]
        );
    }

    #[test]
    fn hit_area_a11y_label_overrides_interactive_button_name_without_wrapper_label() {
        let direct = View::accessible_hit_area(
            View::Text("⌂".to_owned()),
            crate::view::AccessibilityRole::Button,
            "ホーム",
            "go_home",
        )
        .with_accessibility_name("Home")
        .build()
        .expect("direct tree builds")
        .tree;

        let chained = View::accessible_hit_area(
            View::Text("⌂".to_owned()),
            crate::view::AccessibilityRole::Button,
            "ホーム",
            "go_home",
        )
        .with_accessibility_description("Go home")
        .with_accessibility_name("Home")
        .build()
        .expect("chained tree builds")
        .tree;

        for tree in [&direct, &chained] {
            let mut renderer = WidgetRenderer::new();
            let update = renderer.accessibility_tree_update(tree, "Probe", &HashMap::new());
            let buttons: Vec<Option<String>> = update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::Button)
                .map(|(_, n)| n.label().map(str::to_owned))
                .collect();
            assert_eq!(buttons, vec![Some("Home".to_owned())]);

            let containers_named_home = update
                .nodes
                .iter()
                .filter(|(_, n)| {
                    n.role() == accesskit::Role::GenericContainer && n.label() == Some("Home")
                })
                .count();
            assert_eq!(
                containers_named_home, 0,
                ".a11y_label must not attach Home to a non-interactive wrapper"
            );
        }
    }
}

#[cfg(test)]
mod a11y_bridge_wiring_tests {
    use super::*;
    use crate::view::{AccessibilityLive, AccessibilityProperties, AccessibilityRole, View};

    #[test]
    fn live_region_tree_updates_dedupe_via_a11y_bridge() {
        let mut renderer = WidgetRenderer::new();
        let make_tree = |status: &str, live: AccessibilityLive| {
            let mut tree = View::Text(status.to_owned()).build().expect("tree").tree;
            tree.root.accessibility = Some(AccessibilityProperties {
                role: Some(AccessibilityRole::Status),
                live: Some(live),
                ..Default::default()
            });
            tree
        };
        let tree1 = make_tree("Saved", AccessibilityLive::Polite);
        let _ = renderer.accessibility_tree_update(&tree1, "App", &HashMap::new());
        let first = renderer.take_a11y_announcements();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1.node().name, "Saved");

        // Rebuilding with identical text suppresses duplicate announcements.
        let _ = renderer.accessibility_tree_update(&tree1, "App", &HashMap::new());
        assert!(renderer.take_a11y_announcements().is_empty());

        // Changing the live status emits a new announcement.
        let tree2 = make_tree("Synced", AccessibilityLive::Assertive);
        let _ = renderer.accessibility_tree_update(&tree2, "App", &HashMap::new());
        let third = renderer.take_a11y_announcements();
        assert_eq!(third.len(), 1);
        assert!(third[0].1.interrupts());
    }

    #[test]
    fn combobox_exposes_expanded_state_from_open_select() {
        let mut renderer = WidgetRenderer::new();
        let tree = View::Select(crate::view::SelectView::new(
            "light",
            [
                crate::view::SelectOption::new("light", "Light"),
                crate::view::SelectOption::new("dark", "Dark"),
            ],
        ))
        .build()
        .expect("select tree")
        .tree;

        let closed = renderer.accessibility_tree_update(&tree, "App", &HashMap::new());
        let closed_node = closed
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
            .map(|(_, node)| node)
            .expect("combobox node when closed");
        assert_eq!(closed_node.is_expanded(), Some(false));

        renderer.open_select = Some(tree.root.identity.clone());
        let open = renderer.accessibility_tree_update(&tree, "App", &HashMap::new());
        let open_node = open
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
            .map(|(_, node)| node)
            .expect("combobox node when open");
        assert_eq!(open_node.is_expanded(), Some(true));
    }

    #[test]
    fn live_region_announcements_stay_bounded_over_thousands_of_updates() {
        let mut renderer = WidgetRenderer::new();
        let canvas_items = std::collections::HashMap::new();
        for frame in 0..5_000 {
            let mut tree = View::Text(format!("status-{frame}"))
                .build()
                .expect("builds")
                .tree;
            tree.root.accessibility = Some(AccessibilityProperties {
                role: Some(AccessibilityRole::Status),
                live: Some(AccessibilityLive::Polite),
                ..Default::default()
            });
            let _ = renderer.accessibility_tree_update(&tree, "stress", &canvas_items);
            assert!(
                renderer.a11y_announcements.len()
                    <= crate::a11y_bridge::DEFAULT_ANNOUNCEMENT_QUEUE_CAP
            );
        }
        assert_eq!(
            renderer.a11y_announcements.len(),
            crate::a11y_bridge::DEFAULT_ANNOUNCEMENT_QUEUE_CAP
        );
        renderer.clear_a11y_announcements();
        assert!(renderer.a11y_announcements.is_empty());
        assert!(renderer.a11y_last_announced.is_empty());
    }

    #[test]
    fn modal_overlay_hides_background_nodes_in_a11y_tree() {
        let mut renderer = WidgetRenderer::new();
        let bg = View::Button(crate::view::ButtonView::new("bg").action_id("bg"));
        let fg = View::Button(crate::view::ButtonView::new("fg").action_id("fg"));
        let tree = View::Overlay {
            dismiss_action_id: Some("dismiss".to_owned()),
            base: Box::new(bg),
            foreground: Box::new(fg),
        }
        .build()
        .expect("builds")
        .tree;
        let bg_id = stable_accesskit_id(&tree.root.children[0].identity);
        let fg_id = stable_accesskit_id(&tree.root.children[1].identity);
        renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
            id: tree.root.id,
            identity: tree.root.children[1].identity.clone(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 480.0,
            content_x: 20.0,
            content_y: 40.0,
            content_width: 280.0,
            content_height: 400.0,
        });
        let update = renderer.accessibility_tree_update(&tree, "modal", &HashMap::new());
        let bg_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == bg_id)
            .map(|(_, node)| node)
            .expect("bg node exists");
        let fg_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == fg_id)
            .map(|(_, node)| node)
            .expect("fg node exists");
        assert!(bg_node.is_hidden());
        assert!(!fg_node.is_hidden());
    }

    #[test]
    fn dialog_alert_tab_menu_tooltip_and_link_roles_map_to_accesskit() {
        let cases = [
            (AccessibilityRole::Dialog, accesskit::Role::Dialog),
            (AccessibilityRole::AlertDialog, accesskit::Role::AlertDialog),
            (AccessibilityRole::Alert, accesskit::Role::Alert),
            (AccessibilityRole::TabList, accesskit::Role::TabList),
            (AccessibilityRole::Tab, accesskit::Role::Tab),
            (AccessibilityRole::TabPanel, accesskit::Role::TabPanel),
            (AccessibilityRole::Menu, accesskit::Role::Menu),
            (AccessibilityRole::MenuItem, accesskit::Role::MenuItem),
            (AccessibilityRole::Tooltip, accesskit::Role::Tooltip),
            (AccessibilityRole::Link, accesskit::Role::Link),
        ];
        let children = cases
            .iter()
            .enumerate()
            .map(|(index, (role, _))| {
                View::accessible(
                    View::Text(format!("body-{index}")),
                    *role,
                    format!("label-{index}"),
                )
            })
            .collect::<Vec<_>>();
        let tree = View::VStack(children).build().expect("tree builds").tree;
        let mut renderer = WidgetRenderer::new();
        renderer.set_accessibility_enabled(true);
        let update = renderer.accessibility_tree_update(&tree, "Roles", &HashMap::new());

        for (index, (_, expected)) in cases.iter().enumerate() {
            let label = format!("label-{index}");
            let node = update
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label.as_str()))
                .map(|(_, node)| node)
                .unwrap_or_else(|| panic!("no node labeled {label:?}"));
            assert_eq!(node.role(), *expected, "role for {label}");
            if matches!(
                expected,
                accesskit::Role::Dialog | accesskit::Role::AlertDialog
            ) {
                assert!(node.is_modal(), "{label} is modal");
            }
            if *expected == accesskit::Role::Alert {
                assert_eq!(node.live(), Some(accesskit::Live::Assertive));
            }
        }
    }

    #[test]
    fn alert_live_level_honors_explicit_declaration() {
        let mut renderer = WidgetRenderer::new();
        renderer.set_accessibility_enabled(true);
        let tree = View::VStack(vec![
            View::accessible(
                View::Text("Saved".to_owned()),
                AccessibilityRole::Alert,
                "alert-default",
            ),
            View::accessible(
                View::Text("Queued".to_owned()),
                AccessibilityRole::Alert,
                "alert-polite",
            )
            .with_live(AccessibilityLive::Polite),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let update = renderer.accessibility_tree_update(&tree, "Alerts", &HashMap::new());
        let live_for = |label: &str| {
            update
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .and_then(|(_, node)| node.live())
        };
        assert_eq!(live_for("alert-default"), Some(accesskit::Live::Assertive));
        assert_eq!(live_for("alert-polite"), Some(accesskit::Live::Polite));
    }

    #[test]
    fn stable_accesskit_id_survives_reorder_and_avoids_reserved_bit() {
        let a = View::Text("row-a".to_owned()).build().expect("builds").tree;
        let b = View::Text("row-b".to_owned()).build().expect("builds").tree;
        let id_a1 = stable_accesskit_id(&a.root.identity);
        let id_a2 = stable_accesskit_id(&b.root.identity);
        assert_eq!(id_a1, id_a2); // identical root path
        assert_eq!(id_a1.0 & (1_u64 << 63), 0);
        assert!(id_a1.0 >= 1);
    }

    #[test]
    fn read_only_text_inputs_expose_state_without_clobbering_explicit_description() {
        let tree = View::VStack(vec![
            View::TextField(crate::view::TextFieldView::new("fixed", "User ID").read_only(true))
                .with_accessibility_description("Cannot be edited"),
            View::TextArea(crate::view::TextAreaView::new("body", "Notes").read_only(true))
                .with_accessibility_description("Generated copy"),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "ReadOnly", &HashMap::new());
        let fields: Vec<&accesskit::Node> = update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .filter(|node| {
                matches!(
                    node.role(),
                    accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
                )
            })
            .collect();
        assert_eq!(fields.len(), 2);
        for field in fields {
            assert!(field.is_read_only(), "role {:?}", field.role());
        }
        let descriptions: Vec<_> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.description().map(str::to_owned))
            .collect();
        assert!(descriptions.iter().any(|text| text == "Cannot be edited"));
        assert!(descriptions.iter().any(|text| text == "Generated copy"));
        assert!(!descriptions.iter().any(|text| text == "Read-only"));
    }

    #[test]
    fn declared_text_field_role_does_not_downgrade_password_input() {
        let mut tree =
            View::TextField(crate::view::TextFieldView::new("1234", "PIN").password(true))
                .build()
                .expect("tree builds")
                .tree;
        tree.root.accessibility = Some(AccessibilityProperties {
            role: Some(AccessibilityRole::TextField),
            name: Some("PIN".to_owned()),
            ..Default::default()
        });
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Password", &HashMap::new());
        let node = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("PIN"))
            .map(|(_, node)| node)
            .expect("declared-field node exists");
        assert_eq!(node.role(), accesskit::Role::PasswordInput);
        assert_ne!(node.value(), Some("1234"));
    }

    #[test]
    fn declared_group_role_maps_to_accesskit_group() {
        let tree = View::accessible(
            View::HStack(vec![View::Button(
                crate::view::ButtonView::new("A").action_id("a"),
            )]),
            AccessibilityRole::Group,
            "Toolbar",
        )
        .build()
        .expect("tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Group", &HashMap::new());
        let group = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Toolbar"))
            .map(|(_, node)| node)
            .expect("group node exists");
        assert_eq!(group.role(), accesskit::Role::Group);
    }

    #[test]
    fn combobox_value_reports_selected_label_not_option_id() {
        let tree = View::Select(crate::view::SelectView::new(
            "jp",
            [
                crate::view::SelectOption::new("jp", "Japan"),
                crate::view::SelectOption::new("us", "United States"),
            ],
        ))
        .with_accessibility_name("Country")
        .build()
        .expect("select tree builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Select", &HashMap::new());
        let combobox = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
            .map(|(_, node)| node)
            .expect("combobox node exists");
        assert_eq!(combobox.label(), Some("Country"));
        assert_eq!(combobox.value(), Some("Japan"));
    }

    #[test]
    fn live_text_status_announcement_does_not_repeat_its_label_as_value() {
        let mut tree = View::Text("Saved".to_owned())
            .build()
            .expect("tree builds")
            .tree;
        tree.root.accessibility = Some(AccessibilityProperties {
            role: Some(AccessibilityRole::Status),
            live: Some(AccessibilityLive::Polite),
            ..Default::default()
        });
        let mut renderer = WidgetRenderer::new();
        let _ = renderer.accessibility_tree_update(&tree, "Status", &HashMap::new());
        let announcements = renderer.take_a11y_announcements();
        assert_eq!(announcements.len(), 1);
        assert_eq!(announcements[0].1.node().name, "Saved");
        assert_eq!(announcements[0].1.spoken_text(), "Saved");
    }
}

#[cfg(test)]
mod synthetic_accessibility_id_tests {
    use super::*;

    #[test]
    fn synthetic_ids_decode_back_to_view_and_row() {
        let view = ViewId(42);
        assert_eq!(
            decode_synthetic_accessibility_target(select_option_accesskit_id(view, 3)),
            Some(SyntheticAccessibilityTarget::SelectOption {
                view_id: view,
                option_index: 3,
            })
        );
        assert_eq!(
            decode_synthetic_accessibility_target(palette_query_accesskit_id(view)),
            Some(SyntheticAccessibilityTarget::PaletteQuery { view_id: view })
        );
        assert_eq!(
            decode_synthetic_accessibility_target(palette_command_accesskit_id(view, 2)),
            Some(SyntheticAccessibilityTarget::PaletteCommand {
                view_id: view,
                row_index: 2,
            })
        );
        assert_eq!(
            decode_synthetic_accessibility_target(accesskit::NodeId(1)),
            None
        );
    }
}

#[cfg(test)]
mod slider_like_widget_a11y_tests {
    use super::*;
    use crate::view::{KnobView, StackAxis, TimelineView, View};

    fn node_by_label<'a>(
        update: &'a accesskit::TreeUpdate,
        label: &str,
    ) -> Option<&'a accesskit::Node> {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(_, node)| node)
    }

    #[test]
    fn knob_exposes_slider_role_value_and_actions_without_wrapper_role() {
        for tree in [
            View::Knob(KnobView::new(25.0, 0.0, 100.0).step(5.0).name("Gain"))
                .build()
                .expect("knob builds")
                .tree,
            KnobView::new(25.0, 0.0, 100.0)
                .step(5.0)
                .name("Gain")
                .into_accessible()
                .build()
                .expect("knob builds")
                .tree,
        ] {
            let mut renderer = WidgetRenderer::new();
            let update = renderer.accessibility_tree_update(&tree, "Knob", &HashMap::new());
            let node = node_by_label(&update, "Gain").expect("knob node");
            assert_eq!(node.role(), accesskit::Role::Slider);
            assert!(node.supports_action(accesskit::Action::Focus));
            assert!(node.supports_action(accesskit::Action::Increment));
            assert!(node.supports_action(accesskit::Action::Decrement));
            assert_eq!(node.numeric_value(), Some(25.0));
            assert_eq!(node.min_numeric_value(), Some(0.0));
            assert_eq!(node.max_numeric_value(), Some(100.0));
        }
    }

    #[test]
    fn timeline_exposes_slider_role_value_and_actions() {
        let tree = View::Timeline(TimelineView::new(2.0, 10.0, 80))
            .build()
            .expect("timeline builds")
            .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Timeline", &HashMap::new());
        let node = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Slider)
            .map(|(_, node)| node)
            .expect("timeline slider node");
        assert_eq!(node.label(), Some("Timeline"));
        assert!(node.supports_action(accesskit::Action::Focus));
        assert!(node.supports_action(accesskit::Action::Increment));
        assert!(node.supports_action(accesskit::Action::Decrement));
        assert_eq!(node.numeric_value(), Some(2.0));
        assert_eq!(node.min_numeric_value(), Some(0.0));
        assert_eq!(node.max_numeric_value(), Some(10.0));
    }

    #[test]
    fn split_pane_exposes_splitter_role_and_actions() {
        let tree = crate::view::SplitPane(
            StackAxis::Horizontal,
            0.5,
            View::Text("left".to_owned()),
            View::Text("right".to_owned()),
        )
        .build()
        .expect("split pane builds")
        .tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Split", &HashMap::new());
        let node = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Splitter)
            .map(|(_, node)| node)
            .expect("split pane splitter node");
        assert_eq!(node.label(), Some("Split pane"));
        assert!(node.supports_action(accesskit::Action::Focus));
        assert!(node.supports_action(accesskit::Action::Increment));
        assert!(node.supports_action(accesskit::Action::Decrement));
        assert_eq!(node.numeric_value(), Some(0.5));
    }
}
