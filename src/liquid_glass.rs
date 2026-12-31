//! REQ-364 — SDF liquid glass: normal-driven backdrop refraction with a
//! composited bezel / roughness / chromatic-aberration result.
//!
//! This is the **pure algorithm slice** only. It computes *where* a host should
//! sample its backdrop texture and *how* to composite the glass rim; it never
//! touches a GPU texture, mip chain, Vello paint pass, `View` variant or `.ame`
//! DSL. A renderer feeds an SDF normal (from `crate::sdf::normal_at` when that
//! module is available, or from the finite-difference [`normal_from_sdf`]
//! helper here), calls [`refract_offset`] / [`chromatic_sample`] /
//! [`bezel_profile`] (or the [`compose`] shortcut), and samples its own scene
//! texture at the returned UVs.
//!
//! `crate::sdf::normal_at(field, x, y, eps)` returns `(f32, f32)`; feed it in
//! with `Vec2::new(nx, ny)` (which also sanitizes non-finite components). The
//! local [`normal_from_sdf`] is the standalone fallback used when that module
//! is not yet available, so this file never hard-depends on `sdf.rs`.
//!
//! Geometry is expressed in **UV units** (`0..=1` across the sampled texture),
//! so a caller with pixel-space thickness divides by the texture extent before
//! calling. Every public function is total: non-finite or out-of-range input
//! fails closed (no refraction / no bezel), never NaN or infinity.
//!
//! Residual (honest): the dedicated refraction GPU pass, mip selection, HDR/SDR
//! and color-space handling, GPU/VRAM cost measurement and the REQ-273 backdrop /
//! REQ-362 shape-fusion hookup all live in the renderer and are still pending.
//! This module pins only the finite math those call sites will consume.

/// A finite-safe 2-D vector (UV coordinate, normal or displacement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    /// The zero vector: "no displacement / no normal".
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Construct a vector. Non-finite components are replaced with `0.0` so a
    /// bad caller can never seed a NaN into downstream math.
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: if x.is_finite() { x } else { 0.0 },
            y: if y.is_finite() { y } else { 0.0 },
        }
    }

    /// True when both components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Euclidean length (finite because components are sanitized on input).
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Unit vector, or [`Vec2::ZERO`] when the input is degenerate or
    /// non-finite. Normals must not silently become NaN at flat SDF regions.
    pub fn normalized(self) -> Self {
        if !self.is_finite() {
            return Self::ZERO;
        }
        let len = self.length();
        if !len.is_finite() || len <= 1e-12 {
            return Self::ZERO;
        }
        Self {
            x: self.x / len,
            y: self.y / len,
        }
    }

    /// Component-wise scale, sanitizing non-finite or overflowing results.
    pub fn scale(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }

    /// Component-wise sum, sanitizing non-finite or overflowing results.
    pub fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    /// Component-wise difference, sanitizing non-finite or overflowing results.
    pub fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

/// Largest thickness the module accepts (a quarter of the texture). Beyond
/// this a refraction offset would smear most of the backdrop.
pub const MAX_THICKNESS: f32 = 0.25;
/// Neutral index of refraction — vacuum, i.e. no bending.
pub const MIN_IOR: f32 = 1.0;
/// Upper sanity bound for the index of refraction.
pub const MAX_IOR: f32 = 4.0;
/// Largest channel-split factor accepted by [`chromatic_sample_with`].
pub const MAX_DISPERSION: f32 = 0.5;
/// Largest bezel band width accepted by [`bezel_profile`] (UV units).
pub const MAX_BEZEL_RADIUS: f32 = 0.5;
/// Default glass parameters used by the three-argument [`chromatic_sample`].
pub const DEFAULT_IOR: f32 = 1.5;
pub const DEFAULT_THICKNESS: f32 = 0.05;
/// Finite-difference step used by [`normal_from_sdf`].
pub const DEFAULT_SDF_STEP: f32 = 1e-3;

