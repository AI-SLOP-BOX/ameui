//! Drawing for the interactive layout inspector overlay.

use super::*;

impl WidgetRenderer {
    pub(crate) fn draw_layout_inspector_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        theme: &Theme,
    ) {
        if !self.inspector_enabled {
            return;
        }
        self.inspector_compare_button = None;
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
            let paint_rect = Rect::new(
                f64::from(node.paint_x),
                f64::from(node.paint_y),
                f64::from(node.paint_x + node.paint_width),
                f64::from(node.paint_y + node.paint_height),
            );
            let transformed = [
                node.paint_x,
                node.paint_y,
                node.paint_width,
                node.paint_height,
            ] != [node.x, node.y, node.width, node.height];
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
                    &paint_rect,
                );
            }
            if transformed {
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    Color::from_rgba8(92, 170, 255, if selected { 150 } else { 72 }),
                    None,
                    &rect,
                );
            }
            scene.stroke(
                &vello::kurbo::Stroke::new(if selected { 2.0 } else { 0.75 }),
                Affine::IDENTITY,
                if selected {
                    theme.accent
                } else if node.is_clipped || node.is_overflow {
                    Color::from_rgba8(255, 91, 91, 210)
                } else {
                    Color::from_rgba8(92, 170, 255, 92)
                },
                None,
                &paint_rect,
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
        let mut parent_path = selected.identity.clone();
        let mut alignment_parent = None;
        while parent_path.segments.len() > 1 {
            parent_path.segments.pop();
            if let Some(candidate) = self
                .inspector_nodes
                .iter()
                .find(|node| node.identity == parent_path)
                && is_alignment_reference_kind(candidate.kind)
            {
                alignment_parent = Some(candidate.clone());
                break;
            }
        }
        if let Some(parent) = &alignment_parent {
            draw_inspector_inset_guides(scene, parent, &selected);
        }
        let width = 330.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = (viewport.height as f32 - 24.0).clamp(236.0, 280.0);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let selected_center = Point::new(
            f64::from(selected.x + selected.width * 0.5),
            f64::from(selected.y + selected.height * 0.5),
        );
        let selected_paint_center = Point::new(
            f64::from(selected.paint_x + selected.paint_width * 0.5),
            f64::from(selected.paint_y + selected.paint_height * 0.5),
        );
        let comparison = self
            .inspector_compare_anchor
            .as_ref()
            .and_then(|identity| {
                self.inspector_nodes
                    .iter()
                    .find(|node| &node.identity == identity)
            })
            .cloned();
        let (anchor_visual_center, selected_visual_center, center_kind) = comparison
            .as_ref()
            .map(|anchor| inspector_comparison_centers(anchor, &selected))
            .map_or(
                (
                    None,
                    selected.ink_center.unwrap_or(selected_paint_center),
                    "paint",
                ),
                |(anchor, selected, glyph)| {
                    (
                        Some(anchor),
                        selected,
                        if glyph { "glyph" } else { "paint" },
                    )
                },
            );
        let compare_button = InspectorCompareButtonBounds {
            x: x + width - 72.0,
            y: y + 7.0,
            width: 61.0,
            height: 19.0,
        };
        self.inspector_compare_button = Some(compare_button);
        if let Some(anchor_center) = anchor_visual_center {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.25),
                Affine::IDENTITY,
                Color::from_rgba8(84, 218, 198, 225),
                None,
                &Line::new(anchor_center, selected_visual_center),
            );
            draw_inspector_center(scene, anchor_center, Color::from_rgb8(84, 218, 198));
        }
        if let Some(ink_center) = selected.ink_center {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                Color::from_rgba8(255, 220, 120, 210),
                None,
                &Line::new(selected_center, ink_center),
            );
            draw_inspector_center(scene, ink_center, Color::from_rgb8(255, 220, 120));
        }
        if let Some(parent) = &alignment_parent {
            let parent_center = Point::new(
                f64::from(parent.x + parent.width * 0.5),
                f64::from(parent.y + parent.height * 0.5),
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                Color::from_rgba8(84, 218, 198, 190),
                None,
                &Line::new(parent_center, selected_center),
            );
            draw_inspector_center(scene, parent_center, Color::from_rgb8(84, 218, 198));
        }
        draw_inspector_center(scene, selected_center, Color::from_rgb8(120, 190, 255));
        draw_inspector_center(scene, selected_paint_center, theme.accent);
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
        let button_rect = RoundedRect::new(
            f64::from(compare_button.x),
            f64::from(compare_button.y),
            f64::from(compare_button.x + compare_button.width),
            f64::from(compare_button.y + compare_button.height),
            4.0,
        );
        let is_anchor = self.inspector_compare_anchor.as_ref() == Some(&selected.identity);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            if is_anchor {
                Color::from_rgba8(84, 218, 198, 84)
            } else {
                Color::from_rgba8(77, 88, 98, 180)
            },
            None,
            &button_rect,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(0.75),
            Affine::IDENTITY,
            Color::from_rgba8(84, 218, 198, 220),
            None,
            &button_rect,
        );
        self.draw_text_with_scroll(
            scene,
            if is_anchor { "Clear A" } else { "Pin as A" },
            compare_button.x + 4.0,
            compare_button.y + 2.0,
            compare_button.width - 8.0,
            15.0,
            9.0,
            Color::from_rgb8(203, 246, 237),
            Wrap::None,
            Scroll::default(),
        );
        let details = format!("{}  ·  {}", selected.kind, selected.label);
        let layout_geometry = format!(
            "layout {:.1},{:.1} {:.1}×{:.1}",
            selected.x, selected.y, selected.width, selected.height
        );
        let paint_geometry = format!(
            "paint {:.1},{:.1} {:.1}×{:.1}",
            selected.paint_x, selected.paint_y, selected.paint_width, selected.paint_height
        );
        let path = format!("{:?}", selected.identity);
        let layout = selected.layout.as_deref().unwrap_or("layout  ·  intrinsic");
        self.draw_text_with_scroll(
            scene,
            &details,
            x + 11.0,
            y + 8.0,
            width - 94.0,
            18.0,
            12.0,
            Color::from_rgb8(245, 247, 250),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            &layout_geometry,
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
            &paint_geometry,
            x + 11.0,
            y + 52.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(255, 176, 116),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            layout,
            x + 11.0,
            y + 74.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let clip = format!(
            "clip  ·  x {:.1}  y {:.1}  w {:.1}  h {:.1}{}{}",
            selected.clip_x,
            selected.clip_y,
            selected.clip_width,
            selected.clip_height,
            if selected.is_clipped {
                "  ·  clipped"
            } else {
                ""
            },
            if selected.is_overflow {
                "  ·  OVERFLOW"
            } else {
                ""
            }
        );
        self.draw_text_with_scroll(
            scene,
            &clip,
            x + 11.0,
            y + 96.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let center = if let Some(parent) = &alignment_parent {
            let gaps = inspector_edge_gaps(parent, &selected);
            format!(
                "Δ {:+.1},{:+.1}  L/T/R/B {:.1}/{:.1}/{:.1}/{:.1}",
                selected_center.x - f64::from(parent.x + parent.width * 0.5),
                selected_center.y - f64::from(parent.y + parent.height * 0.5),
                gaps[0],
                gaps[1],
                gaps[2],
                gaps[3]
            )
        } else {
            format!(
                "layout center  ·  {:.1},{:.1}  ·  parent Δ unavailable",
                selected_center.x, selected_center.y
            )
        };
        self.draw_text_with_scroll(
            scene,
            &center,
            x + 11.0,
            y + 118.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let ink_center = selected.ink_center.map_or_else(
            || "glyph center  ·  unavailable".to_owned(),
            |center| {
                format!(
                    "glyph center Δ  ·  {:+.1},{:+.1}",
                    center.x - selected_center.x,
                    center.y - selected_center.y
                )
            },
        );
        self.draw_text_with_scroll(
            scene,
            &ink_center,
            x + 11.0,
            y + 140.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(255, 220, 120),
            Wrap::None,
            Scroll::default(),
        );
        let motion = self.inspector_motion_summary(&selected.identity, self.animation_now());
        self.draw_text_with_scroll(
            scene,
            &motion,
            x + 11.0,
            y + 162.0,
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
            y + 184.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let comparison_label = comparison.as_ref().map_or_else(
            || {
                if self.inspector_compare_anchor.is_some() {
                    "A→B  ·  reference view unavailable".to_owned()
                } else {
                    "A→B  ·  pin a reference to compare centers".to_owned()
                }
            },
            |anchor| {
                let anchor_center =
                    anchor_visual_center.unwrap_or_else(|| inspector_paint_center(anchor));
                let delta = Point::new(
                    selected_visual_center.x - anchor_center.x,
                    selected_visual_center.y - anchor_center.y,
                );
                format!(
                    "A→B {center_kind} center Δ  {:+.1}, {:+.1} px",
                    delta.x, delta.y
                )
            },
        );
        self.draw_text_with_scroll(
            scene,
            &comparison_label,
            x + 11.0,
            y + 206.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(139, 231, 214),
            Wrap::None,
            Scroll::default(),
        );
        if let Some(accessibility) = &selected.accessibility {
            self.draw_text_with_scroll(
                scene,
                accessibility,
                x + 11.0,
                y + 228.0,
                width - 22.0,
                18.0,
                10.0,
                Color::from_rgb8(255, 176, 116),
                Wrap::None,
                Scroll::default(),
            );
        }
    }
}
