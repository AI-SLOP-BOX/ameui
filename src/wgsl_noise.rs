//! REQ-453: opt-in WGSL procedural noise function library (`ProceduralNoiseLibBase`).
//!
//! This module is deliberately kept out of the shader core: a host opts in by
//! appending [`wgsl_prelude`] (or a subset via [`wgsl_prelude_for`]) to the WGSL
//! body of a `.ame` shader declaration (see `REQ-427` / `crate::wgsl_check`).
//! It provides three things and nothing else:
//!
//! 1. a **catalog** of noise helpers ([`NoiseFn`] / [`NoiseFunction`]) with the
//!    WGSL source of each, emitted in dependency order;
//! 2. **CPU reference implementations** ([`cpu_reference`] and the individual
//!    `pub fn`s) mirroring the WGSL formulas, for headless tests and previews;
//! 3. **pins** that the emitted source carries the expected function markers,
//!    parses with naga's WGSL frontend, and that every CPU reference is finite,
//!    in `[0.0, 1.0]` and spatially varying.

//! Scope / residual (stated honestly):
//! - This is a source-emitter + CPU math slice. Tests parse the emitted WGSL
//!   with naga's `front::wgsl::parse_str`, so a test failure means the generated
//!   source is not valid, parseable WGSL. This is a *parse* check only: it does
//!   **not** run naga's full `valid::Validator`, bind uniforms, compile with
//!   `wgpu`, or execute anything on a GPU. Shader-compilation / GPU-execution
//!   success is therefore still *not* claimed; the structural check in
//!   [`crate::wgsl_check`] plus the naga parse are the guarantees this slice gives.
//! - CPU values are computed with `f64` intermediates where the WGSL uses
//!   `f32`, so they mirror the formula but are not required to be bit-identical
//!   to a future GPU result.
//! - `.ame` material / `shader { ... }` declaration wiring, the `motion-fx`
//!   feature gate, and renderer paint wiring are all still pending.
#![allow(dead_code)] // opt-in slice; the catalog API is consumed by tests today

/// Marker embedded in every emitted prelude so generated source is locatable.
pub const PRELUDE_MARKER: &str = "REQ-453 ProceduralNoiseLibBase";

/// Default octave count used by the `fbm` convenience wrapper.
pub const DEFAULT_OCTAVES: u32 = 5;

/// Hard cap on `fbm` octaves (beyond this the amplitude is under f32 epsilon).
pub const MAX_OCTAVES: u32 = 16;

/// `sqrt(2)`, the maximum possible nearest-feature distance in a unit cell.
const SQRT_2: f32 = std::f32::consts::SQRT_2;

/// Catalog key. The discriminants double as indices into [`catalog`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum NoiseFn {
    Hash21 = 0,
    ValueNoise2d = 1,
    Simplex2d = 2,
    Fbm = 3,
    Voronoi = 4,
    BlueNoise = 5,
}

impl NoiseFn {
    /// All catalog entries in dependency-safe emission order.
    pub const ALL: [NoiseFn; 6] = [
        NoiseFn::Hash21,
        NoiseFn::ValueNoise2d,
        NoiseFn::Simplex2d,
        NoiseFn::Fbm,
        NoiseFn::Voronoi,
        NoiseFn::BlueNoise,
    ];
}

/// One catalog entry: a WGSL helper, its dependencies, and its CPU counterpart.
pub struct NoiseFunction {
    pub key: NoiseFn,
    /// WGSL function name, e.g. `simplex2d`. Also the source marker pinned by tests.
    pub name: &'static str,
    /// One-line description, emitted as a comment above the function.
    pub summary: &'static str,
    /// WGSL source defining `name` (may include private helpers/constants).
    wgsl: &'static str,
    /// Catalog keys that must be emitted before this one.
    dependencies: &'static [NoiseFn],
}

impl NoiseFunction {
    /// The WGSL source snippet for this function and its private helpers.
    pub fn wgsl(&self) -> &'static str {
        self.wgsl
    }

    /// Catalog keys this function calls.
    pub fn dependencies(&self) -> &'static [NoiseFn] {
        self.dependencies
    }
}

const HASH21_WGSL: &str = r#"
fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}
"#;

