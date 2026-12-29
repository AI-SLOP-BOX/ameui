//! REQ-361 — pure HDR/EDR wide-range surface color slice.
//!
//! This is the algorithm slice only: deterministic, finite-safe, side-effect
//! free helpers for a wide-range UI compositing path:
//!
//! - [`HdrColor`] holds *linear* light channels, so values above `1.0` (SDR
//!   white) survive until a presentation path compresses them.
//! - [`ToneMapper`] maps those linear values into displayable `[0, 1]` with a
//!   monotonic curve (classic Reinhard or a white-point linear clamp).
//! - [`glow_accumulate`] spreads local bloom into a pixel's neighbours.
//! - [`specular_at`] treats the cursor as a light source for a bezel/card edge
//!   highlight; the peak tracks the cursor position.
//! - [`HdrSupport`] reports whether a wide surface is available and resolves a
//!   linear color accordingly — on a non-HDR environment it always yields a
//!   valid SDR color.
//!
//! Nothing here touches a GPU surface, a texture format, Vello, widget state or
//! `.ame` DSL. Surface negotiation / compositing wiring and real-device color
//! management are still pending; today only the pins below consume these APIs.
//! The smaller scalar curve/format helpers already live in `core::color`; this
//! module is the reusable top-level color slice with full color/bloom/specular
//! state.

#![allow(dead_code)]

/// A finite 2-D pixel/light position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Converts this point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Creates a [`Point`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x as f32, point.y as f32)
    }

    /// Finite-safe Euclidean distance, computed in `f64` so even opposite
    /// `f32::MAX` corners cannot overflow to infinity. Non-finite endpoints
    /// fail closed to `f32::MAX` ("infinitely far" → no highlight/glow).
    fn distance_to(self, other: Point) -> f32 {
        if !self.is_finite() || !other.is_finite() {
            return f32::MAX;
        }
        let dx = f64::from(self.x) - f64::from(other.x);
        let dy = f64::from(self.y) - f64::from(other.y);
        (dx * dx + dy * dy).sqrt().min(f64::from(f32::MAX)) as f32
    }
}

/// A linear-light RGBA color whose channels may exceed `1.0` (SDR white).
///
/// Values are *linear*, not gamma-encoded: a wide (HDR) surface can store them
/// directly, while an SDR path must run them through a [`ToneMapper`] first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    /// Coverage in `0.0..=1.0` (alpha is never wide-range).
    pub a: f32,
}

impl From<HdrColor> for vello::peniko::Color {
    fn from(color: HdrColor) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for HdrColor {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

impl HdrColor {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Opaque color from three linear channels.
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::new(r, g, b, 1.0)
    }

    pub const fn black() -> Self {
        Self::rgb(0.0, 0.0, 0.0)
    }

    pub const fn white() -> Self {
        Self::rgb(1.0, 1.0, 1.0)
    }

    /// Opaque linear white at `intensity` (e.g. `4.0` is four times SDR white).
    pub const fn hot(intensity: f32) -> Self {
        Self::rgb(intensity, intensity, intensity)
    }

    pub fn is_finite(self) -> bool {
        self.r.is_finite() && self.g.is_finite() && self.b.is_finite() && self.a.is_finite()
    }

    /// Converts this HDR color into SDR [`vello::peniko::Color`] by sanitizing and clamping to `0.0..=1.0`.
    pub fn to_peniko(self) -> vello::peniko::Color {
        let clean = self.sanitized();
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        vello::peniko::Color::from_rgba8(c(clean.r), c(clean.g), c(clean.b), c(clean.a))
    }

    /// Creates an [`HdrColor`] from [`vello::peniko::Color`].
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::new(
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
            f32::from(c.a) / 255.0,
        )
    }