/// Sanitize an index of refraction: non-finite becomes the neutral `1.0`, and
/// out-of-range values clamp into `1.0..=MAX_IOR`.
fn finite_ior(ior: f32) -> f32 {
    if ior.is_finite() {
        ior.clamp(MIN_IOR, MAX_IOR)
    } else {
        MIN_IOR
    }
}

/// Sanitize a non-negative, bounded magnitude. Non-finite becomes `0.0`.
fn finite_magnitude(v: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Sanitize a `0..=1` strength. Non-finite becomes `0.0`.
fn finite_unit(v: f32) -> f32 {
    finite_magnitude(v, 1.0)
}

/// Convert an `f64` spring quantity into a finite `f32`: values beyond the
/// `f32` range saturate instead of becoming an infinity/NaN that would poison
/// every later step.
fn finite_f32(v: f64) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32
    }
}

/// Clamp a sample coordinate into the addressable `0..=1` UV range. Non-finite
/// input lands at the texture center (`0.5`) so a rejected sample is harmless.
fn clamp_uv(v: Vec2) -> Vec2 {
    let x = if v.x.is_finite() {
        v.x.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let y = if v.y.is_finite() {
        v.y.clamp(0.0, 1.0)
    } else {
        0.5
    };
    Vec2::new(x, y)
}

/// Smoothstep on `0..=1`, used for the bezel falloff.
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Finite-difference surface normal of an SDF `field` at `(x, y)`.
///
/// This is the local fallback for hosts without `crate::sdf::normal_at`: the
/// outward normal is the normalized gradient of the signed distance field.
/// A flat/degenerate or non-finite gradient yields [`Vec2::ZERO`] (no
/// refraction) rather than NaN. When an SDF module already exposes a normal,
/// feed its result straight into [`refract_offset`] / [`chromatic_sample`].
/// Signed distance to an axis-aligned rounded box in UV space.
///
/// Negative inside, zero on the boundary, positive outside. Non-finite inputs
/// fail closed to a positive distance so bad coordinates never count as inside.
pub fn sd_rounded_box(point: Vec2, center: Vec2, half_size: Vec2, radius: f32) -> f32 {
    if !point.is_finite() || !center.is_finite() || !half_size.is_finite() {
        return 1.0;
    }
    let hx = half_size.x.max(0.0);
    let hy = half_size.y.max(0.0);
    let r = if radius.is_finite() {
        radius.max(0.0).min(hx.min(hy))
    } else {
        0.0
    };
    let px = (point.x - center.x).abs() - (hx - r);
    let py = (point.y - center.y).abs() - (hy - r);
    let out_x = px.max(0.0);
    let out_y = py.max(0.0);
    (out_x * out_x + out_y * out_y).sqrt() + px.max(py).min(0.0) - r
}

/// Polynomial smooth-minimum (IQ's `smin`) for gooey droplet merging.
///
/// Blends two signed distances `a` and `b` smoothly over radius `smoothness`.
/// When `smoothness <= 0.0` (or non-finite), falls back to exact `a.min(b)`.
pub fn smin_poly(a: f32, b: f32, smoothness: f32) -> f32 {
    if !a.is_finite() || !b.is_finite() {
        return 1.0;
    }
    if !smoothness.is_finite() || smoothness <= 1e-6 {
        return a.min(b);
    }
    let k = smoothness.clamp(1e-6, 0.5);
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    let mix = b * (1.0 - h) + a * h;
    mix - k * h * (1.0 - h)
}

pub fn normal_from_sdf<F>(field: F, x: f32, y: f32, step: f32) -> Vec2
where
    F: Fn(f32, f32) -> f32,
{
    let h = if step.is_finite() && step > 0.0 {
        step.clamp(1e-6, 1.0)
    } else {
        DEFAULT_SDF_STEP
    };
    let dx = (field(x + h, y) - field(x - h, y)) / (2.0 * h);
    let dy = (field(x, y + h) - field(x, y - h)) / (2.0 * h);
    Vec2::new(dx, dy).normalized()
}

/// Refraction displacement for a backdrop sample, in UV units.
///
/// Uses the thin-glass approximation: the lateral shift is proportional to the
/// surface normal's tangential direction, the glass thickness and the bend
/// `1 - 1/ior` (zero at the neutral IOR, growing with the index). The result is
/// therefore *normal-dependent*: two different SDF normals produce two
/// different sample offsets, and a zero/degenerate normal produces no offset.
pub fn refract_offset(normal: Vec2, ior: f32, thickness: f32) -> Vec2 {
    let n = normal.normalized();
    if n == Vec2::ZERO {
        return Vec2::ZERO;
    }
    let bend = 1.0 - 1.0 / finite_ior(ior);
    n.scale(bend * finite_magnitude(thickness, MAX_THICKNESS))
}

/// The three backdrop sample points produced by chromatic aberration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromaticSamples {
    /// Backdrop UV for the red channel (bends least).
    pub r: Vec2,
    /// Backdrop UV for the green channel (reference refraction).
    pub g: Vec2,
    /// Backdrop UV for the blue channel (bends most).
    pub b: Vec2,
}

