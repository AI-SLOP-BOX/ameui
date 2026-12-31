use super::HeadlessMeasurementReport;

/// WCAG 2.1 contrast audit result for one rendered text node.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TextContrastIssue {
    pub node: super::ViewId,
    pub label: String,
    pub contrast_ratio: f64,
    pub required_ratio: f64,
    pub bounds_px: [u32; 4],
}

/// Summary of rendered text contrast across a measurement frame.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ContrastAuditReport {
    pub checked_texts: usize,
    pub low_contrast_count: usize,
    pub min_contrast_ratio: Option<f64>,
    pub issues: Vec<TextContrastIssue>,
}

fn srgb_channel_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * srgb_channel_to_linear(rgb[0])
        + 0.7152 * srgb_channel_to_linear(rgb[1])
        + 0.0722 * srgb_channel_to_linear(rgb[2])
}

pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

fn is_text_kind(kind: &str) -> bool {
    matches!(
        kind,
        "text"
            | "selectable_text"
            | "title"
            | "caption"
            | "text_sized"
            | "text_weighted"
            | "button"
            | "checkbox"
            | "switch"
            | "radio"
            | "badge"
            | "text_field"
            | "text_area"
    )
}

fn overlay_hex_alpha(hex: &str) -> Option<f32> {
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

fn is_opaque_occluder(node: &crate::view::ViewNode) -> bool {
    match &node.kind {
        crate::view::ViewKind::Card => true,
        crate::view::ViewKind::CardStyled {
            background_color: Some(bg),
            ..
        } => overlay_hex_alpha(bg).is_some_and(|a| a >= 0.90),
        crate::view::ViewKind::Material { spec } => spec.tint.is_some_and(|t| t[3] >= 0.90),
        _ => false,
    }
}

fn collect_opaque_rects(
    node: &crate::view::ViewNode,
    geom_map: &std::collections::HashMap<super::ViewId, [f32; 4]>,
    out: &mut Vec<[f32; 4]>,
) {
    if is_opaque_occluder(node)
        && let Some(&bounds) = geom_map.get(&node.id)
        && bounds[2] > 0.0
        && bounds[3] > 0.0
    {
        out.push(bounds);
    }
    for child in &node.children {
        collect_opaque_rects(child, geom_map, out);
    }
}

fn rect_contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    const EPS: f32 = 0.5;
    inner[0] >= outer[0] - EPS
        && inner[1] >= outer[1] - EPS
        && inner[0] + inner[2] <= outer[0] + outer[2] + EPS
        && inner[1] + inner[3] <= outer[1] + outer[3] + EPS
}

fn mark_occluded_in_subtree(
    node: &crate::view::ViewNode,
    geom_map: &std::collections::HashMap<super::ViewId, [f32; 4]>,
    occluders: &[[f32; 4]],
    out: &mut std::collections::HashSet<super::ViewId>,
) {
    if let Some(&bounds) = geom_map.get(&node.id)
        && bounds[2] > 0.0
        && bounds[3] > 0.0
        && occluders.iter().any(|&rect| rect_contains(rect, bounds))
    {
        out.insert(node.id);
    }
    for child in &node.children {
        mark_occluded_in_subtree(child, geom_map, occluders, out);
    }
}

fn collect_overlay_occlusions(
    node: &crate::view::ViewNode,
    geom_map: &std::collections::HashMap<super::ViewId, [f32; 4]>,
    out: &mut std::collections::HashSet<super::ViewId>,
) {
    if matches!(node.kind, crate::view::ViewKind::Overlay { .. }) && node.children.len() == 2 {
        let mut occluders = Vec::new();
        collect_opaque_rects(&node.children[1], geom_map, &mut occluders);
        if !occluders.is_empty() {
            mark_occluded_in_subtree(&node.children[0], geom_map, &occluders, out);
        }
    }
    if matches!(node.kind, crate::view::ViewKind::ZStack) {
        for (index, child) in node.children.iter().enumerate() {
            let mut occluders = Vec::new();
            for later in &node.children[index + 1..] {
                collect_opaque_rects(later, geom_map, &mut occluders);
            }
            if !occluders.is_empty() {
                mark_occluded_in_subtree(child, geom_map, &occluders, out);
            }
        }
    }
    for child in &node.children {
        collect_overlay_occlusions(child, geom_map, out);
    }
}

