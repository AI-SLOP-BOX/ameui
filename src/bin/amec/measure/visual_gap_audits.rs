//! REQ-746 & REQ-748: Visual and layout audit helpers for media ink presence,
//! ScrollView dead-space truncation, selection / IME underline contrast,
//! ellipsis truncation, unexpected multiline wrapping, and modal occlusion.

use ame_ui::app::Viewport;
use ame_ui::lang::MaterialKind;
use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness, contrast_ratio};
use ame_ui::theme::Theme;
use ame_ui::view::{TextOverflow, ViewId, ViewKind, ViewNode, ViewTree};
use serde_json::json;
use std::collections::HashMap;

/// Check each rendered `svg` and `asset_image` node inside `report` for at least
/// one pixel that differs from the sampled corner background color.
pub(super) fn audit_media_ink(
    image: &image::RgbaImage,
    report: &HeadlessMeasurementReport,
) -> serde_json::Value {
    let img_w = image.width();
    let img_h = image.height();
    let scale = if report.scale_factor.is_finite() && report.scale_factor > 0.0 {
        f64::from(report.scale_factor)
    } else {
        1.0
    };
    let mut checked_media = 0usize;
    let mut issues = Vec::new();

    for node in &report.nodes {
        if !matches!(node.kind.as_str(), "svg" | "asset_image") {
            continue;
        }
        let Some(geom) = node.geometry else {
            continue;
        };
        if geom.bounds[2] < 1.0 || geom.bounds[3] < 1.0 {
            continue;
        }
        let x0 = ((f64::from(geom.bounds[0]) * scale).floor().max(0.0) as u32).min(img_w);
        let y0 = ((f64::from(geom.bounds[1]) * scale).floor().max(0.0) as u32).min(img_h);
        let x1 = ((f64::from(geom.bounds[0] + geom.bounds[2]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_w);
        let y1 = ((f64::from(geom.bounds[1] + geom.bounds[3]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        checked_media += 1;

        let bg = image.get_pixel(x0, y0).0;
        let mut ink_pixels = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let p = image.get_pixel(px, py).0;
                let max_delta = (i32::from(p[0]) - i32::from(bg[0]))
                    .abs()
                    .max((i32::from(p[1]) - i32::from(bg[1])).abs())
                    .max((i32::from(p[2]) - i32::from(bg[2])).abs())
                    .max((i32::from(p[3]) - i32::from(bg[3])).abs());
                if max_delta > 8 {
                    ink_pixels += 1;
                }
            }
        }
        if ink_pixels == 0 {
            issues.push(json!({
                "node": node.id.0,
                "kind": node.kind,
                "label": node.label,
                "bounds_px": [x0, y0, x1 - x0, y1 - y0],
                "ink_pixels": 0,
            }));
        }
    }

    let blank_media_count = issues.len();
    json!({
        "kind": "media_ink",
        "checked_media": checked_media,
        "blank_media_count": blank_media_count,
        "issues": issues,
        "passed": blank_media_count == 0,
    })
}

/// Detect vertically overflowing `ScrollView` containers that leave substantial
/// unused vertical space inside their parent container.
pub(super) fn audit_scroll_dead_space(
    harness: &UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &HeadlessMeasurementReport,
    viewport: Viewport,
) -> serde_json::Value {
    let mut checked_scroll_views = 0usize;
    let mut warnings = Vec::new();

    for container in harness.scroll_containers() {
        if container.horizontal {
            continue;
        }
        checked_scroll_views += 1;
        if container.max_offset <= 1.0 {
            continue;
        }
        let node_parent_bounds = report
            .nodes
            .iter()
            .find(|node| node.identity == container.identity)
            .and_then(|node| node.geometry)
            .and_then(|geom| geom.parent_bounds);
        let parent_bottom = node_parent_bounds
            .map_or(viewport.height as f32, |pb| pb[1] + pb[3]);
        let view_bottom = container.y + container.height;
        let has_sibling_below = report.nodes.iter().any(|n| {
            n.identity != container.identity
                && n.geometry.is_some_and(|g| {
                    let same_parent = match (node_parent_bounds, g.parent_bounds) {
                        (Some(a), Some(b)) => {
                            (a[0] - b[0]).abs() < 1.0
                                && (a[1] - b[1]).abs() < 1.0
                                && (a[2] - b[2]).abs() < 1.0
                                && (a[3] - b[3]).abs() < 1.0
                        }
                        _ => false,
                    };
                    same_parent && g.bounds[1] >= view_bottom - 1.0 && g.bounds[3] >= 4.0
                })
        });
        let available_bottom = if !has_sibling_below {
            parent_bottom.max(viewport.height as f32)
        } else {
            parent_bottom
        };
        let spare_below = (available_bottom - view_bottom).max(0.0);
        if spare_below > 80.0 && spare_below > container.height.max(1.0) * 0.5 {
            warnings.push(json!({
                "bounds": [container.x, container.y, container.width, container.height],
                "max_offset": container.max_offset,
                "available_bottom": available_bottom,
                "spare_below": spare_below,
            }));
        }
    }

    let dead_space_count = warnings.len();
    json!({
        "kind": "scroll_dead_space",
        "checked_scroll_views": checked_scroll_views,
        "dead_space_count": dead_space_count,
        "warnings": warnings,
        "passed": dead_space_count == 0,
    })
}

fn composite_rgb(fg: [f32; 4], bg: [f32; 4]) -> [u8; 3] {
    let a = fg[3].clamp(0.0, 1.0);
    let to_u8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_u8(fg[0] * a + bg[0] * (1.0 - a)),
        to_u8(fg[1] * a + bg[1] * (1.0 - a)),
        to_u8(fg[2] * a + bg[2] * (1.0 - a)),
    ]
}

/// Audit WCAG contrast for text rendered over `theme.selection` (composited on
/// `theme.input_background`) and for `theme.ime_underline` against the input
/// background.
pub(super) fn audit_selection_contrast(theme: &Theme, min_ratio: f64) -> serde_json::Value {
    let input_bg = [
        theme.input_background.components[0],
        theme.input_background.components[1],
        theme.input_background.components[2],
        1.0,
    ];
    let text_rgb = composite_rgb(theme.text.components, input_bg);
    let selection_bg_effective = composite_rgb(theme.selection.components, input_bg);
    let ime_underline_rgb = composite_rgb(theme.ime_underline.components, input_bg);
    let input_bg_rgb = composite_rgb(input_bg, input_bg);

    let selection_ratio = contrast_ratio(text_rgb, selection_bg_effective);
    let ime_underline_ratio = contrast_ratio(ime_underline_rgb, input_bg_rgb);
    let round2 = |v: f64| (v * 100.0).round() / 100.0;
    let passed = selection_ratio + 1e-6 >= min_ratio && ime_underline_ratio + 1e-6 >= 3.0;

    json!({
        "kind": "selection_contrast",
        "selection_bg_effective": selection_bg_effective,
        "text_rgb": text_rgb,
        "selection_contrast_ratio": round2(selection_ratio),
        "ime_underline_contrast_ratio": round2(ime_underline_ratio),
        "required_ratio": min_ratio,
        "ime_underline_required_ratio": 3.0,
        "passed": passed,
    })
}

struct TextNodeMeta<'a> {
    text: &'a str,
    font_size: f32,
    line_height: Option<f32>,
    text_overflow: Option<TextOverflow>,
    max_lines: Option<u32>,
    is_single_line_role: bool,
}

fn collect_view_nodes<'a>(node: &'a ViewNode, map: &mut HashMap<ViewId, &'a ViewNode>) {
    map.insert(node.id, node);
    for child in &node.children {
        collect_view_nodes(child, map);
    }
}