    /// Replace non-finite RGB channels with black and clamp alpha; the safe
    /// input every pure helper below operates on. NaN alpha fails opaque so a
    /// bad source can never make a UI element silently disappear.
    pub fn sanitized(self) -> Self {
        let chan = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let a = if self.a.is_nan() {
            1.0
        } else {
            self.a.clamp(0.0, 1.0)
        };
        Self::new(chan(self.r), chan(self.g), chan(self.b), a)
    }

    /// True when every channel is finite and inside the SDR display range.
    pub fn is_valid_sdr(self) -> bool {
        self.is_finite()
            && (0.0..=1.0).contains(&self.r)
            && (0.0..=1.0).contains(&self.g)
            && (0.0..=1.0).contains(&self.b)
            && (0.0..=1.0).contains(&self.a)
    }

    /// Rec. 709 relative luminance of the sanitized color (finite, >= 0).
    pub fn luminance(self) -> f32 {
        let c = self.sanitized();
        (0.2126 * c.r as f64 + 0.7152 * c.g as f64 + 0.0722 * c.b as f64) as f32
    }

    /// Finite-safe additive light accumulation (`f64` intermediate, clamped).
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, other: Self) -> Self {
        let a = self.sanitized();
        let b = other.sanitized();
        let cap = f64::from(f32::MAX);
        let sum = |x: f32, y: f32| -> f32 { (x as f64 + y as f64).min(cap) as f32 };
        Self::new(sum(a.r, b.r), sum(a.g, b.g), sum(a.b, b.b), a.a)
    }

    /// Finite-safe scalar multiply of the light channels.
    pub fn scale(self, k: f32) -> Self {
        let c = self.sanitized();
        let k = if k.is_finite() {
            k.max(0.0) as f64
        } else {
            0.0
        };
        let cap = f64::from(f32::MAX);
        Self::new(
            ((c.r as f64) * k).min(cap) as f32,
            ((c.g as f64) * k).min(cap) as f32,
            ((c.b as f64) * k).min(cap) as f32,
            c.a,
        )
    }
}

/// Curve used by a [`ToneMapper`] to compress linear light into `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToneCurve {
    /// Classic Reinhard `v / (1 + v)`: monotonic for `v >= 0`, `1.0 -> 0.5`,
    /// and `+inf -> 1.0` so no HDR value can leave SDR range.
    Reinhard,
    /// Straight linear ramp `v / white`, clamped at `1.0`. Monotonic, and
    /// distinct from Reinhard in between (a real curve choice is in use).
    Linear { white: f32 },
}

/// Finite-safe, monotonic linear → display-range tone mapper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneMapper {
    /// Linear exposure applied before the curve; non-positive/NaN → `1.0`.
    pub exposure: f32,
    pub curve: ToneCurve,
}

impl Default for ToneMapper {
    fn default() -> Self {
        Self::new()
    }
}

impl ToneMapper {
    pub const fn new() -> Self {
        Self {
            exposure: 1.0,
            curve: ToneCurve::Reinhard,
        }
    }

    pub fn with_exposure(exposure: f32) -> Self {
        Self {
            exposure: if exposure.is_finite() && exposure > 0.0 {
                exposure
            } else {
                1.0
            },
            curve: ToneCurve::Reinhard,
        }
    }

    pub const fn with_curve(curve: ToneCurve) -> Self {
        Self {
            exposure: 1.0,
            curve,
        }
    }

    /// Map one linear-light channel into `0.0..=1.0`.
    ///
    /// NaN/negative (including `-inf`) clamp to black, `+inf` saturates to the
    /// SDR ceiling; finite positives are monotonic by construction.
    pub fn map_channel(&self, value: f32) -> f32 {
        if value.is_nan() || value <= 0.0 {
            return 0.0;
        }
        if value.is_infinite() {
            return 1.0;
        }
        let exposure = if self.exposure.is_finite() && self.exposure > 0.0 {
            f64::from(self.exposure)
        } else {
            1.0
        };
        let exposed = f64::from(value) * exposure;
        if !exposed.is_finite() {
            return 1.0;
        }
        let mapped = match self.curve {
            ToneCurve::Reinhard => exposed / (1.0 + exposed),
            ToneCurve::Linear { white } => {
                let white = if white.is_finite() && white > 0.0 {
                    white as f64
                } else {
                    1.0
                };
                (exposed / white).min(1.0)
            }
        };
        (mapped as f32).clamp(0.0, 1.0)
    }