/// Returns node IDs in `tree` that are fully covered by an opaque surface
/// (`Card`, opaque `CardStyled`, or opaque `Material`) painted in a later
/// `ViewKind::Overlay` foreground branch or a later `ViewKind::ZStack`
/// sibling (issue #595, #2712).
pub fn occluded_overlay_node_ids(
    tree: &crate::view::ViewTree,
    report: &HeadlessMeasurementReport,
) -> std::collections::HashSet<super::ViewId> {
    let geom_map: std::collections::HashMap<super::ViewId, [f32; 4]> = report
        .nodes
        .iter()
        .filter_map(|n| n.geometry.map(|g| (n.id, g.bounds)))
        .collect();
    let mut occluded = std::collections::HashSet::new();
    collect_overlay_occlusions(&tree.root, &geom_map, &mut occluded);
    occluded
}

pub fn audit_text_contrast(
    image: &image::RgbaImage,
    report: &HeadlessMeasurementReport,
    min_ratio: f64,
) -> ContrastAuditReport {
    audit_text_contrast_with_occluded(image, report, min_ratio, &std::collections::HashSet::new())
}

fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
}

/// Returns the most frequent RGB color in the inclusive-exclusive box, breaking
/// ties in row-major scan order so the result is deterministic.
fn dominant_color(image: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> [u8; 3] {
    let mut counts: std::collections::HashMap<[u8; 3], usize> = std::collections::HashMap::new();
    let mut best = [0u8; 3];
    let mut best_count = 0usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let p = image.get_pixel(px, py).0;
            let rgb = [p[0], p[1], p[2]];
            let count = counts.entry(rgb).or_insert(0);
            *count += 1;
            if *count > best_count {
                best = rgb;
                best_count = *count;
            }
        }
    }
    best
}