fn extract_text_meta(node: &ViewNode) -> Option<TextNodeMeta<'_>> {
    match &node.kind {
        ViewKind::Title(text) => Some(TextNodeMeta {
            text,
            font_size: 20.0,
            line_height: None,
            text_overflow: None,
            max_lines: Some(1),
            is_single_line_role: true,
        }),
        ViewKind::Caption(text) => Some(TextNodeMeta {
            text,
            font_size: 12.0,
            line_height: None,
            text_overflow: None,
            max_lines: None,
            is_single_line_role: text.chars().count() <= 24 && !text.contains('\n'),
        }),
        ViewKind::Text(text) | ViewKind::SelectableText(text) => Some(TextNodeMeta {
            text,
            font_size: 14.0,
            line_height: None,
            text_overflow: None,
            max_lines: None,
            is_single_line_role: text.chars().count() <= 20 && !text.contains('\n'),
        }),
        ViewKind::TextSized {
            text,
            size,
            line_height,
            text_overflow,
            max_lines,
            ..
        }
        | ViewKind::TextWeighted {
            text,
            size,
            line_height,
            text_overflow,
            max_lines,
            ..
        } => {
            let single = *max_lines == Some(1)
                || (max_lines.is_none() && text.chars().count() <= 24 && !text.contains('\n'));
            Some(TextNodeMeta {
                text,
                font_size: (*size).max(1) as f32,
                line_height: line_height.map(|h| h as f32),
                text_overflow: *text_overflow,
                max_lines: *max_lines,
                is_single_line_role: single,
            })
        }
        ViewKind::Button { label, .. } => Some(TextNodeMeta {
            text: label,
            font_size: 14.0,
            line_height: None,
            text_overflow: Some(TextOverflow::Ellipsis),
            max_lines: Some(1),
            is_single_line_role: true,
        }),
        _ => None,
    }
}