const VALUE_WGSL: &str = r#"
fn value_noise2d(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = hash21(cell);
    let b = hash21(cell + vec2<f32>(1.0, 0.0));
    let c = hash21(cell + vec2<f32>(0.0, 1.0));
    let d = hash21(cell + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}
"#;

const SIMPLEX_WGSL: &str = r#"
const NOISE_F2: f32 = 0.3660254;
const NOISE_G2: f32 = 0.21132487;

fn simplex_corner(cell: vec2<f32>, offset: vec2<f32>) -> f32 {
    let attn = 0.5 - dot(offset, offset);
    if (attn <= 0.0) {
        return 0.0;
    }
    let angle = hash21(cell) * 6.2831853;
    let grad = vec2<f32>(cos(angle), sin(angle));
    let a2 = attn * attn;
    return a2 * a2 * dot(grad, offset);
}

fn simplex2d(p: vec2<f32>) -> f32 {
    let s = (p.x + p.y) * NOISE_F2;
    let cell = floor(vec2<f32>(p.x + s, p.y + s));
    let t = (cell.x + cell.y) * NOISE_G2;
    let x0 = vec2<f32>(p.x - cell.x + t, p.y - cell.y + t);
    let i1 = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), x0.x > x0.y);
    let x1 = x0 - i1 + vec2<f32>(NOISE_G2, NOISE_G2);
    let x2 = x0 - vec2<f32>(1.0, 1.0) + vec2<f32>(2.0 * NOISE_G2, 2.0 * NOISE_G2);
    let total = simplex_corner(cell, x0)
        + simplex_corner(cell + i1, x1)
        + simplex_corner(cell + vec2<f32>(1.0, 1.0), x2);
    return clamp(0.5 + 70.0 * total, 0.0, 1.0);
}
"#;

const FBM_WGSL: &str = r#"
const FBM_OCTAVES: u32 = 5u;
const FBM_MAX_OCTAVES: u32 = 16u;

fn fbm2d(p: vec2<f32>, octaves: u32) -> f32 {
    let count = min(octaves, FBM_MAX_OCTAVES);
    var sum: f32 = 0.0;
    var norm: f32 = 0.0;
    var amplitude: f32 = 0.5;
    var frequency: f32 = 1.0;
    for (var k: u32 = 0u; k < count; k = k + 1u) {
        sum = sum + amplitude * value_noise2d(p * frequency);
        norm = norm + amplitude;
        amplitude = amplitude * 0.5;
        frequency = frequency * 2.0;
    }
    if (norm <= 0.0) {
        return 0.0;
    }
    return clamp(sum / norm, 0.0, 1.0);
}

fn fbm(p: vec2<f32>) -> f32 {
    return fbm2d(p, FBM_OCTAVES);
}
"#;

const VORONOI_WGSL: &str = r#"
const NOISE_SQRT2: f32 = 1.41421356;

fn voronoi(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    var best: f32 = 10.0;
    for (var gy: i32 = -2; gy <= 2; gy = gy + 1) {
        for (var gx: i32 = -2; gx <= 2; gx = gx + 1) {
            let g = cell + vec2<f32>(f32(gx), f32(gy));
            let point = g + vec2<f32>(
                hash21(g + vec2<f32>(11.3, 7.7)),
                hash21(g + vec2<f32>(3.1, 19.3))
            );
            best = min(best, distance(p, point));
        }
    }
    return clamp(best / NOISE_SQRT2, 0.0, 1.0);
}
"#;

const BLUE_NOISE_WGSL: &str = r#"
fn blue_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}
"#;