/// Variant of [`audit_text_contrast`] that skips nodes known to be occluded by
/// an opaque overlay or later z-order sibling (issue #595) and intersects
/// sampled bounds with `report.paint_clips` visible bounds (issue #669).
pub fn audit_text_contrast_with_occluded(
    image: &image::RgbaImage,
    report: &HeadlessMeasurementReport,
    min_ratio: f64,
    occluded: &std::collections::HashSet<super::ViewId>,
) -> ContrastAuditReport {
    let img_w = image.width();
    let img_h = image.height();
    let scale = if report.scale_factor.is_finite() && report.scale_factor > 0.0 {
        f64::from(report.scale_factor)
    } else {
        1.0
    };
    let mut clip_map: std::collections::HashMap<super::ViewId, [f32; 4]> =
        std::collections::HashMap::with_capacity(report.paint_clips.len());
    for clip in &report.paint_clips {
        clip_map
            .entry(clip.node)
            .and_modify(|existing| *existing = intersect_rect(*existing, clip.visible_bounds))
            .or_insert(clip.visible_bounds);
    }

    let mut checked_texts = 0usize;
    let mut min_observed: Option<f64> = None;
    let mut issues = Vec::new();

    for node in &report.nodes {
        if occluded.contains(&node.id) || !is_text_kind(&node.kind) {
            continue;
        }
        let is_input = matches!(node.kind.as_str(), "text_field" | "text_area");
        let label = if is_input {
            let Some(val) = node.input_text.as_ref().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            val
        } else {
            let Some(lbl) = node.label.as_ref().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            lbl
        };
        let Some(geom) = node.geometry else {
            continue;
        };
        let sampled_bounds = match clip_map.get(&node.id) {
            Some(&visible) => intersect_rect(geom.bounds, visible),
            None => geom.bounds,
        };
        if !(sampled_bounds[2] >= 2.0 && sampled_bounds[3] >= 2.0) {
            continue;
        }
        let raw_x0 = ((f64::from(sampled_bounds[0]) * scale).floor().max(0.0) as u32).min(img_w);
        let raw_y0 = ((f64::from(sampled_bounds[1]) * scale).floor().max(0.0) as u32).min(img_h);
        let raw_x1 = ((f64::from(sampled_bounds[0] + sampled_bounds[2]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_w);
        let raw_y1 = ((f64::from(sampled_bounds[1] + sampled_bounds[3]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_h);
        // For TextField / TextArea, inset past the outer border and rounded corners
        // so neither the border stroke nor the parent background is measured as text ink.
        let (x0, y0, x1, y1) = if is_input {
            let inset = (3.0 * scale).ceil().max(2.0) as u32;
            let ix0 = raw_x0.saturating_add(inset);
            let iy0 = raw_y0.saturating_add(inset);
            let ix1 = raw_x1.saturating_sub(inset);
            let iy1 = raw_y1.saturating_sub(inset);
            if ix1 > ix0 && iy1 > iy0 {
                (ix0, iy0, ix1, iy1)
            } else {
                (raw_x0, raw_y0, raw_x1, raw_y1)
            }
        } else {
            (raw_x0, raw_y0, raw_x1, raw_y1)
        };
        if x1 <= x0 || y1 <= y0 {
            continue;
        }

        // Estimate background as the most frequent color in the sampled box, so a
        // tight text bound whose top-left pixel is glyph ink still resolves the
        // background vs. ink clusters. Contrast is then judged at the 99th
        // percentile so a single stray border/corner pixel cannot satisfy the
        // threshold while actual glyph ink fails it.
        let bg = dominant_color(image, x0, y0, x1, y1);
        let mut ratios = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        for py in y0..y1 {
            for px in x0..x1 {
                let p = image.get_pixel(px, py).0;
                ratios.push(contrast_ratio(bg, [p[0], p[1], p[2]]));
            }
        }
        ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let best_ratio = ratios
            .get((ratios.len() * 99 / 100).min(ratios.len().saturating_sub(1)))
            .copied()
            .unwrap_or(1.0);
        checked_texts += 1;
        min_observed = Some(min_observed.map_or(best_ratio, |cur| cur.min(best_ratio)));
        if best_ratio + 1e-6 < min_ratio {
            issues.push(TextContrastIssue {
                node: node.id,
                label: label.clone(),
                contrast_ratio: (best_ratio * 100.0).round() / 100.0,
                required_ratio: min_ratio,
                bounds_px: [x0, y0, x1 - x0, y1 - y0],
            });
        }
    }

    ContrastAuditReport {
        checked_texts,
        low_contrast_count: issues.len(),
        min_contrast_ratio: min_observed.map(|v| (v * 100.0).round() / 100.0),
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_contrast_ratio_matches_black_on_white_and_low_contrast() {
        let bw = contrast_ratio([0, 0, 0], [255, 255, 255]);
        assert!((bw - 21.0).abs() < 0.05);

        let same = contrast_ratio([30, 34, 42], [30, 34, 42]);
        assert!((same - 1.0).abs() < 1e-6);

        let low = contrast_ratio([40, 44, 52], [58, 62, 70]);
        assert!(low < 2.0);
    }

    #[test]
    fn text_field_contrast_audits_only_when_filled_and_excludes_border() {
        use crate::testing::{HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics};
        use crate::view::ViewId;

        let mut img = image::RgbaImage::from_pixel(120, 40, image::Rgba([255, 255, 255, 255]));
        // Draw a 1px dark border around [10, 5, 100, 30] and low-contrast gray text inside
        for x in 10..110 {
            img.put_pixel(x, 5, image::Rgba([0, 0, 0, 255]));
            img.put_pixel(x, 34, image::Rgba([0, 0, 0, 255]));
        }
        for y in 5..35 {
            img.put_pixel(10, y, image::Rgba([0, 0, 0, 255]));
            img.put_pixel(109, y, image::Rgba([0, 0, 0, 255]));
        }
        // Low-contrast text in the interior
        for x in 25..60 {
            for y in 15..24 {
                img.put_pixel(x, y, image::Rgba([230, 230, 230, 255]));
            }
        }

        let make_report = |input_text: Option<&str>| HeadlessMeasurementReport {
            viewport: [120, 40],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![HeadlessNodeMeasurement {
                id: ViewId(1),
                identity: Default::default(),
                kind: "text_field".into(),
                label: None,
                input_text: input_text.map(str::to_owned),
                accessibility_name: None,
                geometry: Some(LayoutMetrics {
                    bounds: [10.0, 5.0, 100.0, 30.0],
                    center: [60.0, 20.0],
                    parent_bounds: None,
                    parent_center_delta: None,
                    alignment_reference_bounds: None,
                    alignment_center_delta: None,
                }),
                visual_bounds: Some([10.0, 5.0, 100.0, 30.0]),
                animation: None,
                animation_progress: None,
                adaptive_grid: None,
                text_baseline: None,
                paint_centered: false,
            }],
        };

        let empty_audit = audit_text_contrast(&img, &make_report(None), 4.5);
        assert_eq!(empty_audit.checked_texts, 0);

        let filled_audit = audit_text_contrast(&img, &make_report(Some("hello")), 4.5);
        assert_eq!(filled_audit.checked_texts, 1);
        assert_eq!(filled_audit.low_contrast_count, 1);
    }

    #[test]
    fn occluded_nodes_are_skipped_while_visible_low_contrast_remains_flagged() {
        use crate::testing::{HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics};
        use crate::view::ViewId;

        let img = image::RgbaImage::from_pixel(120, 40, image::Rgba([255, 255, 255, 255]));
        let report = HeadlessMeasurementReport {
            viewport: [120, 40],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![HeadlessNodeMeasurement {
                id: ViewId(7),
                identity: Default::default(),
                kind: "text".into(),
                label: Some("Hidden behind modal".into()),
                input_text: None,
                accessibility_name: None,
                geometry: Some(LayoutMetrics {
                    bounds: [10.0, 10.0, 80.0, 20.0],
                    center: [50.0, 20.0],
                    parent_bounds: None,
                    parent_center_delta: None,
                    alignment_reference_bounds: None,
                    alignment_center_delta: None,
                }),
                visual_bounds: Some([10.0, 10.0, 80.0, 20.0]),
                animation: None,
                animation_progress: None,
                adaptive_grid: None,
                text_baseline: None,
                paint_centered: false,
            }],
        };

        let unoccluded = audit_text_contrast(&img, &report, 4.5);
        assert_eq!(unoccluded.checked_texts, 1);
        assert_eq!(unoccluded.low_contrast_count, 1);

        let occluded = std::collections::HashSet::from([ViewId(7)]);
        let skipped = audit_text_contrast_with_occluded(&img, &report, 4.5, &occluded);
        assert_eq!(skipped.checked_texts, 0);
        assert_eq!(skipped.low_contrast_count, 0);
    }

    #[test]
    fn tight_text_bounds_do_not_treat_glyph_ink_as_background() {
        use crate::testing::{HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics};
        use crate::view::ViewId;

        let make_report = |bounds: [f32; 4]| HeadlessMeasurementReport {
            viewport: [120, 40],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![HeadlessNodeMeasurement {
                id: ViewId(21),
                identity: Default::default(),
                kind: "text".into(),
                label: Some("Tight".into()),
                input_text: None,
                accessibility_name: None,
                geometry: Some(LayoutMetrics {
                    bounds,
                    center: [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5],
                    parent_bounds: None,
                    parent_center_delta: None,
                    alignment_reference_bounds: None,
                    alignment_center_delta: None,
                }),
                visual_bounds: Some(bounds),
                animation: None,
                animation_progress: None,
                adaptive_grid: None,
                text_baseline: None,
                paint_centered: false,
            }],
        };

        // High-contrast ink touching the top-left corner of a tight bounds box.
        let mut img = image::RgbaImage::from_pixel(120, 40, image::Rgba([255, 255, 255, 255]));
        for x in 10..40 {
            for y in 10..22 {
                img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
            }
        }
        let high = audit_text_contrast(&img, &make_report([10.0, 10.0, 60.0, 20.0]), 4.5);
        assert_eq!(high.checked_texts, 1);
        assert_eq!(high.low_contrast_count, 0);
        assert!(high.min_contrast_ratio.unwrap() > 4.5);

        // Low-contrast ink touching the same corner must still be flagged.
        let mut low_img = image::RgbaImage::from_pixel(120, 40, image::Rgba([255, 255, 255, 255]));
        for x in 10..40 {
            for y in 10..22 {
                low_img.put_pixel(x, y, image::Rgba([230, 230, 230, 255]));
            }
        }
        let low = audit_text_contrast(&low_img, &make_report([10.0, 10.0, 60.0, 20.0]), 4.5);
        assert_eq!(low.checked_texts, 1);
        assert_eq!(low.low_contrast_count, 1);
    }

    #[test]
    fn scroll_clipped_nodes_are_skipped_and_partial_clips_sample_visible_bounds() {
        use crate::testing::{
            HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics, PaintClip,
        };
        use crate::view::ViewId;

        let mut img = image::RgbaImage::from_pixel(200, 60, image::Rgba([255, 255, 255, 255]));
        // Draw dark text only in the visible top half of node 11 ([10, 10, 80, 10]).
        for x in 20..50 {
            for y in 12..18 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let make_node = |id: u64, label: &str, bounds: [f32; 4]| HeadlessNodeMeasurement {
            id: ViewId(id),
            identity: Default::default(),
            kind: "text".into(),
            label: Some(label.into()),
            input_text: None,
            accessibility_name: None,
            geometry: Some(LayoutMetrics {
                bounds,
                center: [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5],
                parent_bounds: None,
                parent_center_delta: None,
                alignment_reference_bounds: None,
                alignment_center_delta: None,
            }),
            visual_bounds: Some(bounds),
            animation: None,
            animation_progress: None,
            adaptive_grid: None,
            text_baseline: None,
            paint_centered: false,
        };
        let report = HeadlessMeasurementReport {
            viewport: [200, 60],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![
                PaintClip {
                    node: ViewId(10),
                    bounds: [100.0, 20.0, 80.0, 20.0],
                    visible_bounds: [100.0, 20.0, 80.0, 0.0],
                },
                PaintClip {
                    node: ViewId(11),
                    bounds: [10.0, 10.0, 80.0, 20.0],
                    visible_bounds: [10.0, 10.0, 80.0, 10.0],
                },
            ],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![
                make_node(10, "Clipped row", [100.0, 20.0, 80.0, 20.0]),
                make_node(11, "Partial row", [10.0, 10.0, 80.0, 20.0]),
            ],
        };

        let audit = audit_text_contrast(&img, &report, 4.5);
        assert_eq!(audit.checked_texts, 1);
        assert_eq!(audit.low_contrast_count, 0);
    }

    #[test]
    fn single_high_contrast_pixel_does_not_mask_low_contrast_ink() {
        use crate::testing::{HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics};
        use crate::view::ViewId;

        let mut img = image::RgbaImage::from_pixel(120, 40, image::Rgba([255, 255, 255, 255]));
        for x in 20..80 {
            for y in 12..28 {
                img.put_pixel(x, y, image::Rgba([235, 235, 235, 255]));
            }
        }
        // One stray black pixel (e.g. a 1px corner/border artefact).
        img.put_pixel(20, 12, image::Rgba([0, 0, 0, 255]));

        let report = HeadlessMeasurementReport {
            viewport: [120, 40],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![HeadlessNodeMeasurement {
                id: ViewId(31),
                identity: Default::default(),
                kind: "text".into(),
                label: Some("Washed out".into()),
                input_text: None,
                accessibility_name: None,
                geometry: Some(LayoutMetrics {
                    bounds: [20.0, 12.0, 60.0, 16.0],
                    center: [50.0, 20.0],
                    parent_bounds: None,
                    parent_center_delta: None,
                    alignment_reference_bounds: None,
                    alignment_center_delta: None,
                }),
                visual_bounds: Some([20.0, 12.0, 60.0, 16.0]),
                animation: None,
                animation_progress: None,
                adaptive_grid: None,
                text_baseline: None,
                paint_centered: false,
            }],
        };
        let audit = audit_text_contrast(&img, &report, 4.5);
        assert_eq!(audit.checked_texts, 1);
        assert_eq!(audit.low_contrast_count, 1);
    }

    #[test]
    fn zstack_later_opaque_sibling_occludes_earlier_sibling() {
        use crate::testing::HeadlessMeasurementReport;
        use crate::view::{ViewKind, ViewNode, ViewTree};

        let hidden_id = crate::view::ViewId(41);
        let overlay_id = crate::view::ViewId(42);
        let tree = ViewTree {
            version: 69,
            root: ViewNode {
                id: crate::view::ViewId(40),
                identity: Default::default(),
                dependencies: Vec::new(),
                kind: ViewKind::ZStack,
                accessibility: None,
                modifiers: None,
                children: vec![
                    ViewNode {
                        id: hidden_id,
                        identity: Default::default(),
                        dependencies: Vec::new(),
                        kind: ViewKind::Text("Hidden".into()),
                        accessibility: None,
                        modifiers: None,
                        children: Vec::new(),
                    },
                    ViewNode {
                        id: overlay_id,
                        identity: Default::default(),
                        dependencies: Vec::new(),
                        kind: ViewKind::Card,
                        accessibility: None,
                        modifiers: None,
                        children: Vec::new(),
                    },
                ],
            },
        };
        let report = HeadlessMeasurementReport {
            viewport: [100, 50],
            scale_factor: 1.0,
            overflows: vec![],
            paint_clips: vec![],
            text_rasters: vec![],
            layout_quality: Default::default(),
            nodes: vec![
                super::super::HeadlessNodeMeasurement {
                    id: hidden_id,
                    identity: Default::default(),
                    kind: "text".into(),
                    label: Some("Hidden".into()),
                    input_text: None,
                    accessibility_name: None,
                    geometry: Some(super::super::LayoutMetrics {
                        bounds: [10.0, 10.0, 40.0, 20.0],
                        center: [30.0, 20.0],
                        parent_bounds: None,
                        parent_center_delta: None,
                        alignment_reference_bounds: None,
                        alignment_center_delta: None,
                    }),
                    visual_bounds: Some([10.0, 10.0, 40.0, 20.0]),
                    animation: None,
                    animation_progress: None,
                    adaptive_grid: None,
                    text_baseline: None,
                    paint_centered: false,
                },
                super::super::HeadlessNodeMeasurement {
                    id: overlay_id,
                    identity: Default::default(),
                    kind: "card".into(),
                    label: None,
                    input_text: None,
                    accessibility_name: None,
                    geometry: Some(super::super::LayoutMetrics {
                        bounds: [0.0, 0.0, 100.0, 50.0],
                        center: [50.0, 25.0],
                        parent_bounds: None,
                        parent_center_delta: None,
                        alignment_reference_bounds: None,
                        alignment_center_delta: None,
                    }),
                    visual_bounds: Some([0.0, 0.0, 100.0, 50.0]),
                    animation: None,
                    animation_progress: None,
                    adaptive_grid: None,
                    text_baseline: None,
                    paint_centered: false,
                },
            ],
        };
        let occluded = occluded_overlay_node_ids(&tree, &report);
        assert!(occluded.contains(&hidden_id));
    }
}
