//! REQ-746: Visual and layout audit helpers for media ink presence, ScrollView
//! dead-space truncation, and selection / IME underline contrast.

use ame_ui::app::Viewport;
use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness, contrast_ratio};
use ame_ui::theme::Theme;
use serde_json::json;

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