static CATALOG: &[NoiseFunction] = &[
    NoiseFunction {
        key: NoiseFn::Hash21,
        name: "hash21",
        summary: "deterministic unit hash of a 2D lattice point",
        wgsl: HASH21_WGSL,
        dependencies: &[],
    },
    NoiseFunction {
        key: NoiseFn::ValueNoise2d,
        name: "value_noise2d",
        summary: "smoothstep-interpolated hash value noise",
        wgsl: VALUE_WGSL,
        dependencies: &[NoiseFn::Hash21],
    },
    NoiseFunction {
        key: NoiseFn::Simplex2d,
        name: "simplex2d",
        summary: "2D simplex gradient noise normalized to [0, 1]",
        wgsl: SIMPLEX_WGSL,
        dependencies: &[NoiseFn::Hash21],
    },
    NoiseFunction {
        key: NoiseFn::Fbm,
        name: "fbm",
        summary: "fractal Brownian motion over value_noise2d octaves",
        wgsl: FBM_WGSL,
        dependencies: &[NoiseFn::Hash21, NoiseFn::ValueNoise2d],
    },
    NoiseFunction {
        key: NoiseFn::Voronoi,
        name: "voronoi",
        summary: "nearest hashed feature-point distance, normalized",
        wgsl: VORONOI_WGSL,
        dependencies: &[NoiseFn::Hash21],
    },
    NoiseFunction {
        key: NoiseFn::BlueNoise,
        name: "blue_noise",
        summary: "interleaved-gradient blue-noise dither pattern",
        wgsl: BLUE_NOISE_WGSL,
        dependencies: &[],
    },
];

/// All catalog entries, in dependency-safe emission order.
pub fn catalog() -> &'static [NoiseFunction] {
    CATALOG
}

/// Look up a catalog entry by key.
pub fn definition(key: NoiseFn) -> &'static NoiseFunction {
    &CATALOG[key as usize]
}

/// Mark `key` and, recursively, all of its dependencies in `needed`.
fn collect(key: NoiseFn, needed: &mut [bool; 6]) {
    let index = key as usize;
    if needed[index] {
        return;
    }
    needed[index] = true;
    for &dependency in CATALOG[index].dependencies {
        collect(dependency, needed);
    }
}

/// Emit an opt-in prelude containing only `keys` and their dependencies.
///
/// The output is a plain WGSL fragment (no `@fragment`/`@compute` entry point)
/// intended to be concatenated into a shader body. It is deterministic: the
/// same selection always yields byte-identical source.
pub fn wgsl_prelude_for(keys: &[NoiseFn]) -> String {
    let mut needed = [false; 6];
    for &key in keys {
        collect(key, &mut needed);
    }

    let mut source = String::new();
    source.push_str("// ");
    source.push_str(PRELUDE_MARKER);
    source.push('\n');
    source.push_str("// Opt-in procedural noise prelude generated by ameui::wgsl_noise.\n");
    source.push_str("// Append to the WGSL body of a `.ame` shader declaration.\n");
    for (index, function) in CATALOG.iter().enumerate() {
        if needed[index] {
            source.push('\n');
            source.push_str("// ");
            source.push_str(function.summary);
            source.push('\n');
            source.push_str(function.wgsl.trim());
            source.push('\n');
        }
    }
    source
}

/// Emit the full prelude with every catalog function.
pub fn wgsl_prelude() -> String {
    wgsl_prelude_for(&NoiseFn::ALL)
}

// ---------------------------------------------------------------------------
// CPU reference implementations. These mirror the WGSL formulas above.
// ---------------------------------------------------------------------------

/// `fract(x) = x - floor(x)`, yielding a value in `[0, 1)` for finite `x`.
fn fract(x: f64) -> f64 {
    x - x.floor()
}

/// Clamp a computed noise value into `[0, 1]`, substituting the neutral `0.5`
/// for non-finite intermediates so the CPU path never propagates NaN/inf.
fn finite_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// Smoothstep interpolation weight with zero derivative at both endpoints.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// CPU mirror of the WGSL `hash21`, in `[0, 1)`.
///
/// `hash21(0, 0) == 0.0` exactly (because `sin(0) == 0`), which is pinned below.
/// Non-finite inputs return the neutral `0.5`.
pub fn hash21(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.5;
    }
    let dot = x as f64 * 127.1 + y as f64 * 311.7;
    finite_unit(fract(dot.sin() * 43758.5453123) as f32)
}

/// CPU mirror of the WGSL `value_noise2d`, in `[0, 1]`.
pub fn value_noise2d(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.5;
    }
    let cell_x = x.floor();
    let cell_y = y.floor();
    let fx = x - cell_x;
    let fy = y - cell_y;
    let wx = fx * fx * (3.0 - 2.0 * fx);
    let wy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash21(cell_x, cell_y);
    let b = hash21(cell_x + 1.0, cell_y);
    let c = hash21(cell_x, cell_y + 1.0);
    let d = hash21(cell_x + 1.0, cell_y + 1.0);
    finite_unit(lerp(lerp(a, b, wx), lerp(c, d, wx), wy))
}