impl ChromaticSamples {
    /// True when all three channels land at the same UV (no aberration).
    pub fn is_achromatic(self) -> bool {
        self.r == self.g && self.g == self.b
    }
}

/// Sample the backdrop with the module's default glass parameters. See
/// [`chromatic_sample_with`] to override IOR / thickness.
pub fn chromatic_sample(uv: Vec2, normal: Vec2, dispersion: f32) -> ChromaticSamples {
    chromatic_sample_with(uv, normal, DEFAULT_IOR, DEFAULT_THICKNESS, dispersion)
}

/// Sample the backdrop at three wavelength-dependent offsets.
///
/// Blue bends more than green, red bends less: the green offset is the base
/// refraction, red is scaled by `1 - dispersion` and blue by `1 + dispersion`.
/// With `dispersion == 0` all three channels coincide; with a non-zero
/// dispersion and a non-zero normal they are distinct. Every returned UV is
/// clamped into `0..=1` so edge pixels cannot produce an invalid sample.
pub fn chromatic_sample_with(
    uv: Vec2,
    normal: Vec2,
    ior: f32,
    thickness: f32,
    dispersion: f32,
) -> ChromaticSamples {
    let d = finite_magnitude(dispersion, MAX_DISPERSION);
    let base = refract_offset(normal, ior, thickness);
    ChromaticSamples {
        r: clamp_uv(uv.add(base.scale(1.0 - d))),
        g: clamp_uv(uv.add(base)),
        b: clamp_uv(uv.add(base.scale(1.0 + d))),
    }
}

/// Composite description of the glass rim at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BezelProfile {
    /// Rim weight: `1.0` at the SDF edge, decaying to `0.0` at `radius`.
    pub bezel: f32,
    /// Specular highlight intensity, attenuated by roughness.
    pub highlight: f32,
    /// Sanitized roughness in `0..=1`.
    pub roughness: f32,
    /// Composite alpha: the rim is more opaque than the interior.
    pub alpha: f32,
}

/// Bezel / roughness profile from a signed distance `distance` (absolute
/// distance from the glass edge is used, so both sides of the rim behave
/// identically) and a bezel band `radius`, both in UV units.
///
/// Roughness never increases the highlight: a rougher rim is dimmer. A zero,
/// negative or non-finite radius means "no bezel" (zero weight), and a
/// non-finite distance also fails closed to no bezel.
pub fn bezel_profile(distance: f32, radius: f32, roughness: f32) -> BezelProfile {
    let r = finite_magnitude(radius, MAX_BEZEL_RADIUS);
    let d = finite_magnitude(distance, MAX_BEZEL_RADIUS);
    let t = if r == 0.0 {
        1.0
    } else {
        (d / r).clamp(0.0, 1.0)
    };
    let bezel = 1.0 - smoothstep(t.clamp(0.0, 1.0));
    let rough = finite_unit(roughness);
    let highlight = bezel * (1.0 - 0.75 * rough);
    let alpha = 0.4 + 0.6 * bezel;
    BezelProfile {
        bezel,
        highlight,
        roughness: rough,
        alpha,
    }
}