    /// Tone-map all RGB channels; alpha is copied unchanged (already in range
    /// after [`HdrColor::sanitized`]).
    pub fn map(&self, color: HdrColor) -> HdrColor {
        let c = color.sanitized();
        HdrColor::new(
            self.map_channel(c.r),
            self.map_channel(c.g),
            self.map_channel(c.b),
            c.a,
        )
    }

    /// Map to 8-bit sRGB range bytes. This is the shape an SDR surface needs.
    pub fn to_sdr8(&self, color: HdrColor) -> [u8; 4] {
        let c = self.map(color);
        let srgb_byte = |v: f32| -> u8 {
            let lin = v.clamp(0.0, 1.0);
            let enc = if lin <= 0.003_130_8 {
                12.92 * lin
            } else {
                1.055 * lin.powf(1.0 / 2.4) - 0.055
            };
            (enc.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        let alpha_byte = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
        [
            srgb_byte(c.r),
            srgb_byte(c.g),
            srgb_byte(c.b),
            alpha_byte(c.a),
        ]
    }
}

/// Add a neighbour-averaged bloom contribution to every pixel.
///
/// `pixels` is a row-major `width x height` image; `radius` is the Chebyshev
/// neighbourhood size (0 means self only) and `strength` scales the added
/// glow. The result is the original color plus `strength` times the average of
/// sanitized neighbours, so a single hot pixel lights the pixels around it.
/// All arithmetic is `f64` and clamped, so the output is finite even for NaN /
/// infinity inputs. Too-short buffers or empty dimensions return an empty vec.
pub fn glow_accumulate(
    pixels: &[HdrColor],
    width: usize,
    height: usize,
    radius: usize,
    strength: f32,
) -> Vec<HdrColor> {
    let count = width.saturating_mul(height);
    if width == 0 || height == 0 || pixels.len() < count {
        return Vec::new();
    }
    let strength = if strength.is_finite() {
        strength.max(0.0) as f64
    } else {
        0.0
    };
    if strength == 0.0 {
        return pixels[..count].iter().map(|p| p.sanitized()).collect();
    }
    let cap = f64::from(f32::MAX);
    let radius = radius.min(width.max(height));

    (0..count)
        .map(|i| {
            let base = pixels[i].sanitized();
            if strength == 0.0 || radius == 0 {
                let self_glow = base.scale(strength as f32);
                return base.add(self_glow);
            }
            let x = i % width;
            let y = i / width;
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(width - 1);
            let y0 = y.saturating_sub(radius);
            let y1 = (y + radius).min(height - 1);
            let mut sum = [0.0_f64; 3];
            let mut n = 0_usize;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    let p = pixels[yy * width + xx].sanitized();
                    sum[0] += p.r as f64;
                    sum[1] += p.g as f64;
                    sum[2] += p.b as f64;
                    n += 1;
                }
            }
            let inv = strength / n as f64;
            HdrColor::new(
                ((base.r as f64) + sum[0] * inv).min(cap) as f32,
                ((base.g as f64) + sum[1] * inv).min(cap) as f32,
                ((base.b as f64) + sum[2] * inv).min(cap) as f32,
                base.a,
            )
        })
        .collect()
}

/// Declarative profile for a cursor-driven specular highlight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Specular {
    /// Falloff radius in pixels; <= 0 / non-finite disables the highlight.
    pub radius: f32,
    /// Peak intensity at the cursor (clamped to >= 0).
    pub strength: f32,
    /// Falloff exponent; higher values make a tighter, glossier spot.
    pub tightness: f32,
}

impl Specular {
    pub const fn new(radius: f32, strength: f32) -> Self {
        Self {
            radius,
            strength,
            tightness: 2.0,
        }
    }

