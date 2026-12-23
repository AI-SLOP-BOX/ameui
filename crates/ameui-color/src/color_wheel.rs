//! Color space conversions (sRGB/HSV/HSL), picker mapping & WCAG contrast (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn normalize_hue(h_deg: f32) -> f32 {
    if h_deg.is_finite() {
        h_deg.rem_euclid(360.0)
    } else {
        0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl From<RgbColor> for vello::peniko::Color {
    fn from(color: RgbColor) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for RgbColor {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HsvColor {
    pub h_deg: f32,
    pub s: f32,
    pub v: f32,
}

impl RgbColor {
    pub fn new(r: f32, g: f32, b: f32) -> Self {
        Self {
            r: clamp_unit(r),
            g: clamp_unit(g),
            b: clamp_unit(b),
        }
    }

    pub fn from_u8(r: u8, g: u8, b: u8) -> Self {
        Self::new(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        )
    }

    /// Converts this opaque RGB color into [`vello::peniko::Color`].
    pub fn to_peniko(self) -> vello::peniko::Color {
        let [r, g, b] = self.to_u8();
        vello::peniko::Color::from_rgba8(r, g, b, 255)
    }

    /// Creates an [`RgbColor`] from [`vello::peniko::Color`] (dropping alpha).
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::from_u8(c.r, c.g, c.b)
    }

    pub fn to_u8(self) -> [u8; 3] {
        [
            (clamp_unit(self.r) * 255.0).round() as u8,
            (clamp_unit(self.g) * 255.0).round() as u8,
            (clamp_unit(self.b) * 255.0).round() as u8,
        ]
    }

    pub fn to_hsv(self) -> HsvColor {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let d = max - min;
        let h = if d <= 1e-6 {
            0.0
        } else if (max - self.r).abs() <= 1e-6 {
            60.0 * (((self.g - self.b) / d).rem_euclid(6.0))
        } else if (max - self.g).abs() <= 1e-6 {
            60.0 * ((self.b - self.r) / d + 2.0)
        } else {
            60.0 * ((self.r - self.g) / d + 4.0)
        };
        let s = if max <= 1e-6 { 0.0 } else { d / max };
        HsvColor {
            h_deg: h,
            s,
            v: max,
        }
    }

    /// WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f32 {
        fn lin(c: f32) -> f32 {
            let c = clamp_unit(c);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }
}

impl HsvColor {
    pub fn to_rgb(self) -> RgbColor {
        let h = normalize_hue(self.h_deg);
        let s = clamp_unit(self.s);
        let v = clamp_unit(self.v);
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = match (h / 60.0).floor() as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        RgbColor::new(r1 + m, g1 + m, b1 + m)
    }
}

/// Computes WCAG 2.1 contrast ratio (`[1.0, 21.0]`).
pub fn contrast_ratio(a: RgbColor, b: RgbColor) -> f32 {
    let la = a.relative_luminance();
    let lb = b.relative_luminance();
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks black or white foreground for maximum WCAG readability over `bg`.
pub fn best_readable_foreground(bg: RgbColor) -> RgbColor {
    let black = RgbColor::new(0.0, 0.0, 0.0);
    let white = RgbColor::new(1.0, 1.0, 1.0);
    if contrast_ratio(bg, white) >= contrast_ratio(bg, black) {
        white
    } else {
        black
    }
}

/// Maps normalized `(x, y)` in `[0, 1]^2` inside a saturation-value picker square to `HsvColor`.
pub fn sv_square_to_hsv(hue_deg: f32, x_norm: f32, y_norm: f32) -> HsvColor {
    HsvColor {
        h_deg: normalize_hue(hue_deg),
        s: clamp_unit(x_norm),
        v: clamp_unit(1.0 - y_norm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_roundtrip_and_wcag_contrast_hold() {
        let orig = RgbColor::from_u8(59, 130, 246);
        let back = orig.to_hsv().to_rgb();
        assert!((orig.r - back.r).abs() < 1e-4);
        assert!((orig.g - back.g).abs() < 1e-4);
        assert!((orig.b - back.b).abs() < 1e-4);

        let dark_bg = RgbColor::from_u8(18, 18, 22);
        let fg = best_readable_foreground(dark_bg);
        assert_eq!(fg.to_u8(), [255, 255, 255]);
        assert!(contrast_ratio(dark_bg, fg) > 15.0);
    }

    #[test]
    fn non_finite_color_inputs_sanitize_to_zero() {
        let rgb = RgbColor::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
        assert_eq!(rgb.to_u8(), [0, 0, 0]);
        assert_eq!(rgb.relative_luminance(), 0.0);

        let hsv = sv_square_to_hsv(f32::INFINITY, f32::NAN, f32::NEG_INFINITY);
        assert_eq!(hsv.h_deg, 0.0);
        assert_eq!(hsv.s, 0.0);
        assert_eq!(hsv.v, 0.0);

        let back = HsvColor {
            h_deg: f32::NAN,
            s: f32::INFINITY,
            v: f32::NAN,
        }
        .to_rgb();
        assert_eq!(back.to_u8(), [0, 0, 0]);
    }
}