/// Configurable glass parameters for [`compose`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    pub ior: f32,
    pub thickness: f32,
    pub dispersion: f32,
    pub bezel_radius: f32,
    pub roughness: f32,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            ior: DEFAULT_IOR,
            thickness: DEFAULT_THICKNESS,
            dispersion: 0.25,
            bezel_radius: 0.08,
            roughness: 0.2,
        }
    }
}

impl GlassParams {
    /// Modulate glass optics for an interactive spring `swell` (`0.0..=1.5`).
    ///
    /// At `0.0`, parameters are unchanged; positive swell thickens the lens,
    /// increases IOR slightly, and widens the bezel rim—matching pointer-press
    /// and drag lens inflation.
    pub fn swelled(self, swell: f32) -> Self {
        let k = if swell.is_finite() {
            swell.clamp(0.0, 1.5)
        } else {
            0.0
        };
        Self {
            ior: finite_ior(self.ior + 0.18 * k),
            thickness: finite_magnitude(self.thickness * (1.0 + 0.45 * k), MAX_THICKNESS),
            dispersion: finite_magnitude(self.dispersion * (1.0 + 0.25 * k), MAX_DISPERSION),
            bezel_radius: finite_magnitude(self.bezel_radius * (1.0 + 0.3 * k), MAX_BEZEL_RADIUS),
            roughness: finite_unit(self.roughness),
        }
    }
}

/// Directional specular glint along the glass rim toward `light_dir` (e.g.
/// pointer direction or top-left key light), attenuated by `bezel.roughness`.
pub fn directional_rim_highlight(normal: Vec2, light_dir: Vec2, bezel: BezelProfile) -> f32 {
    let n = normal.normalized();
    let l = light_dir.normalized();
    if n == Vec2::ZERO || l == Vec2::ZERO {
        return finite_unit(bezel.highlight);
    }
    let ndotl = (n.x * l.x + n.y * l.y).max(0.0);
    let spec =
        ndotl * ndotl * finite_unit(bezel.bezel) * (1.0 - 0.65 * finite_unit(bezel.roughness));
    (finite_unit(bezel.highlight) + 0.45 * spec).clamp(0.0, 1.0)
}

/// Lightweight 1-D damped spring for interactive lens swell, droplet merge,
/// and traveling tab-lens motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassLensSpring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl From<&GlassLensSpring> for crate::motion::MotionState1D {
    fn from(spring: &GlassLensSpring) -> Self {
        spring.state()
    }
}

impl Default for GlassLensSpring {
    fn default() -> Self {
        Self {
            value: 0.0,
            velocity: 0.0,
            target: 0.0,
            stiffness: 320.0,
            damping: 24.0,
        }
    }
}

impl GlassLensSpring {
    /// Advance the spring by `dt` seconds (clamped for stability).
    pub fn step(&mut self, dt: f32) -> f32 {
        let h = if dt.is_finite() {
            dt.clamp(0.0, 0.05)
        } else {
            0.0
        };
        if h == 0.0 {
            return self.value;
        }
        let target = if self.target.is_finite() {
            self.target
        } else {
            0.0
        };
        let val = if self.value.is_finite() {
            self.value
        } else {
            0.0
        };
        let vel = if self.velocity.is_finite() {
            self.velocity
        } else {
            0.0
        };
        let k = if self.stiffness.is_finite() {
            self.stiffness.clamp(1.0, 4000.0)
        } else {
            320.0
        };
        let c = if self.damping.is_finite() {
            self.damping.clamp(0.1, 400.0)
        } else {
            24.0
        };
        let (target, val, vel, h) = (
            f64::from(target),
            f64::from(val),
            f64::from(vel),
            f64::from(h),
        );
        let accel = (target - val) * f64::from(k) - vel * f64::from(c);
        let next_velocity = vel + accel * h;
        let next_value = val + next_velocity * h;
        self.velocity = finite_f32(next_velocity);
        self.value = finite_f32(next_value);
        self.value
    }

