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
    )
}

pub fn audit_text_contrast(
    image: &image::RgbaImage,
    report: &HeadlessMeasurementReport,
    min_ratio: f64,
) -> ContrastAuditReport {
    let img_w = image.width();
    let img_h = image.height();
    let scale = if report.scale_factor.is_finite() && report.scale_factor > 0.0 {
        f64::from(report.scale_factor)
    } else {
        1.0
    };
    let mut checked_texts = 0usize;
    let mut min_observed: Option<f64> = None;
    let mut issues = Vec::new();

    for node in &report.nodes {
        if !is_text_kind(&node.kind) {
            continue;
        }
        let Some(label) = node.label.as_ref().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Some(geom) = node.geometry else {
            continue;
        };
        if !(geom.bounds[2] >= 2.0 && geom.bounds[3] >= 2.0) {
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

        // Estimate background from the outer corners / top-left pixel of the
        // node box, then find the pixel with maximum luminance contrast inside
        // the box (the glyph ink).
        let bg_px = image.get_pixel(x0, y0).0;
        let bg = [bg_px[0], bg_px[1], bg_px[2]];
        let mut best_ratio = 1.0_f64;
        for py in y0..y1 {
            for px in x0..x1 {
                let p = image.get_pixel(px, py).0;
                let ratio = contrast_ratio(bg, [p[0], p[1], p[2]]);
                if ratio > best_ratio {
                    best_ratio = ratio;
                }
            }
        }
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
}