/// One simplex corner contribution: radial falloff times a hashed gradient dot.
fn simplex_corner(cell_x: f32, cell_y: f32, offset_x: f32, offset_y: f32) -> f32 {
    let attenuation = 0.5 - (offset_x * offset_x + offset_y * offset_y);
    if attenuation <= 0.0 {
        return 0.0;
    }
    let angle = hash21(cell_x, cell_y) * std::f32::consts::TAU;
    let gradient_x = angle.cos();
    let gradient_y = angle.sin();
    let squared = attenuation * attenuation;
    squared * squared * (gradient_x * offset_x + gradient_y * offset_y)
}

/// CPU mirror of the WGSL `simplex2d`, in `[0, 1]`.
pub fn simplex2d(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.5;
    }
    const F2: f32 = 0.3660254;
    const G2: f32 = 0.21132487;
    let skew = (x + y) * F2;
    let cell_x = (x + skew).floor();
    let cell_y = (y + skew).floor();
    let unskew = (cell_x + cell_y) * G2;
    let x0x = x - cell_x + unskew;
    let x0y = y - cell_y + unskew;
    let (i1x, i1y) = if x0x > x0y { (1.0, 0.0) } else { (0.0, 1.0) };
    let x1x = x0x - i1x + G2;
    let x1y = x0y - i1y + G2;
    let x2x = x0x - 1.0 + 2.0 * G2;
    let x2y = x0y - 1.0 + 2.0 * G2;
    let total = simplex_corner(cell_x, cell_y, x0x, x0y)
        + simplex_corner(cell_x + i1x, cell_y + i1y, x1x, x1y)
        + simplex_corner(cell_x + 1.0, cell_y + 1.0, x2x, x2y);
    finite_unit(0.5 + 70.0 * total)
}

/// CPU mirror of the WGSL `fbm2d`, in `[0, 1]`.
///
/// Octave count is capped at [`MAX_OCTAVES`]; zero octaves return `0.0`.
pub fn fbm(x: f32, y: f32, octaves: u32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.5;
    }
    let count = octaves.min(MAX_OCTAVES);
    let mut sum = 0.0_f32;
    let mut norm = 0.0_f32;
    let mut amplitude = 0.5_f32;
    let mut frequency = 1.0_f32;
    for _ in 0..count {
        sum += amplitude * value_noise2d(x * frequency, y * frequency);
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    if norm <= 0.0 {
        return 0.0;
    }
    finite_unit(sum / norm)
}

/// CPU mirror of the WGSL `voronoi`, in `[0, 1]`.
///
/// A 5x5 lattice search finds the true nearest feature point, whose distance
/// is at most `sqrt(2)`; dividing by `sqrt(2)` normalizes to `[0, 1]`.
pub fn voronoi(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() || x.abs() > 1.0e6 || y.abs() > 1.0e6 {
        return 0.5;
    }
    let cell_x = x.floor();
    let cell_y = y.floor();
    let mut best = f32::INFINITY;
    for gy in -2i32..=2 {
        for gx in -2i32..=2 {
            let grid_x = cell_x + gx as f32;
            let grid_y = cell_y + gy as f32;
            let point_x = grid_x + hash21(grid_x + 11.3, grid_y + 7.7);
            let point_y = grid_y + hash21(grid_x + 3.1, grid_y + 19.3);
            let dx = x - point_x;
            let dy = y - point_y;
            best = best.min((dx * dx + dy * dy).sqrt());
        }
    }
    finite_unit(best / SQRT_2)
}

/// CPU mirror of the WGSL `blue_noise`, in `[0, 1)`.
///
/// Uses the interleaved-gradient-noise approximation; `blue_noise(0, 0) == 0.0`.
pub fn blue_noise(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.5;
    }
    let dot = x as f64 * 0.06711056 + y as f64 * 0.00583715;
    finite_unit(fract(52.9829189 * fract(dot)) as f32)
}

