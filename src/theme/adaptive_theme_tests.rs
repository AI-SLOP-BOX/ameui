use super::*;

#[test]
fn adaptive_accent_picks_dominant_color_and_readable_foreground() {
    let mut rgba = Vec::new();
    for _ in 0..16 {
        rgba.extend_from_slice(&[240, 220, 40, 255]);
    }
    let themed = Theme::dark().with_adaptive_accent_from_rgba(&rgba);
    assert_eq!(themed.accent, Color::from_rgb8(240, 220, 40));
    assert_eq!(themed.accent_text, Color::from_rgb8(0, 0, 0));
}

#[test]
fn color_from_json_rejects_out_of_range_channels() {
    assert_eq!(
        color_from_json(&serde_json::json!([10, 20, 30, 255])),
        Some(Color::from_rgba8(10, 20, 30, 255))
    );
    assert_eq!(color_from_json(&serde_json::json!([256, 0, 0, 255])), None);
    assert_eq!(color_from_json(&serde_json::json!([0, 300, 0, 255])), None);
    assert_eq!(color_from_json(&serde_json::json!([0, 0, 999, 255])), None);
    assert_eq!(color_from_json(&serde_json::json!([0, 0, 0, 256])), None);
}