    /// Explicit gloss exponent (NaN / negative → `1.0`).
    pub fn with_tightness(mut self, tightness: f32) -> Self {
        self.tightness = if tightness.is_finite() && tightness > 0.0 {
            tightness
        } else {
            1.0
        };
        self
    }

    /// Highlight weight at `point` for a light at `cursor`, in `0..=strength`.
    pub fn intensity_at(&self, cursor: Point, point: Point) -> f32 {
        let radius = self.radius;
        let strength = self.strength;
        if !radius.is_finite() || radius <= 0.0 || !strength.is_finite() || strength <= 0.0 {
            return 0.0;
        }
        let distance = cursor.distance_to(point);
        if !distance.is_finite() || distance >= radius {
            return 0.0;
        }
        let t = distance / radius;
        let smooth = t * t * (3.0 - 2.0 * t);
        let weight = (1.0 - smooth).max(0.0);
        let tightness = if self.tightness.is_finite() && self.tightness > 0.0 {
            self.tightness
        } else {
            1.0
        };
        (strength * weight.powf(tightness)).clamp(0.0, strength)
    }

    /// Add a tinted specular highlight to a base color.
    pub fn highlight_color(
        &self,
        cursor: Point,
        point: Point,
        base: HdrColor,
        tint: HdrColor,
    ) -> HdrColor {
        let k = self.intensity_at(cursor, point);
        base.add(tint.scale(k))
    }
}

impl Default for Specular {
    fn default() -> Self {
        Self::new(64.0, 1.0)
    }
}

/// Cursor-as-light-source specular intensity with the default gloss profile.
///
/// Peak (`1.0`) sits exactly on the cursor and falls to `0.0` at the radius, so
/// moving the cursor moves the highlight. Non-finite positions fail closed.
pub fn specular_at(cursor: Point, point: Point) -> f32 {
    Specular::default().intensity_at(cursor, point)
}

/// What the current environment can display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HdrSupport {
    /// A wide-range surface is available; `peak_luminance` is the display's
    /// reported brightness headroom (finite, > 0 after sanitizing).
    Hdr { peak_luminance: f32 },
    /// No wide surface (SDR display, remote desktop, capture path, ...).
    Sdr,
}

impl HdrSupport {
    pub const fn hdr(peak_luminance: f32) -> Self {
        Self::Hdr { peak_luminance }
    }

    pub const fn sdr() -> Self {
        Self::Sdr
    }

    pub fn is_hdr(self) -> bool {
        matches!(self, Self::Hdr { .. })
    }

    /// Sanitized headroom for an HDR environment, else `1.0` (SDR white).
    pub fn peak_luminance(self) -> f32 {
        match self {
            Self::Hdr { peak_luminance } if peak_luminance.is_finite() && peak_luminance > 0.0 => {
                peak_luminance
            }
            _ => 1.0,
        }
    }

    /// Resolve a linear color for this environment.
    ///
    /// An HDR path keeps the wide (possibly > 1) values; an SDR path tone-maps
    /// them, which is the fallback that always yields a valid SDR color.
    pub fn resolve(self, linear: HdrColor, mapper: &ToneMapper) -> HdrColor {
        let linear = linear.sanitized();
        match self {
            Self::Hdr { .. } => linear,
            Self::Sdr => mapper.map(linear),
        }
    }

    /// Resolve straight to SDR bytes (useful for the fallback path).
    pub fn to_sdr8(self, linear: HdrColor, mapper: &ToneMapper) -> [u8; 4] {
        mapper.to_sdr8(linear.sanitized())
    }
}

