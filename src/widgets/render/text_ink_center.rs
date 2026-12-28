//! Text-origin correction from measured glyph ink centroid.

/// Correct a text origin using the glyph ink centroid measured by
/// `TextRasterMeasurement::ink_center_delta_px`.
///
/// Layout boxes center the *advance box*, but glyph ink sits above/below it
/// depending on the script (CJK glyphs fill the em box differently from Latin
/// caps). Subtracting the measured delta makes the visible ink, not the
/// invisible advance box, sit at the center of its parent.
pub(crate) use super::text::snap_to_physical_pixel;

pub(crate) fn ink_centered_origin(
    origin: [f32; 2],
    ink_center_delta_px: Option<[f32; 2]>,
    scale_factor: f32,
) -> [f32; 2] {
    let Some([dx, dy]) = ink_center_delta_px else {
        return origin;
    };
    if !dx.is_finite() || !dy.is_finite() || !scale_factor.is_finite() || scale_factor <= 0.0 {
        return origin;
    }
    [
        snap_to_physical_pixel(origin[0] - dx / scale_factor, scale_factor),
        snap_to_physical_pixel(origin[1] - dy / scale_factor, scale_factor),
    ]
}

#[cfg(test)]
mod real_ink_center_tests {
    use super::*;

    #[test]
    fn paint_path_uses_measured_ink_to_center_a_label() {
        let mut renderer = crate::widgets::WidgetRenderer::new();
        renderer.set_text_ink_centering(true);
        let delta = renderer
            .text_ink_center_delta("Japan 日本", 14.0, 220.0, 40.0)
            .expect("real glyph ink");
        assert!(delta.iter().all(|value| value.is_finite()));
        let corrected = ink_centered_origin([12.0, 8.0], Some(delta), 1.0);
        assert!(corrected.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn mixed_emoji_and_cjk_horizontal_ink_delta_uses_bbox_midpoint_not_mass_centroid() {
        let mut renderer = crate::widgets::WidgetRenderer::new();
        if renderer
            .text_ink_center_delta("👍", 14.0, 40.0, 40.0)
            .is_none()
        {
            eprintln!("skipping emoji ink delta test: no emoji font available on this host");
            return;
        }
        let label = "🚀 送信ボタン";
        let (tw, th) = renderer.measure_text(label, 14.0);
        let delta = renderer
            .text_ink_center_delta(label, 14.0, tw + 2.0, th + 2.0)
            .expect("emoji + CJK ink");
        assert!(
            delta[0].abs() <= 4.0,
            "horizontal ink center delta must not be skewed by dense leading emoji, got {delta:?}"
        );
    }
}