fn has_ellipsis_marker(text: &str) -> bool {
    text.contains('…') || text.contains("...")
}

fn estimate_single_line_width(text: &str, font_size: f32) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| {
            if ch.is_ascii() {
                if ch.is_whitespace() { 0.30 } else { 0.56 }
            } else {
                1.0
            }
        })
        .sum();
    units * font_size
}

/// REQ-748: Detect rendered text nodes that were truncated with ellipsis (`…`
/// or `...`) or whose single-line box is strictly narrower than the label text.
pub(super) fn audit_no_ellipsis(
    tree: &ViewTree,
    report: &HeadlessMeasurementReport,
) -> serde_json::Value {
    let mut node_map = HashMap::new();
    collect_view_nodes(&tree.root, &mut node_map);
    let mut checked_nodes = 0usize;
    let mut issues = Vec::new();

    for node in &report.nodes {
        let Some(view_node) = node_map.get(&node.id) else {
            continue;
        };
        let Some(meta) = extract_text_meta(view_node) else {
            continue;
        };
        if meta.text.trim().is_empty() {
            continue;
        }
        let Some(geom) = node.geometry else {
            continue;
        };
        if geom.bounds[2] <= 0.0 || geom.bounds[3] <= 0.0 {
            continue;
        }
        checked_nodes += 1;

        let source_has_ellipsis = has_ellipsis_marker(meta.text);
        let rendered_has_ellipsis = node
            .label
            .as_deref()
            .is_some_and(|label| has_ellipsis_marker(label) && !source_has_ellipsis);
        let estimated_w = estimate_single_line_width(meta.text, meta.font_size);
        let single_line_height = geom.bounds[3] <= meta.font_size * 1.95;
        let width_truncated = matches!(meta.text_overflow, Some(TextOverflow::Ellipsis))
            || meta.max_lines == Some(1)
            || single_line_height;
        let likely_truncated = width_truncated && estimated_w > geom.bounds[2] + 4.0;

        if rendered_has_ellipsis || likely_truncated {
            issues.push(json!({
                "node": node.id.0,
                "kind": node.kind,
                "source_text": meta.text,
                "rendered_label": node.label,
                "bounds": geom.bounds,
                "estimated_width": (estimated_w * 10.0).round() / 10.0,
                "reason": if rendered_has_ellipsis { "rendered_ellipsis" } else { "narrow_single_line_box" },
            }));
        }
    }

    let ellipsis_count = issues.len();
    json!({
        "kind": "no_ellipsis",
        "checked_nodes": checked_nodes,
        "ellipsis_count": ellipsis_count,
        "issues": issues,
        "passed": ellipsis_count == 0,
    })
}

