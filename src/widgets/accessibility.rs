use super::*;
use std::collections::HashMap;

impl WidgetRenderer {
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
        let bounds = self
            .inspector_nodes
            .iter()
            .map(|node| (node.id, node))
            .collect::<HashMap<_, _>>();
        let mut root = accesskit::Node::new(accesskit::Role::Window);
        root.set_label(window_title.to_owned());
        root.set_children(vec![accesskit_id(tree.root.id)]);
        let mut nodes = vec![(accesskit::NodeId(0), root)];
        self.canvas_item_a11y_targets.clear();
        append_accessibility_nodes(
            &tree.root,
            self.scale_factor,
            &bounds,
            canvas_items,
            &self.canvas_bounds,
            &self.canvas_paint_transforms,
            None,
            &mut self.canvas_item_a11y_targets,
            &mut nodes,
        );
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
                    .map_or(accesskit::NodeId(0), |target| accesskit_id(target.id))
            });
        for (ak_id, ak_node) in &nodes {
            if ak_id.0 == 0 || (ak_id.0 & (1_u64 << 63)) != 0 {
                continue;
            }
            let Some(live) = ak_node.live() else {
                continue;
            };
            let view_id = ViewId(ak_id.0 - 1);
            let policy = match live {
                accesskit::Live::Off => crate::a11y_bridge::LivePolicy::Off,
                accesskit::Live::Polite => crate::a11y_bridge::LivePolicy::Polite,
                accesskit::Live::Assertive => crate::a11y_bridge::LivePolicy::Assertive,
            };
            let current = crate::a11y_bridge::A11yNode::new(
                format!("{:?}", ak_node.role()),
                ak_node.label().unwrap_or(""),
                ak_node.value().unwrap_or(""),
            );
            let decision = crate::a11y_bridge::announce(
                &current,
                policy,
                self.a11y_last_announced.get(&view_id),
            );
            if decision.is_delivered() {
                self.a11y_last_announced
                    .insert(view_id, decision.node().clone());
                self.a11y_announcements.push((view_id, decision));
            }
        }
        accesskit::TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(accesskit::NodeId(0))),
            focus,
        }
    }

    /// Drains live-region announcements emitted since the previous call.
    pub fn take_a11y_announcements(&mut self) -> Vec<(ViewId, crate::a11y_bridge::Announcement)> {
        std::mem::take(&mut self.a11y_announcements)
    }
}

fn accesskit_id(id: ViewId) -> accesskit::NodeId {
    accesskit::NodeId(id.0.saturating_add(1))
}