    /// True when the lens has effectively settled on `target`.
    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 1e-3 && self.velocity.abs() < 1e-3
    }

    /// Returns the current value and velocity as a [`crate::motion::MotionState1D`] handoff token.
    pub fn state(&self) -> crate::motion::MotionState1D {
        crate::motion::MotionState1D::new(f64::from(self.value), f64::from(self.velocity))
    }

    /// Resumes this spring from a [`crate::motion::MotionState1D`] handoff token.
    pub fn resume_from(&mut self, state: crate::motion::MotionState1D) {
        self.value = if state.position.is_finite() {
            state.position as f32
        } else {
            0.0
        };
        self.velocity = if state.velocity.is_finite() {
            state.velocity as f32
        } else {
            0.0
        };
    }
}

/// Everything a renderer needs to composite one glass pixel: the three
/// chromatic backdrop samples plus the bezel/roughness rim profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassSample {
    pub rgb: ChromaticSamples,
    pub bezel: BezelProfile,
}

/// Combine refraction, chromatic aberration and the bezel profile in one call.
pub fn compose(uv: Vec2, normal: Vec2, sdf_distance: f32, params: &GlassParams) -> GlassSample {
    GlassSample {
        rgb: chromatic_sample_with(uv, normal, params.ior, params.thickness, params.dispersion),
        bezel: bezel_profile(sdf_distance, params.bezel_radius, params.roughness),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    #[test]
    fn vec2_operations_fail_closed_on_non_finite_inputs() {
        let scaled = Vec2::new(1.0, 1.0).scale(f32::INFINITY);
        assert!(scaled.is_finite());
        assert_eq!(scaled, Vec2::ZERO);
        let zero = Vec2::ZERO.scale(f32::INFINITY);
        assert!(zero.is_finite());
        let sum = Vec2::new(f32::MAX, 0.0).add(Vec2::new(f32::MAX, 0.0));
        assert!(sum.is_finite());
        let diff = Vec2::new(f32::NAN, 1.0).sub(Vec2::new(2.0, 1.0));
        assert!(diff.is_finite());
    }

    /// PIN (REQ-364): the refraction offset is derived from the SDF normal, not
    /// a constant. Opposite / orthogonal normals give opposite / orthogonal
    /// offsets, and a flat SDF (zero normal) gives no offset at all.
    #[test]
    fn pin_refract_offset_depends_on_sdf_normal() {
        // Circle SDF; gradients at (1,0) and (0,1) point along +x and +y.
        let circle = |x: f32, y: f32| (x * x + y * y).sqrt() - 0.5;
        let right = normal_from_sdf(circle, 1.0, 0.0, DEFAULT_SDF_STEP);
        let up = normal_from_sdf(circle, 0.0, 1.0, DEFAULT_SDF_STEP);
        let left = normal_from_sdf(circle, -1.0, 0.0, DEFAULT_SDF_STEP);
        assert!(
            (right.x - 1.0).abs() < EPS && right.y.abs() < EPS,
            "{right:?}"
        );
        assert!((up.y - 1.0).abs() < EPS && up.x.abs() < EPS, "{up:?}");

        let off_right = refract_offset(right, 1.5, 0.05);
        let off_up = refract_offset(up, 1.5, 0.05);
        let off_left = refract_offset(left, 1.5, 0.05);
        assert!(
            off_right.x > 0.0 && off_right.y.abs() < EPS,
            "{off_right:?}"
        );
        assert!(off_up.y > 0.0 && off_up.x.abs() < EPS, "{off_up:?}");
        assert!((off_right.x + off_left.x).abs() < EPS, "opposite normals");
        assert_ne!(
            (off_right.x.to_bits(), off_right.y.to_bits()),
            (off_up.x.to_bits(), off_up.y.to_bits()),
            "different normals must produce different offsets"
        );

        // Neutral IOR and flat SDF both yield zero displacement.
        assert_eq!(refract_offset(right, 1.0, 0.05), Vec2::ZERO);
        assert_eq!(refract_offset(Vec2::ZERO, 1.5, 0.05), Vec2::ZERO);

        // Refraction magnitude also tracks thickness and bend (IOR).
        let thin = refract_offset(right, 1.5, 0.02).x;
        let thick = refract_offset(right, 1.5, 0.08).x;
        let low_ior = refract_offset(right, 1.1, 0.05).x;
        let high_ior = refract_offset(right, 2.0, 0.05).x;
        assert!(thin < thick && low_ior < high_ior);
    }

    /// PIN (REQ-364): RGB channels are sampled at different offsets when the
    /// normal is non-zero and dispersion is non-zero (chromatic aberration),
    /// with blue bending more than green and red less. A shared-offset stub
    /// or a reversed channel order fails this pin.
    #[test]
    fn pin_chromatic_channels_sample_different_offsets() {
        let uv = Vec2::new(0.5, 0.5);
        let normal = Vec2::new(1.0, 0.0);
        let s = chromatic_sample(uv, normal, 0.25);
        assert!(!s.is_achromatic(), "channels must separate");
        assert!(
            s.r.x < s.g.x && s.g.x < s.b.x,
            "red bends least, blue most: {s:?}"
        );
        assert!((s.r.y - 0.5).abs() < EPS, "x-normal must not shift y");
        assert!((s.g.y - 0.5).abs() < EPS);
        assert!((s.b.y - 0.5).abs() < EPS);
        // Separations are non-degenerate, not just float noise.
        assert!(s.g.x - s.r.x > 1e-3 && s.b.x - s.g.x > 1e-3);

        // Zero dispersion collapses all three channels to the same UV.
        let flat = chromatic_sample(uv, normal, 0.0);
        assert!(flat.is_achromatic());
        assert_eq!(
            flat.g,
            uv.add(refract_offset(normal, DEFAULT_IOR, DEFAULT_THICKNESS))
        );

        // No normal -> no refraction -> no aberration.
        assert!(chromatic_sample(uv, Vec2::ZERO, 0.25).is_achromatic());
    }

    /// PIN (REQ-364): every public result stays finite and inside its valid
    /// range even for NaN/infinity, degenerate normals, zero radius and huge
    /// magnitudes — no NaN UV can reach a backdrop sampler.
    #[test]
    fn pin_all_results_finite_safe() {
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 1e30];
        for v in bad {
            let n = Vec2::new(v, v);
            assert!(refract_offset(n, v, v).is_finite());
            let s = chromatic_sample(Vec2::new(v, v), n, v);
            for uv in [s.r, s.g, s.b] {
                assert!(uv.is_finite());
                assert!((0.0..=1.0).contains(&uv.x));
                assert!((0.0..=1.0).contains(&uv.y));
            }
            let b = bezel_profile(v, v, v);
            assert!(b.bezel.is_finite() && (0.0..=1.0).contains(&b.bezel));
            assert!(b.highlight.is_finite() && (0.0..=1.0).contains(&b.highlight));
            assert!(b.roughness.is_finite() && (0.0..=1.0).contains(&b.roughness));
            assert!(b.alpha.is_finite() && (0.0..=1.0).contains(&b.alpha));
        }
        // A zero-radius bezel and an SDF gradient of zero also stay finite.
        assert_eq!(bezel_profile(0.0, 0.0, 0.0).bezel, 0.0);
        assert_eq!(
            normal_from_sdf(|_, _| 0.0, 0.0, 0.0, DEFAULT_SDF_STEP),
            Vec2::ZERO
        );
        assert_eq!(
            normal_from_sdf(|x, _| x, 0.0, 0.0, 0.0),
            Vec2::new(1.0, 0.0),
            "non-finite step falls back to the default step"
        );
    }

    /// PIN (REQ-364): the bezel weight decays with distance from the edge, the
    /// highlight is attenuated by roughness, and `compose` returns the same
    /// finite chromatic sampling + rim profile it is built from.
    #[test]
    fn pin_bezel_profile_and_compose() {
        let rim = bezel_profile(0.0, 0.08, 0.0);
        let mid = bezel_profile(0.04, 0.08, 0.0);
        let inner = bezel_profile(0.08, 0.08, 0.0);
        assert!((rim.bezel - 1.0).abs() < EPS);
        assert!(mid.bezel < rim.bezel && inner.bezel < mid.bezel);
        assert!(inner.bezel.abs() < EPS);
        assert!(rim.alpha > inner.alpha, "rim is more opaque");

        let smooth_rim = bezel_profile(0.0, 0.08, 0.0);
        let rough_rim = bezel_profile(0.0, 0.08, 1.0);
        assert!(rough_rim.highlight < smooth_rim.highlight);
        assert_eq!(rough_rim.roughness, 1.0);

        let params = GlassParams::default();
        let sample = compose(Vec2::new(0.5, 0.5), Vec2::new(1.0, 0.0), 0.01, &params);
        assert!(!sample.rgb.is_achromatic());
        assert!(sample.bezel.bezel > 0.0);
        for uv in [sample.rgb.r, sample.rgb.g, sample.rgb.b] {
            assert!(uv.is_finite() && (0.0..=1.0).contains(&uv.x));
        }
    }

    #[test]
    fn pin_gooey_smin_and_rounded_box() {
        let a = Vec2::new(0.4, 0.5);
        let b = Vec2::new(0.6, 0.5);
        let half = Vec2::new(0.08, 0.08);
        let mid = Vec2::new(0.5, 0.5);
        let d_a = sd_rounded_box(mid, a, half, 0.04);
        let d_b = sd_rounded_box(mid, b, half, 0.04);
        assert!(d_a > 0.0 && d_b > 0.0, "midpoint is outside both boxes");
        let hard = smin_poly(d_a, d_b, 0.0);
        let gooey = smin_poly(d_a, d_b, 0.08);
        assert!(
            gooey < hard,
            "smooth-union neck must pull the bridge closer/inside: hard={hard}, gooey={gooey}"
        );
        assert!(smin_poly(f32::NAN, 0.1, 0.05).is_finite());
    }

    #[test]
    fn pin_spring_swell_and_directional_rim() {
        let base = GlassParams::default();
        let swelled = base.swelled(1.0);
        assert!(swelled.ior > base.ior);
        assert!(swelled.thickness > base.thickness);
        assert!(swelled.bezel_radius > base.bezel_radius);

        let bezel = bezel_profile(0.0, 0.08, 0.1);
        let lit = directional_rim_highlight(Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), bezel);
        let unlit = directional_rim_highlight(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), bezel);
        assert!(lit > unlit && lit <= 1.0);

        let mut spring = GlassLensSpring {
            target: 1.0,
            ..Default::default()
        };
        for _ in 0..120 {
            spring.step(1.0 / 60.0);
        }
        assert!((spring.value - 1.0).abs() < 0.01, "spring={}", spring.value);
        assert!(spring.is_settled());
    }

    #[test]
    fn spring_step_stays_finite_for_extreme_finite_state() {
        let mut spring = GlassLensSpring {
            value: f32::MAX,
            velocity: f32::MAX,
            target: 0.0,
            stiffness: 4000.0,
            damping: 0.1,
        };
        for step in 0..16 {
            let value = spring.step(0.05);
            assert!(value.is_finite(), "step {step}: value={value}");
            assert!(
                spring.velocity.is_finite(),
                "step {step}: velocity={}",
                spring.velocity
            );
        }
    }
}