/// REQ-748: Detect single-line expected labels and buttons that unexpectedly
/// wrapped onto multiple lines.
pub(super) fn audit_unexpected_multiline(
    tree: &ViewTree,
    report: &HeadlessMeasurementReport,
    max_allowed: usize,
) -> serde_json::Value {
    let mut node_map = HashMap::new();
    collect_view_nodes(&tree.root, &mut node_map);
    let mut checked_nodes = 0usize;
    let mut issues = Vec::new();

    for node in &report.nodes {
        let Some(view_node) = node_map.get(&node.id) else {
            continue;
        };
        let Some(meta) = extract_text_meta(view_node) else {
            continue;
        };
        if !meta.is_single_line_role || meta.text.trim().is_empty() || meta.text.contains('\n') {
            continue;
        }
        let Some(geom) = node.geometry else {
            continue;
        };
        if geom.bounds[2] <= 0.0 || geom.bounds[3] <= 0.0 {
            continue;
        }
        checked_nodes += 1;

        let line_h = meta.line_height.unwrap_or(meta.font_size * 1.45);
        let threshold = (line_h * 1.65).max(meta.font_size * 2.15);
        let extra_pad = if matches!(view_node.kind, ViewKind::Button { .. }) {
            16.0
        } else {
            0.0
        };
        if geom.bounds[3] > threshold + extra_pad {
            let estimated_lines = (geom.bounds[3] / line_h.max(1.0)).round() as u32;
            issues.push(json!({
                "node": node.id.0,
                "kind": node.kind,
                "text": meta.text,
                "bounds": geom.bounds,
                "threshold_height": (threshold + extra_pad),
                "estimated_lines": estimated_lines.max(2),
            }));
        }
    }

    let multiline_count = issues.len();
    json!({
        "kind": "unexpected_multiline_labels",
        "checked_nodes": checked_nodes,
        "multiline_count": multiline_count,
        "maximum": max_allowed,
        "issues": issues,
        "passed": multiline_count <= max_allowed,
    })
}

fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

fn hex_color_alpha(hex: &str) -> Option<f32> {
    let raw = hex.trim().trim_start_matches('#');
    if !raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    match raw.len() {
        8 => u8::from_str_radix(&raw[6..8], 16)
            .ok()
            .map(|a| f32::from(a) / 255.0),
        4 => u8::from_str_radix(&raw[3..4], 16)
            .ok()
            .map(|a| f32::from(a * 17) / 255.0),
        6 | 3 => Some(1.0),
        _ => None,
    }
}

fn collect_subtree_ids(node: &ViewNode, out: &mut Vec<ViewId>) {
    out.push(node.id);
    for child in &node.children {
        collect_subtree_ids(child, out);
    }
}

fn find_overlays<'a>(node: &'a ViewNode, out: &mut Vec<&'a ViewNode>) {
    if matches!(node.kind, ViewKind::Overlay { .. }) && node.children.len() == 2 {
        out.push(node);
    }
    for child in &node.children {
        find_overlays(child, out);
    }
}

fn is_card_node(node: &ViewNode) -> bool {
    matches!(node.kind, ViewKind::Card | ViewKind::CardStyled { .. })
}

fn has_opaque_card_surface(node: &ViewNode, ancestor_material_alpha: Option<f32>) -> bool {
    if let ViewKind::CardStyled {
        background_color: Some(bg),
        ..
    } = &node.kind
        && let Some(alpha) = hex_color_alpha(bg)
        && alpha >= 0.90
    {
        return true;
    }
    if let Some(alpha) = ancestor_material_alpha {
        return alpha >= 0.85;
    }
    false
}

fn inspect_overlay_cards(
    node: &ViewNode,
    ancestor_material: Option<&ame_ui::lang::MaterialSpec>,
    geom_map: &HashMap<ViewId, [f32; 4]>,
    bg_text_rects: &[[f32; 4]],
    checked_cards: &mut usize,
    issues: &mut Vec<serde_json::Value>,
) {
    let active_material = match &node.kind {
        ViewKind::Material { spec } => Some(spec),
        _ => ancestor_material,
    };
    if is_card_node(node)
        && let Some(&card_bounds) = geom_map.get(&node.id)
    {
        *checked_cards += 1;
        let overlaps_bg_text = bg_text_rects.iter().any(|&bg| rects_overlap(card_bounds, bg));
        if overlaps_bg_text {
            let material_alpha = active_material.and_then(|spec| {
                spec.tint.map(|t| t[3]).or(
                    if matches!(spec.kind, MaterialKind::LiquidGlass) {
                        Some(0.65)
                    } else {
                        None
                    },
                )
            });
            let uses_glass_without_opaque_bg = active_material
                .is_some_and(|spec| matches!(spec.kind, MaterialKind::LiquidGlass))
                && !has_opaque_card_surface(node, material_alpha);
            if uses_glass_without_opaque_bg {
                issues.push(json!({
                    "type": "modal_backdrop_bleed",
                    "node": node.id.0,
                    "bounds": card_bounds,
                    "material_alpha": material_alpha,
                }));
            }
        }
    }
    for child in &node.children {
        inspect_overlay_cards(
            child,
            active_material,
            geom_map,
            bg_text_rects,
            checked_cards,
            issues,
        );
    }
}

