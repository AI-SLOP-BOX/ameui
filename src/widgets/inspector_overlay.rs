use super::*;

impl WidgetRenderer {
    pub(crate) fn set_layout_inspector_enabled(&mut self, enabled: bool) {
        if self.inspector_enabled != enabled {
            self.inspector_enabled = enabled;
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
            self.inspector_hovered = None;
            self.inspector_selected = None;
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
        let Some(panel) = self.inspector_panel else {
            return false;
        };
        if x < panel.x || y < panel.y || x >= panel.x + panel.width || y >= panel.y + panel.height {
            return false;
        }
        if y >= panel.rows_y {
            let row = ((y - panel.rows_y) / panel.row_height) as usize;
            if let Some(identity) = self.inspector_visible_rows.get(row) {
                self.inspector_selected = Some(identity.clone());
            }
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

    /// REQ-448 inspector API: spacing/frame-budget metadata for the current
    /// painted tree. Parent and neighbour distances come from the recorded
    /// *paint* bounds (post-transform), and frame timing comes from the last
    /// `FrameMetrics`. Returns `None` unless inspect mode is enabled, so hosts
    /// can leave the field absent rather than emitting zeroed data.
    ///
    /// This is metadata only: no scene nodes are added by this method.
    pub fn inspect_hud_metadata(
        &self,
        metrics: crate::app::FrameMetrics,
    ) -> Option<crate::inspect_hud::InspectHudMetadata> {
        use crate::inspect_hud::{FrameTiming, HudNode, InspectHudMetadata, PaintedBounds};

        if !self.inspector_enabled {
            return None;
        }
        let identity_key =
            |identity: &crate::view::NodePath| serde_json::to_string(identity).unwrap_or_default();
        let ids_by_identity: std::collections::HashMap<String, String> = self
            .inspector_nodes
            .iter()
            .map(|node| (identity_key(&node.identity), node.id.0.to_string()))
            .collect();
        let nodes = self
            .inspector_nodes
            .iter()
            .map(|node| {
                let mut parent_path = node.identity.clone();
                if !parent_path.segments.is_empty() {
                    parent_path.segments.pop();
                }
                let parent_id = ids_by_identity
                    .get(&identity_key(&parent_path))
                    .cloned()
                    .filter(|id| id != &node.id.0.to_string());
                HudNode {
                    id: node.id.0.to_string(),
                    label: node.label.clone(),
                    bounds: PaintedBounds::new(
                        node.paint_x,
                        node.paint_y,
                        node.paint_width,
                        node.paint_height,
                    ),
                    parent_id,
                }
            })
            .collect::<Vec<_>>();
        let hovered_id = self
            .inspector_hovered
            .as_ref()
            .and_then(|identity| ids_by_identity.get(&identity_key(identity)))
            .cloned();
        InspectHudMetadata::build(
            &nodes,
            FrameTiming::from_frame_metrics(&metrics, None),
            hovered_id.as_deref(),
            true,
        )
    }

    /// JSON form of [`Self::inspect_hud_metadata`] for output-tree/overlay
    /// metadata. `null` when inspect mode is disabled.
    pub fn inspect_hud_json(&self, metrics: crate::app::FrameMetrics) -> serde_json::Value {
        serde_json::to_value(self.inspect_hud_metadata(metrics)).unwrap_or(serde_json::Value::Null)
    }

    pub(crate) fn draw_layout_inspector_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        theme: &Theme,
    ) {
        if !self.inspector_enabled {
            return;
        }
        self.refresh_inspector_hover();
        let selected_identity = self
            .inspector_selected
            .clone()
            .or_else(|| self.inspector_hovered.clone());
        for node in &self.inspector_nodes {
            if node.width <= 0.0 || node.height <= 0.0 {
                continue;
            }
            let rect = Rect::new(
                f64::from(node.x),
                f64::from(node.y),
                f64::from(node.x + node.width),
                f64::from(node.y + node.height),
            );
            let selected = selected_identity.as_ref() == Some(&node.identity);
            for clip in &node.clips {
                let clip_rect = Rect::new(
                    f64::from(clip.x),
                    f64::from(clip.y),
                    f64::from(clip.x + clip.width),
                    f64::from(clip.y + clip.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
            }
            if selected {
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(255, 135, 50, 24),
                    None,
                    &rect,
                );
            }
            scene.stroke(
                &vello::kurbo::Stroke::new(if selected { 2.0 } else { 0.75 }),
                Affine::IDENTITY,
                if selected {
                    theme.accent
                } else {
                    Color::from_rgba8(92, 170, 255, 92)
                },
                None,
                &rect,
            );
            for _ in &node.clips {
                scene.pop_layer();
            }
            if selected && node.is_clipped && node.clip_width > 0.0 && node.clip_height > 0.0 {
                let clip_rect = Rect::new(
                    f64::from(node.clip_x),
                    f64::from(node.clip_y),
                    f64::from(node.clip_x + node.clip_width),
                    f64::from(node.clip_y + node.clip_height),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.25),
                    Affine::IDENTITY,
                    Color::from_rgba8(86, 218, 192, 230),
                    None,
                    &clip_rect,
                );
            }
        }

        let panel_width = 250.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let panel_height = (viewport.height as f32 - 108.0).clamp(120.0, 420.0);
        let panel_bounds = InspectorPanelBounds {
            x: viewport.width as f32 - panel_width - 12.0,
            y: 88.0,
            width: panel_width,
            height: panel_height,
            rows_y: 124.0,
            row_height: 22.0,
            visible_rows: ((panel_height - 44.0) / 22.0).floor().max(1.0) as usize,
        };
        let panel = RoundedRect::new(
            f64::from(panel_bounds.x),
            f64::from(panel_bounds.y),
            f64::from(panel_bounds.x + panel_bounds.width),
            f64::from(panel_bounds.y + panel_bounds.height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 242),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &panel,
        );
        self.draw_text_with_scroll(
            scene,
            &format!("VIEW TREE  ·  {} nodes", self.inspector_nodes.len()),
            panel_bounds.x + 12.0,
            panel_bounds.y + 10.0,
            panel_bounds.width - 24.0,
            18.0,
            11.0,
            Color::from_rgb8(238, 242, 246),
            Wrap::None,
            Scroll::default(),
        );
        let max_scroll = self
            .inspector_nodes
            .len()
            .saturating_sub(panel_bounds.visible_rows);
        self.inspector_scroll = self.inspector_scroll.min(max_scroll);
        self.inspector_visible_rows.clear();
        let start = self.inspector_scroll;
        let end = start
            .saturating_add(panel_bounds.visible_rows)
            .min(self.inspector_nodes.len());
        let visible_nodes = self.inspector_nodes[start..end].to_vec();
        for (row, node) in visible_nodes.iter().enumerate() {
            let row_y = panel_bounds.rows_y + row as f32 * panel_bounds.row_height;
            let is_selected = selected_identity.as_ref() == Some(&node.identity);
            if is_selected {
                let row_rect = RoundedRect::new(
                    f64::from(panel_bounds.x + 5.0),
                    f64::from(row_y),
                    f64::from(panel_bounds.x + panel_bounds.width - 5.0),
                    f64::from(row_y + panel_bounds.row_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(255, 135, 50, 74),
                    None,
                    &row_rect,
                );
            }
            let indent = "  ".repeat(node.depth.min(8));
            let label = format!("{indent}{}  {}", node.kind, node.label);
            self.draw_text_with_scroll(
                scene,
                &label,
                panel_bounds.x + 12.0,
                row_y + 3.0,
                panel_bounds.width - 24.0,
                16.0,
                10.0,
                if is_selected {
                    Color::from_rgb8(255, 176, 116)
                } else {
                    Color::from_rgb8(196, 204, 212)
                },
                Wrap::None,
                Scroll::default(),
            );
            self.inspector_visible_rows.push(node.identity.clone());
        }
        self.inspector_panel = Some(panel_bounds);

        let Some(selected) = selected_identity
            .as_ref()
            .and_then(|identity| {
                self.inspector_nodes
                    .iter()
                    .find(|node| &node.identity == identity)
            })
            .cloned()
        else {
            return;
        };
        let width = 330.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = (viewport.height as f32 - 24.0).clamp(120.0, 168.0);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 242),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.accent,
            None,
            &panel,
        );
        let details = format!("{}  ·  {}", selected.kind, selected.label);
        let geometry = format!(
            "x {:.1}  y {:.1}  w {:.1}  h {:.1}  depth {}",
            selected.x, selected.y, selected.width, selected.height, selected.depth
        );
        let path = format!("{:?}", selected.identity);
        let layout = selected.layout.as_deref().unwrap_or("layout  ·  intrinsic");
        self.draw_text_with_scroll(
            scene,
            &details,
            x + 11.0,
            y + 8.0,
            width - 22.0,
            18.0,
            12.0,
            Color::from_rgb8(245, 247, 250),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            &geometry,
            x + 11.0,
            y + 30.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            layout,
            x + 11.0,
            y + 52.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let clip = format!(
            "clip  ·  x {:.1}  y {:.1}  w {:.1}  h {:.1}{}",
            selected.clip_x,
            selected.clip_y,
            selected.clip_width,
            selected.clip_height,
            if selected.is_clipped {
                "  ·  clipped"
            } else {
                ""
            }
        );
        self.draw_text_with_scroll(
            scene,
            &clip,
            x + 11.0,
            y + 74.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            &path,
            x + 11.0,
            y + 96.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        if let Some(accessibility) = &selected.accessibility {
            self.draw_text_with_scroll(
                scene,
                accessibility,
                x + 11.0,
                y + 118.0,
                width - 22.0,
                18.0,
                10.0,
                Color::from_rgb8(255, 176, 116),
                Wrap::None,
                Scroll::default(),
            );
        }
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
            let candidates = self.inspector_hit_index.candidates(
                self.inspector_nodes.len(),
                |index| {
                    let node = &self.inspector_nodes[index];
                    [node.x, node.y, node.width, node.height]
                },
                f64::from(x),
                f64::from(y),
            );
            // Keep the original node order so equal-area overlap ties still
            // resolve to the last node, matching the pre-index inspector.
            let mut best: Option<(&InspectorNodeBounds, f32)> = None;
            for node in candidates
                .into_iter()
                .filter_map(|index| self.inspector_nodes.get(index))
            {
                let inside = x >= node.x
                    && y >= node.y
                    && x < node.x + node.width
                    && y < node.y + node.height
                    && node.clips.iter().all(|clip| {
                        x >= clip.x
                            && y >= clip.y
                            && x < clip.x + clip.width
                            && y < clip.y + clip.height
                    });
                if inside {
                    let area = node.width * node.height;
                    if best.is_none_or(|(_, best_area)| area <= best_area) {
                        best = Some((node, area));
                    }
                }
            }
            best.map(|(node, _)| node.identity.clone())
        });
        if next == self.inspector_hovered {
            false
        } else {
            self.inspector_hovered = next;
            true
        }
    }

    pub(crate) fn draw_frame_metrics_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        metrics: crate::app::FrameMetrics,
        theme: &Theme,
    ) {
        let width = 360.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 130.0_f32;
        let x = (viewport.width as f32 - width - 12.0).max(12.0);
        let y = 12.0;
        let outer = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 238),
            None,
            &outer,
        );
        let border = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &border,
        );

        let title = if metrics.frame_index == 0 {
            "AME UI  ·  FRAME METRICS".to_owned()
        } else {
            format!(
                "AME UI  ·  {:.0} FPS  ·  {:.1} ms",
                metrics.frames_per_second, metrics.frame_interval_ms
            )
        };
        let timings = format!(
            "TREE {:.1}  UI {:.1}  CANVAS {:.1}  GPU CPU {:.1} ms",
            metrics.tree_build_ms,
            metrics.ui_record_ms,
            metrics.canvas_record_ms,
            metrics.gpu_submit_ms
        );
        let status = if metrics.frame_index == 0 {
            "Waiting for next frame".to_owned()
        } else {
            let mut status = format!(
                "{} nodes  ·  {}",
                metrics.node_count,
                if metrics.slow_frame {
                    "SLOW FRAME"
                } else {
                    "OK"
                }
            );
            if let Some(count) = metrics.input_release_count
                && let Some(dispatch) = metrics.input_dispatch_ms
            {
                let wait = metrics.input_to_redraw_wait_ms().unwrap_or(0.0);
                status.push_str(&format!(
                    "  ·  input {count}× {dispatch:.2}ms dispatch · {wait:.2}ms wait"
                ));
            }
            status
        };
        let cache_payload = format!(
            "CACHE  TEXT {:.1}  ·  IMAGE {:.1}  ·  ASSET {:.1} MiB",
            metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0),
        );
        let cache_entries = format!(
            "{} entries  ·  {} scenes  ·  {} text buffers",
            metrics.cache.entries, metrics.cache.scene_entries, metrics.cache.text_buffers
        );
        let canvas_usage = format!(
            "CANVAS  {} texture draws  ·  {:.2} MiB referenced  ·  {} scene reused  ·  {} tree",
            metrics.canvas_texture_draws,
            metrics.canvas_texture_bytes_referenced as f64 / (1024.0 * 1024.0),
            metrics.canvas_scenes_reused,
            if metrics.reused_view_tree {
                "reused"
            } else {
                "built"
            }
        );
        let text_x = x + 12.0;
        let text_width = (width - 24.0).max(1.0);
        let primary_text = Color::from_rgb8(238, 242, 246);
        let secondary_text = Color::from_rgb8(173, 183, 194);
        for (line, text, color) in [
            (y + 7.0, title, primary_text),
            (y + 25.0, timings, secondary_text),
            (
                y + 43.0,
                status,
                if metrics.slow_frame {
                    theme.accent
                } else {
                    secondary_text
                },
            ),
            (y + 62.0, canvas_usage, secondary_text),
            (y + 81.0, cache_payload, secondary_text),
            (y + 100.0, cache_entries, secondary_text),
        ] {
            self.draw_text_with_scroll(
                scene,
                &text,
                text_x,
                line,
                text_width,
                16.0,
                11.0,
                color,
                Wrap::None,
                Scroll::default(),
            );
        }
    }

    pub(crate) fn draw_development_error_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        message: &str,
    ) {
        if message.is_empty() || viewport.width < 40 || viewport.height < 40 {
            return;
        }

        // Keep compiler diagnostics bounded so generated errors cannot trigger
        // unbounded text shaping in the preview renderer.
        let mut visible_message = message.chars().take(1200).collect::<String>();
        if message.chars().count() > 1200 {
            visible_message.push('…');
        }
        let width = 620.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 132.0_f32.min(viewport.height.saturating_sub(24) as f32);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(49, 20, 23, 246),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgb8(226, 83, 89),
            None,
            &panel,
        );
        self.draw_text_with_scroll(
            scene,
            "PREVIEW RELOAD FAILED · showing last valid UI",
            x + 12.0,
            y + 9.0,
            width - 24.0,
            20.0,
            13.0,
            Color::from_rgb8(255, 202, 203),
            Wrap::None,
            Scroll::default(),
        );
        let text_clip = Rect::new(
            f64::from(x + 8.0),
            f64::from(y + 32.0),
            f64::from(x + width - 8.0),
            f64::from(y + height - 8.0),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &text_clip);
        self.draw_text_with_scroll(
            scene,
            &visible_message,
            x + 12.0,
            y + 34.0,
            width - 24.0,
            height - 44.0,
            12.0,
            Color::from_rgb8(245, 237, 237),
            Wrap::WordOrGlyph,
            Scroll::default(),
        );
        scene.pop_layer();
    }
}

#[cfg(test)]
#[path = "inspector/req448_hud_tests.rs"]
mod req448_hud_tests;
