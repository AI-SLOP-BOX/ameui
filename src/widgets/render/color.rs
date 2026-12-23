// Color conversion utilities for ColorPicker and related widgets.

pub(crate) fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = f32::from(rgb[0]) / 255.0;
    let g = f32::from(rgb[1]) / 255.0;
    let b = f32::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let saturation = if max <= 0.0 { 0.0 } else { delta / max };
    let hue = if delta <= 0.0 {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    (hue, saturation, max)
}

/// Converts hue (0–360), saturation and value (0–1) into 8-bit RGB.
pub(crate) fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [u8; 3] {
    let chroma = value * saturation;
    let hue_sector = (hue / 60.0).rem_euclid(6.0);
    let secondary = chroma * (1.0 - (hue_sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hue_sector as u32 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let channel = |channel: f32| {
        ((channel + value - chroma) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [channel(r), channel(g), channel(b)]
}

/// Linearly interpolates two sRGBA colors in 8-bit space.
pub(crate) fn lerp_color(
    a: vello::peniko::Color,
    b: vello::peniko::Color,
    t: f32,
) -> vello::peniko::Color {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let ca = a.to_rgba8();
    let cb = b.to_rgba8();
    let mix = |x: u8, y: u8| -> u8 {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    vello::peniko::Color::from_rgba8(
        mix(ca.r, cb.r),
        mix(ca.g, cb.g),
        mix(ca.b, cb.b),
        mix(ca.a, cb.a),
    )
}