pub(super) fn password_reveal_accesskit_id(id: ViewId) -> accesskit::NodeId {
    // Reserve the high-bit namespace for synthetic controls so they cannot
    // collide with ViewIds emitted by the declarative tree.
    accesskit::NodeId((1_u64 << 63) | id.0.saturating_add(1))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_accessibility_nodes(
    view: &crate::view::ViewNode,
    scale: f32,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
    canvas_items: &HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
    canvas_slots: &[(String, crate::app::CanvasBounds)],
    canvas_transforms: &[vello::kurbo::Affine],
    inherited_name: Option<&str>,
    canvas_item_targets: &mut HashMap<accesskit::NodeId, (String, usize)>,
    output: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) {
    use crate::view::{AccessibilityRole, ViewKind};
    use accesskit::{Action, Node, Rect, Role, Toggled};

    let declared_role = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.role);
    let role = declared_role.map_or_else(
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
            ViewKind::Slider { .. } | ViewKind::Stepper { .. } | ViewKind::GradientPicker { .. } | ViewKind::CurveEditor { .. } => Role::Slider,
            ViewKind::ColorPicker { .. } => Role::Slider,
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
            AccessibilityRole::Group => Role::GenericContainer,
            AccessibilityRole::Heading => Role::Heading,
            AccessibilityRole::Button => Role::Button,
            AccessibilityRole::Checkbox => Role::CheckBox,
            AccessibilityRole::TextField => Role::TextInput,
            AccessibilityRole::TextArea => Role::MultilineTextInput,
            AccessibilityRole::Slider => Role::Slider,
            AccessibilityRole::Select => Role::ComboBox,
            AccessibilityRole::Image => Role::Image,
            AccessibilityRole::Status => Role::Status,
        },
    );
    let mut node = Node::new(role);
    let position = bounds.get(&view.id).copied();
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
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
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
    let mut indexed: Vec<(usize, Option<u32>, ViewId)> = view
        .children
        .iter()
        .enumerate()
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
        .map(|(_, _, id)| accesskit_id(id))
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
    if let ViewKind::Canvas { canvas_id } = &view.kind
        && let Some(items) = canvas_items.get(canvas_id)
        && let Some((slot_idx, (_, slot))) = canvas_slots.iter().enumerate().find(|(_, (id, _))| id == canvas_id)
    {
        let dpi_scale = if scale.is_finite() && scale > 0.0 { f64::from(scale) } else { 1.0 };
        let slot_transform = canvas_transforms.get(slot_idx).copied().unwrap_or(vello::kurbo::Affine::IDENTITY);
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
                x0: p0.x.min(p1.x) * dpi_scale, y0: p0.y.min(p1.y) * dpi_scale,
                x1: p0.x.max(p1.x) * dpi_scale, y1: p0.y.max(p1.y) * dpi_scale,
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
            let item_id = canvas_item_accesskit_id(view.id, item_index);
            canvas_item_targets.insert(item_id, (canvas_id.clone(), item_index));
            child_ids.push(item_id);
            output.push((item_id, item_node));
        }
    }
    node.set_children(child_ids);

    let explicit_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.clone())
        .filter(|s| !s.trim().is_empty());
    let fallback_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.fallback_name.clone())
        .filter(|s| !s.trim().is_empty());
    let label = match &view.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } => Some(text.clone()),
        ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        ViewKind::Button {
            label,
            tooltip,
            icon_name,
            ..
        } => {
            if !label.trim().is_empty() {
                Some(label.clone())
            } else {
                collect_descendant_text(&view.children)
                    .or_else(|| tooltip.clone().filter(|s| !s.trim().is_empty()))
                    .or_else(|| icon_name.clone().filter(|s| !s.trim().is_empty()))
            }
        }
        ViewKind::Checkbox { label, .. } | ViewKind::Switch { label, .. } => Some(label.clone()),
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            Some(placeholder.clone())
        }
        ViewKind::Select {
            selected, options, ..
        } => options
            .iter()
            .find(|option| &option.id == selected)
            .map(|option| option.label.clone()),
        ViewKind::SelectionItem { key, .. } => Some(key.clone()),

        _ => None,
    }
    .filter(|s| !s.trim().is_empty());
    let child_inherited = explicit_name.as_deref().or(inherited_name);
    let child_fallback = child_inherited.or(fallback_name.as_deref());
    if let Some(label) = explicit_name
        .clone()
        .or(label)
        .or_else(|| child_inherited.map(str::to_owned))
        .or_else(|| fallback_name.clone())
        .or_else(|| fallback_control_name(&view.kind).map(str::to_owned))
    {
        node.set_label(label);
    }
    if let Some(description) = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.description.clone())
    {
        node.set_description(description);
    }

    // Live-region announcements for assistive tech. An explicit
    // `view.accessibility.live` declaration wins; plain Status rows keep the
    // documented polite default so dynamic status text announces politely.
    match view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.live)
    {
        Some(crate::view::AccessibilityLive::Off) => node.set_live(accesskit::Live::Off),
        Some(crate::view::AccessibilityLive::Polite) => node.set_live(accesskit::Live::Polite),
        Some(crate::view::AccessibilityLive::Assertive) => {
            node.set_live(accesskit::Live::Assertive)
        }
        None => {
            if matches!(declared_role, Some(crate::view::AccessibilityRole::Status)) {
                node.set_live(accesskit::Live::Polite);
            }
        }
    }

    // Form-control invalid state maps onto AccessKit's aria-invalid
    // expression (`True` — we cannot distinguish grammar vs spelling) so a
    // screen reader announces "invalid" for the failing field.
    if matches!(&view.kind, ViewKind::TextField { invalid: true, .. }) {
        node.set_invalid(accesskit::Invalid::True);
    }

    match &view.kind {
        ViewKind::Button {
            disabled, selected, ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            if *selected {
                node.set_selected(true);
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Checkbox {
            checked,
            indeterminate,
            disabled,
            ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            node.set_toggled(if *indeterminate {
                Toggled::Mixed
            } else {
                Toggled::from(*checked)
            });
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::TextField {
            value, password, ..
        } => {
            node.set_value(if *password {
                mask_password_value(value)
            } else {
                value.clone()
            });
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        }
        ViewKind::TextArea { value, .. } => {
            node.set_value(value.clone());
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        }
        ViewKind::ColorPicker { color, action_id } => {
            node.set_value(color.as_str());
            if action_id.is_some() {
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Stepper { value, min, max, disabled, .. } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            } else {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Pagination {
            page, total_pages, ..
        } => {
            node.set_value(format!("{page} / {total_pages}"));
            node.set_numeric_value(*page as f64);
            node.set_min_numeric_value(1.0);
            node.set_max_numeric_value((*total_pages).max(1) as f64);
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::GradientPicker { angle, stops, .. } => {
            node.set_value(format!("{angle}°, {} stops", stops.len()));
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::CurveEditor { points, .. } => {
            let summary = points
                .iter()
                .map(|p| format!("({:.2},{:.2})", p.x, p.y))
                .collect::<Vec<_>>()
                .join(", ");
            node.set_value(summary);
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::FontPicker { selected, .. } => {
            node.set_value(selected.as_str());
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::Slider {
            value,
            min,
            max,
            disabled,
            ..
        } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Select {
            selected, disabled, ..
        } => {
            node.set_value(selected.clone());
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::SelectionItem { selected, .. } => {
            node.set_selected(*selected);
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        ViewKind::ProgressBar { value } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
        }
        _ => {}
    }

    output.push((accesskit_id(view.id), node));
    if matches!(
        view.kind,
        ViewKind::TextField {
            allow_reveal: true,
            ..
        }
    ) {
        let mut reveal = Node::new(Role::Button); reveal.set_label("Toggle password visibility"); reveal.set_bounds(Rect {
            x0: physical(x + (width - 38.0).max(0.0)),
            y0: physical(y),
            x1: physical(x + width),
            y1: physical(y + height),
        });
        reveal.add_action(Action::Click);
        output.push((password_reveal_accesskit_id(view.id), reveal));
    }
    for child in &view.children {
        append_accessibility_nodes(
            child,
            scale,
            bounds,
            canvas_items,
            canvas_slots,
            canvas_transforms,
            child_fallback,
            canvas_item_targets,
            output,
        );
    }
}

/// Stable auxiliary node IDs for canvas content items, offset past the
/// password-reveal range so they never collide with real view nodes.
pub(super) fn canvas_item_accesskit_id(view_id: ViewId, item_index: usize) -> accesskit::NodeId {
    let canvas_slot = (view_id.0.saturating_add(1)) & 0x3FFF_FFFF;
    let item_slot = (item_index as u64) & 0xFFFF_FFFF;
    accesskit::NodeId(0x8000_0000_0000_0000 | (canvas_slot << 32) | item_slot)
}

fn collect_descendant_text(children: &[crate::view::ViewNode]) -> Option<String> {
    use crate::view::ViewKind;
    let mut parts = Vec::new();
    fn walk(node: &crate::view::ViewNode, parts: &mut Vec<String>) {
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

#[cfg(test)]
mod a11y_label_fallback_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn custom_content_and_icon_buttons_derive_accessible_labels() {
        let tree = View::VStack(vec![
            View::Button(crate::view::ButtonView::new("").content(View::Text("Open file".to_owned()))),
            View::Button(crate::view::ButtonView::new("").icon("trash").tooltip("Delete item")),
            View::Button(crate::view::ButtonView::new("").icon("settings")),
        ]).build().expect("tree builds").tree;
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Test", &HashMap::new());
        let labels: Vec<Option<String>> = update.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Button).map(|(_, n)| n.label().map(str::to_owned)).collect();
        assert_eq!(labels, vec![Some("Open file".to_owned()), Some("Delete item".to_owned()), Some("settings".to_owned())]);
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
            tree.root.accessibility = Some(AccessibilityProperties { role: Some(AccessibilityRole::Status), live: Some(live), ..Default::default() });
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
}
fn fallback_control_name(kind: &ViewKind) -> Option<&'static str> {
    match kind {
        ViewKind::Stepper { .. } => Some("Stepper"), ViewKind::Pagination { .. } => Some("Pagination"),
        ViewKind::GradientPicker { .. } => Some("Gradient Picker"), ViewKind::CurveEditor { .. } => Some("Curve Editor"),
        ViewKind::FontPicker { .. } => Some("Font Picker"), _ => None,
    }
}