/// Compose base light + accumulated bloom + specular, then resolve for the
/// environment. The single entry point a compositing pass would call.
pub fn composite(
    support: HdrSupport,
    mapper: &ToneMapper,
    base: HdrColor,
    bloom: HdrColor,
    specular: HdrColor,
) -> HdrColor {
    let linear = base.add(bloom).add(specular);
    support.resolve(linear, mapper)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    #[test]
    fn tone_map_is_monotonic_and_finite_safe() {
        for curve in [ToneCurve::Reinhard, ToneCurve::Linear { white: 2.0 }] {
            let mapper = ToneMapper::with_curve(curve);
            let mut prev = 0.0;
            for sample in [
                0.0_f32,
                0.01,
                0.25,
                0.5,
                1.0,
                2.0,
                8.0,
                1_000.0,
                f32::MAX,
                f32::INFINITY,
            ] {
                let mapped = mapper.map_channel(sample);
                assert!(mapped.is_finite(), "{sample} must map finite");
                assert!((0.0..=1.0).contains(&mapped), "{sample} must map in [0,1]");
                assert!(mapped >= prev, "{curve:?} must be monotonic at {sample}");
                prev = mapped;
            }
            assert_eq!(mapper.map_channel(f32::NAN), 0.0);
            assert_eq!(mapper.map_channel(-3.0), 0.0);
            assert_eq!(mapper.map_channel(f32::NEG_INFINITY), 0.0);
            assert_eq!(mapper.map_channel(f32::INFINITY), 1.0);
            let hostile = ToneMapper {
                exposure: f32::INFINITY,
                curve: ToneCurve::Reinhard,
            };
            let out = hostile.map_channel(1.0);
            assert!(out.is_finite() && (0.0..=1.0).contains(&out));
        }

        // A real curve choice: Reinhard and white-point linear differ away
        // from the crossing point (v = 1.0 for white = 2.0).
        let reinhard = ToneMapper::new().map_channel(2.0);
        let linear = ToneMapper::with_curve(ToneCurve::Linear { white: 2.0 }).map_channel(2.0);
        assert!(
            (reinhard - linear).abs() > 0.1,
            "curves must be discriminating"
        );
        assert!((ToneMapper::new().map_channel(1.0) - 0.5).abs() < EPS);
    }

    #[test]
    fn glow_spreads_to_neighbors() {
        let width = 5;
        let height = 5;
        let mut pixels = vec![HdrColor::black(); width * height];
        pixels[2 * width + 2] = HdrColor::hot(8.0);

        let glow = glow_accumulate(&pixels, width, height, 1, 1.0);
        assert_eq!(glow.len(), pixels.len());

        // The center keeps its energy and immediately adjacent pixels light up.
        assert!(glow[2 * width + 2].r >= pixels[2 * width + 2].r - EPS);
        for idx in [2 * width + 1, 2 * width + 3, width + 2, 3 * width + 2] {
            assert!(glow[idx].r > EPS, "adjacent pixel {idx} must receive glow");
            assert!(glow[idx].is_finite());
        }
        // A corner two cells away is outside the 1-pixel neighbourhood.
        assert!(glow[0].r < EPS, "remote pixels must stay dark");

        // A wider radius reaches further than a narrow one.
        let wide = glow_accumulate(&pixels, width, height, 2, 1.0);
        assert!(
            wide[2 * width].r > glow[2 * width].r,
            "radius must widen bloom"
        );

        // Invalid geometry and NaN sources fail closed but stay finite.
        assert!(glow_accumulate(&pixels, 0, height, 1, 1.0).is_empty());
        assert!(glow_accumulate(&pixels[..3], width, height, 1, 1.0).is_empty());
        let mut poisoned = pixels.clone();
        poisoned[0] = HdrColor::new(f32::NAN, f32::INFINITY, -1.0, f32::NAN);
        let safe = glow_accumulate(&poisoned, width, height, 1, 1.0);
        assert!(
            safe.iter().all(|p| p.is_finite()),
            "glow must be finite-safe"
        );
    }

    #[test]
    fn non_hdr_environment_falls_back_to_valid_sdr_color() {
        let hdr = HdrSupport::hdr(8.0);
        let sdr = HdrSupport::sdr();
        let linear = HdrColor::hot(6.0);
        let mapper = ToneMapper::new();

        assert!(hdr.is_hdr());
        assert!(!sdr.is_hdr());
        let wide = hdr.resolve(linear, &mapper);
        assert!(wide.r > 1.0, "HDR path must preserve wide-range light");

        let fallback = sdr.resolve(linear, &mapper);
        assert!(
            fallback.is_valid_sdr(),
            "fallback must be a valid SDR color"
        );
        assert!(fallback.r <= 1.0);
        assert!(
            (fallback.r - mapper.map_channel(6.0)).abs() < EPS,
            "SDR fallback must use the tone mapper"
        );
        let bytes = sdr.to_sdr8(linear, &mapper);
        assert_eq!(bytes[3], 255, "fallback must stay opaque");
        assert!(bytes[0] > 0, "fallback must not collapse to black");
        assert!(
            bytes[0] < 255,
            "fallback must be tone-mapped, not clipped white"
        );
    }

    #[test]
    fn specular_peak_tracks_cursor() {
        let cursor = Point::new(10.0, 10.0);
        let here = specular_at(cursor, Point::new(10.0, 10.0));
        let near = specular_at(cursor, Point::new(14.0, 10.0));
        let far = specular_at(cursor, Point::new(100.0, 100.0));
        assert!((here - 1.0).abs() < EPS, "peak at cursor");
        assert!(near > 0.0 && near < here, "falls off with distance");
        assert_eq!(far, 0.0, "zero beyond the radius");

        let moved = Point::new(100.0, 100.0);
        assert!(specular_at(moved, Point::new(100.0, 100.0)) > 0.0);
        assert_eq!(specular_at(moved, Point::new(10.0, 10.0)), 0.0);

        assert_eq!(
            specular_at(Point::new(f32::NAN, 0.0), Point::new(0.0, 0.0)),
            0.0
        );

        // Same radius/strength, tighter gloss: smaller off-center response.
        let sample = Point::new(14.0, 10.0);
        let soft = Specular::new(64.0, 1.0);
        let tight = Specular::new(64.0, 1.0).with_tightness(4.0);
        assert!(tight.intensity_at(cursor, sample) < soft.intensity_at(cursor, sample));
    }

    #[test]
    fn composite_resolves_wide_or_sdr_and_stays_finite() {
        let base = HdrColor::rgb(0.8, 0.4, 0.2);
        let bloom = HdrColor::hot(1.5);
        let spec = Specular::default().highlight_color(
            Point::new(2.0, 2.0),
            Point::new(2.0, 2.0),
            HdrColor::black(),
            HdrColor::white(),
        );
        let mapper = ToneMapper::with_exposure(1.0);
        let wide = composite(HdrSupport::hdr(4.0), &mapper, base, bloom, spec);
        let sdr = composite(HdrSupport::sdr(), &mapper, base, bloom, spec);
        assert!(wide.is_finite() && wide.r > 1.0);
        assert!(sdr.is_valid_sdr(), "composite fallback must be valid SDR");

        let poisoned = composite(
            HdrSupport::sdr(),
            &mapper,
            HdrColor::new(f32::NAN, f32::INFINITY, -2.0, f32::NAN),
            HdrColor::hot(f32::INFINITY),
            HdrColor::black(),
        );
        assert!(poisoned.is_valid_sdr(), "poisoned input must still resolve");
    }
}

#[cfg(test)]
mod sdr8_transfer_tests {
    use super::*;

    #[test]
    fn sdr_fallback_maps_once_and_applies_srgb_transfer() {
        let m = ToneMapper::default();
        let c = HdrColor::white();
        assert_eq!(HdrSupport::sdr().to_sdr8(c, &m), m.to_sdr8(c));
        let lin = ToneMapper::with_curve(ToneCurve::Linear { white: 1.0 });
        assert_eq!(lin.to_sdr8(HdrColor::hot(0.5)), [188, 188, 188, 255]);
    }
}