/// Dispatch a CPU reference by catalog key, normalized to `[0, 1]`.
///
/// `fbm` uses [`DEFAULT_OCTAVES`] octaves; every other entry takes just `(x, y)`.
pub fn cpu_reference(key: NoiseFn, x: f32, y: f32) -> f32 {
    match key {
        NoiseFn::Hash21 => hash21(x, y),
        NoiseFn::ValueNoise2d => value_noise2d(x, y),
        NoiseFn::Simplex2d => simplex2d(x, y),
        NoiseFn::Fbm => fbm(x, y, DEFAULT_OCTAVES),
        NoiseFn::Voronoi => voronoi(x, y),
        NoiseFn::BlueNoise => blue_noise(x, y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// PIN (REQ-453): the full prelude carries the marker and a `fn <name>(`
    /// marker for every catalog entry. Deleting a function or renaming one
    /// breaks this pin.
    #[test]
    fn full_prelude_contains_every_catalog_function() {
        let source = wgsl_prelude();
        assert!(
            source.contains(PRELUDE_MARKER),
            "emitted prelude must carry its marker"
        );
        for function in catalog() {
            let marker = format!("fn {}(", function.name);
            assert!(
                source.contains(&marker),
                "missing WGSL function marker `{marker}` for {:?}",
                function.key
            );
            assert!(
                !function.summary.is_empty(),
                "every catalog entry needs a summary"
            );
        }
        assert_eq!(
            source,
            wgsl_prelude(),
            "emission must be deterministic and byte-identical"
        );
    }

    /// PIN (REQ-453): opt-in really opts out — selecting `blue_noise` alone
    /// omits unrelated helpers, while selecting `fbm` pulls in exactly its
    /// transitive dependencies (`hash21`, `value_noise2d`) and no more.
    #[test]
    fn opt_in_prelude_emits_only_requested_functions() {
        let blue_only = wgsl_prelude_for(&[NoiseFn::BlueNoise]);
        assert!(blue_only.contains("fn blue_noise("));
        assert!(!blue_only.contains("fn hash21("));
        assert!(!blue_only.contains("fn simplex2d("));
        assert!(!blue_only.contains("fn fbm("));

        let fbm_only = wgsl_prelude_for(&[NoiseFn::Fbm]);
        assert!(fbm_only.contains("fn fbm("));
        assert!(fbm_only.contains("fn value_noise2d("));
        assert!(fbm_only.contains("fn hash21("));
        assert!(!fbm_only.contains("fn simplex2d("));
        assert!(!fbm_only.contains("fn blue_noise("));
        assert!(fbm_only.contains(PRELUDE_MARKER));
    }

    /// PIN (REQ-453): a minimal shader calling every generated function is
    /// structurally valid WGSL by the existing `REQ-427` validator (balanced
    /// delimiters + an entry point). This does NOT claim naga/GPU compilation.
    #[test]
    fn generated_prelude_is_structurally_valid_wgsl() {
        let mut source = wgsl_prelude();
        source.push_str(
            r#"
@fragment
fn main() -> @location(0) vec4<f32> {
    let p = vec2<f32>(0.3, 0.7);
    let a = hash21(p);
    let b = value_noise2d(p);
    let c = simplex2d(p);
    let d = fbm(p);
    let e = voronoi(p);
    let f = blue_noise(p);
    return vec4<f32>(a, b, c, d + e + f);
}
"#,
        );
        assert!(
            crate::wgsl_check::validate_wgsl(&source).is_ok(),
            "generated noise prelude + shader must be structurally valid: {:?}",
            crate::wgsl_check::validate_wgsl(&source)
        );
    }

    /// PIN (REQ-453): the full emitted prelude plus a minimal fragment entry
    /// point is accepted by naga's real WGSL frontend (`front::wgsl::parse_str`).
    /// This is the completion condition for REQ-453: the generated WGSL is not
    /// merely structurally balanced, it parses into a naga `Module` with no
    /// errors. It is still *parse* validation only — it does not run naga's
    /// full `valid::Validator`, bind uniforms, or compile/execute on a GPU.
    #[test]
    fn generated_prelude_parses_with_naga() {
        let mut source = wgsl_prelude_for(&NoiseFn::ALL);
        source.push_str(
            r#"
@fragment
fn main() -> @location(0) vec4<f32> {
    let p = vec2<f32>(0.3, 0.7);
    let a = hash21(p);
    let b = value_noise2d(p);
    let c = simplex2d(p);
    let d = fbm(p);
    let e = voronoi(p);
    let f = blue_noise(p);
    return vec4<f32>(a, b, c, d + e + f);
}
"#,
        );

        match naga::front::wgsl::parse_str(&source) {
            Ok(module) => {
                // Sanity-check that the parser actually consumed the catalog
                // helpers we emitted, not just the entry point.
                assert!(
                    module.functions.len() >= catalog().len(),
                    "naga parsed only {} functions; expected at least the {} catalog helpers",
                    module.functions.len(),
                    catalog().len()
                );
            }
            Err(error) => {
                panic!(
                    "generated noise prelude must parse with naga:\n{}",
                    error.emit_to_string(&source)
                );
            }
        }
    }

    /// PIN (REQ-453): every CPU reference is finite, stays in `[0, 1]` and
    /// varies across a spatial grid. Constant or out-of-range implementations
    /// fail here.
    #[test]
    fn cpu_references_are_finite_in_range_and_vary() {
        for function in catalog() {
            let mut distinct = BTreeSet::new();
            for row in 0..12_i32 {
                for column in 0..12_i32 {
                    let x = column as f32 * 0.37;
                    let y = row as f32 * 0.41;
                    let value = cpu_reference(function.key, x, y);
                    assert!(
                        value.is_finite(),
                        "{:?} produced a non-finite value at ({x}, {y})",
                        function.key
                    );
                    assert!(
                        (0.0..=1.0).contains(&value),
                        "{:?} out of [0, 1]: {value} at ({x}, {y})",
                        function.key
                    );
                    distinct.insert(value.to_bits());
                }
            }
            assert!(
                distinct.len() >= 8,
                "{:?} must vary spatially, only {} distinct values",
                function.key,
                distinct.len()
            );
        }
    }

    /// PIN (REQ-453): determinism and exact zero-origin values. `hash21(0,0)`
    /// and `blue_noise(0,0)` are both exactly `0.0` by construction, and the
    /// same input always reproduces the same output for every catalog entry.
    #[test]
    fn cpu_references_are_deterministic_with_pinned_origins() {
        assert_eq!(hash21(0.0, 0.0), 0.0);
        assert_eq!(blue_noise(0.0, 0.0), 0.0);
        for function in catalog() {
            for (x, y) in [(0.25_f32, 0.75_f32), (-3.2, 8.4), (11.125, -6.5)] {
                assert_eq!(
                    cpu_reference(function.key, x, y),
                    cpu_reference(function.key, x, y),
                    "{:?} not deterministic at ({x}, {y})",
                    function.key
                );
            }
        }
    }

    /// PIN (REQ-453): degenerate (non-finite / huge) inputs are finite-safe
    /// for every entry. A NaN leak from any helper breaks this pin.
    #[test]
    fn cpu_references_handle_degenerate_inputs() {
        let inputs = [
            (f32::NAN, 0.0),
            (0.0, f32::NAN),
            (f32::INFINITY, 1.0),
            (1.0, f32::NEG_INFINITY),
            (1.0e30, -1.0e30),
        ];
        for function in catalog() {
            for (x, y) in inputs {
                let value = cpu_reference(function.key, x, y);
                assert!(value.is_finite(), "{:?} leaked a non-finite", function.key);
                assert!((0.0..=1.0).contains(&value));
            }
        }
    }

    /// PIN (REQ-453): `fbm` really sums octaves — zero is neutral, adding
    /// octaves changes the sample, and absurd counts hit the cap so the result
    /// stays bounded and cheap.
    #[test]
    fn cpu_fbm_combines_octaves() {
        let (x, y) = (0.31_f32, 0.67_f32);
        assert_eq!(fbm(x, y, 0), 0.0);
        let one = fbm(x, y, 1);
        let many = fbm(x, y, DEFAULT_OCTAVES);
        assert!(
            (one - many).abs() > 1e-5,
            "octaves must affect the fbm result"
        );
        assert_eq!(fbm(x, y, u32::MAX), fbm(x, y, MAX_OCTAVES));
        for octaves in [1_u32, 2, 4, 8, 16] {
            let value = fbm(x, y, octaves);
            assert!(value.is_finite() && (0.0..=1.0).contains(&value));
        }
    }
}