fn inspect_overlay_button_alignment(
    node: &ViewNode,
    geom_map: &HashMap<ViewId, [f32; 4]>,
    alignment_issues: &mut Vec<serde_json::Value>,
) {
    let is_row = matches!(
        node.kind,
        ViewKind::HStack
            | ViewKind::Stack {
                axis: ame_ui::view::StackAxis::Horizontal,
                ..
            }
            | ViewKind::AlignedStack {
                axis: ame_ui::view::StackAxis::Horizontal,
                ..
            }
    );
    if is_row {
        let mut button_centers = Vec::new();
        for child in &node.children {
            if matches!(child.kind, ViewKind::Button { .. })
                && let Some(&b) = geom_map.get(&child.id)
            {
                button_centers.push(b[1] + b[3] * 0.5);
            }
        }
        if button_centers.len() >= 2 {
            let min_cy = button_centers.iter().copied().fold(f32::INFINITY, f32::min);
            let max_cy = button_centers
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            if max_cy - min_cy > 2.0 {
                alignment_issues.push(json!({
                    "type": "button_row_misaligned",
                    "row_node": node.id.0,
                    "button_count": button_centers.len(),
                    "vertical_delta": (max_cy - min_cy),
                }));
            }
        }
    }
    for child in &node.children {
        inspect_overlay_button_alignment(child, geom_map, alignment_issues);
    }
}

/// REQ-748: Detect translucent modal/overlay cards that overlap background
/// text without an opaque surface, and check horizontal alignment of modal
/// footer button rows.
pub(super) fn audit_modal_occlusion(
    tree: &ViewTree,
    report: &HeadlessMeasurementReport,
) -> serde_json::Value {
    let mut overlays = Vec::new();
    find_overlays(&tree.root, &mut overlays);
    let geom_map: HashMap<ViewId, [f32; 4]> = report
        .nodes
        .iter()
        .filter_map(|n| n.geometry.map(|g| (n.id, g.bounds)))
        .collect();

    let mut checked_cards = 0usize;
    let mut occlusion_issues = Vec::new();
    let mut alignment_issues = Vec::new();

    for overlay in &overlays {
        let base = &overlay.children[0];
        let foreground = &overlay.children[1];
        let mut base_ids = Vec::new();
        collect_subtree_ids(base, &mut base_ids);
        let bg_text_rects: Vec<[f32; 4]> = report
            .nodes
            .iter()
            .filter(|n| {
                base_ids.contains(&n.id)
                    && matches!(
                        n.kind.as_str(),
                        "text"
                            | "caption"
                            | "title"
                            | "text_sized"
                            | "text_weighted"
                            | "selectable_text"
                            | "button"
                    )
            })
            .filter_map(|n| n.geometry.map(|g| g.bounds))
            .filter(|b| b[2] > 0.0 && b[3] > 0.0)
            .collect();

        inspect_overlay_cards(
            foreground,
            None,
            &geom_map,
            &bg_text_rects,
            &mut checked_cards,
            &mut occlusion_issues,
        );
        inspect_overlay_button_alignment(foreground, &geom_map, &mut alignment_issues);
    }

    let occlusion_issue_count = occlusion_issues.len();
    let alignment_issue_count = alignment_issues.len();
    let mut issues = occlusion_issues;
    issues.extend(alignment_issues);

    json!({
        "kind": "modal_occlusion",
        "overlay_count": overlays.len(),
        "checked_cards": checked_cards,
        "occlusion_issue_count": occlusion_issue_count,
        "alignment_issue_count": alignment_issue_count,
        "issues": issues,
        "passed": occlusion_issue_count == 0 && alignment_issue_count == 0,
    })
}

#[cfg(test)]
mod hex_color_alpha_tests {
    use super::hex_color_alpha;

    #[test]
    fn hex_color_alpha_rejects_multibyte_and_invalid_hex() {
        assert_eq!(hex_color_alpha("#éé"), None);
        assert_eq!(hex_color_alpha("#éééé"), None);
        assert_eq!(hex_color_alpha("#あい"), None);
        assert_eq!(hex_color_alpha("#zzzzzz"), None);
        assert_eq!(hex_color_alpha("#fff"), Some(1.0));
        assert_eq!(hex_color_alpha("#ffffff"), Some(1.0));
        assert_eq!(hex_color_alpha("#ffffff80"), Some(128.0 / 255.0));
        assert_eq!(hex_color_alpha("#fff0"), Some(0.0));
    }
}
