// Pure-CPU reference math for REQ-453 (procedural noise function library for
// shaders/materials). This is the math slice only: three total, deterministic,
// side-effect-free helpers ready to be ported to WGSL later:
//
//   * `value_noise2d` — smoothstep-interpolated hash-based value noise in
//     `[-1, 1]`.
//   * `fbm2d` — fractal Brownian motion: a normalized sum of `value_noise2d`
//     octaves at doubling frequency / halving amplitude, also in `[-1, 1]`.
//   * `voronoi2d` — Euclidean distance to the nearest hashed feature point,
//     where every integer lattice cell owns exactly one feature point.
//
// No WGSL shader source, GPU buffer, or paint-path wiring is included here —
// this is the CPU reference implementation the future shader must match.
// Until a production consumer lands, the helpers are exercised only by the
// unit tests in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // WGSL port + GPU/paint wiring pending; only tests consume this today

/// Finalizer constant for the integer lattice hash (Knuth's 32-bit golden
/// ratio multiplier). Paired with the two MurmurHash3 finalizer constants
/// below, it provides good avalanche for small signed lattice coordinates.
const HASH_SEED_X: u32 = 0x9E37_79B9;
const HASH_SEED_Y: u32 = 0x85EB_CA6B;

/// Independent seeds used to decorrelate a Voronoi cell's two feature-point
/// coordinates so they do not lie on a diagonal.
const VORONOI_SEED_X: u32 = 0xA1B2_C3D4;
const VORONOI_SEED_Y: u32 = 0x5EED_1234;

/// Upper bound on octave count. `fbm2d` caps at this many octaves so a caller
/// passing `u32::MAX` cannot stall the CPU path; beyond ~16 octaves the
/// amplitude has decayed below f32 precision anyway.
const MAX_OCTAVES: u32 = 16;

/// Deterministic integer lattice hash. Uses wrapping arithmetic only, so it is
/// defined for every `i32` pair and never panics (even in debug builds).
fn hash2d(ix: i32, iy: i32, seed: u32) -> u32 {
    let mut h =
        (ix as u32).wrapping_mul(HASH_SEED_X) ^ (iy as u32).wrapping_mul(HASH_SEED_Y) ^ seed;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    h
}

/// Map a hash to a unit-range float in `[0, 1)` using its high 24 bits (the
/// range f32 represents exactly as an integer).
fn unit_from_hash(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0 // 2^24
}

/// Map a hash to a signed float in `[-1, 1)`.
fn signed_from_hash(h: u32) -> f32 {
    unit_from_hash(h) * 2.0 - 1.0
}

/// Smoothstep (`3t^2 - 2t^3`) interpolation weight with zero first derivative
/// at both lattice endpoints, so value noise has no visible grid seams.
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth hash-based value noise at `(x, y)`, in `[-1, 1]`.
///
/// The four corners of the containing unit lattice cell are hashed to signed
/// values and bilinearly interpolated with a smoothstep weight. The function
/// is pure and deterministic: identical inputs always yield identical output,
/// and no state is read or mutated.
///
/// Finite-safe: non-finite inputs return `0.0` (the neutral value). Large
/// finite inputs saturate when cast to the integer lattice but still produce a
/// bounded result, and the final clamp guarantees `[-1, 1]`.
pub(crate) fn value_noise2d(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }

    let x0 = x.floor();
    let y0 = y.floor();
    let sx = smoothstep(x - x0);
    let sy = smoothstep(y - y0);
    // Rust's float-to-int cast saturates, so even huge finite inputs are safe.
    let ix = x0 as i32;
    let iy = y0 as i32;

    let n00 = signed_from_hash(hash2d(ix, iy, 0));
    let n10 = signed_from_hash(hash2d(ix.wrapping_add(1), iy, 0));
    let n01 = signed_from_hash(hash2d(ix, iy.wrapping_add(1), 0));
    let n11 = signed_from_hash(hash2d(ix.wrapping_add(1), iy.wrapping_add(1), 0));

    let bottom = n00 + (n10 - n00) * sx;
    let top = n01 + (n11 - n01) * sx;
    let result = bottom + (top - bottom) * sy;
    if result.is_finite() {
        result.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Fractal Brownian motion at `(x, y)`, in `[-1, 1]`.
///
/// Sums `value_noise2d` at doubling frequencies and halving amplitudes
/// (persistence 0.5), then divides by the total amplitude so the result stays
/// in the same range as a single octave regardless of octave count. With
/// `octaves == 0` the result is `0.0`; with `octaves == 1` it is exactly
/// `value_noise2d(x, y)`.
///
/// Finite-safe and bounded like `value_noise2d`. The octave count is capped at
/// `MAX_OCTAVES` to keep the CPU path bounded, and a non-finite accumulator
/// falls back to `0.0`.
pub(crate) fn fbm2d(x: f32, y: f32, octaves: u32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }

    let mut sum = 0.0_f32;
    let mut norm = 0.0_f32;
    let mut amplitude = 1.0_f32;
    let mut frequency = 1.0_f32;

    for _ in 0..octaves.min(MAX_OCTAVES) {
        sum += value_noise2d(x * frequency, y * frequency) * amplitude;
        norm += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }

    if norm <= 0.0 || !norm.is_finite() {
        return 0.0;
    }
    let result = sum / norm;
    if result.is_finite() {
        result.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Euclidean distance from `(x, y)` to the nearest hashed Voronoi feature
/// point, where each integer lattice cell owns exactly one feature point at a
/// deterministic pseudo-random offset inside that cell.
///
/// A 5x5 neighborhood is searched. Since every queried point lies inside its
/// own cell, a feature point three or more cells away is at least 2 units away
/// while the feature point of the query's own cell is at most `sqrt(2)` away,
/// so 5x5 is sufficient to find the true nearest point. Consequently the
/// result is always in `[0, sqrt(2)]`.
///
/// Finite-safe: non-finite or very large coordinates (`|x|` or `|y|` above
/// `1e7`, where f32 lattice resolution and squaring would lose meaning)
/// return `0.0`.
pub(crate) fn voronoi2d(x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() || x.abs() > 1.0e7 || y.abs() > 1.0e7 {
        return 0.0;
    }

    let cx = x.floor() as i32;
    let cy = y.floor() as i32;
    let mut best_sq = f32::INFINITY;

    for dy in -2..=2 {
        for dx in -2..=2 {
            let gx = cx.wrapping_add(dx);
            let gy = cy.wrapping_add(dy);
            let px = gx as f32 + unit_from_hash(hash2d(gx, gy, VORONOI_SEED_X));
            let py = gy as f32 + unit_from_hash(hash2d(gx, gy, VORONOI_SEED_Y));
            let ddx = x - px;
            let ddy = y - py;
            let dist_sq = ddx * ddx + ddy * ddy;
            if dist_sq < best_sq {
                best_sq = dist_sq;
            }
        }
    }

    let distance = best_sq.sqrt();
    if distance.is_finite() { distance } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;
    const SQRT_2: f32 = 1.414_213_6;

    /// PIN (REQ-453): `value_noise2d` is deterministic, stays in `[-1, 1]`,
    /// and actually varies across samples. Neutering it to a constant or a
    /// non-spatial value fails the variation / range checks below.
    #[test]
    fn value_noise2d_is_deterministic_bounded_and_varied() {
        let samples = [
            (0.0_f32, 0.0_f32),
            (0.25, 0.75),
            (-1.5, 2.25),
            (3.7, -4.2),
            (10.125, 8.5),
        ];
        let mut distinct = std::collections::BTreeSet::new();

        for (x, y) in samples {
            let first = value_noise2d(x, y);
            assert_eq!(
                first,
                value_noise2d(x, y),
                "not deterministic at ({x}, {y})"
            );
            assert!(
                first >= -1.0 && first <= 1.0,
                "value out of [-1, 1]: {first} at ({x}, {y})"
            );
            assert!(first.is_finite());
            distinct.insert(first.to_bits());
        }
        assert!(
            distinct.len() >= 4,
            "value noise must vary across samples, only {} distinct values",
            distinct.len()
        );

        // Grid sweep: every value is bounded and the extremes span both signs.
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for yi in -20..=20 {
            for xi in -20..=20 {
                let value = value_noise2d(xi as f32 * 0.37, yi as f32 * 0.41);
                assert!(
                    value >= -1.0 && value <= 1.0,
                    "grid value out of [-1, 1]: {value}"
                );
                min = min.min(value);
                max = max.max(value);
            }
        }
        assert!(min < -0.2, "sampled noise never went negative: min={min}");
        assert!(max > 0.2, "sampled noise never went positive: max={max}");

        // Finite-safe fallback for degenerate inputs.
        for (x, y) in [
            (f32::NAN, 0.0),
            (0.0, f32::NAN),
            (f32::INFINITY, 1.0),
            (1.0, f32::NEG_INFINITY),
        ] {
            assert_eq!(value_noise2d(x, y), 0.0);
        }
    }

    /// PIN (REQ-453): `fbm2d` actually combines octaves — zero octaves is
    /// neutral, one octave equals raw value noise, and adding octaves changes
    /// the result at a fixed sample. Neutering `fbm2d` to a single octave (or
    /// to `value_noise2d`) breaks the multi-octave equality checks.
    #[test]
    fn fbm2d_combines_octaves() {
        let (x, y) = (0.31_f32, 0.67_f32);

        assert_eq!(fbm2d(x, y, 0), 0.0);
        assert!(
            (fbm2d(x, y, 1) - value_noise2d(x, y)).abs() <= EPS,
            "one octave must equal raw value noise"
        );

        let two = fbm2d(x, y, 2);
        let four = fbm2d(x, y, 4);
        assert!(
            (two - value_noise2d(x, y)).abs() > EPS,
            "two octaves must differ from a single octave (octaves ignored?)"
        );
        assert!(
            (four - two).abs() > EPS,
            "four octaves must differ from two octaves (octaves ignored?)"
        );
        // A cap keeps the result stable for absurd octave counts.
        assert_eq!(fbm2d(x, y, u32::MAX), fbm2d(x, y, MAX_OCTAVES));

        // Determinism, bound, and finite-safety.
        assert_eq!(four, fbm2d(x, y, 4));
        for octaves in [1_u32, 2, 4, 8, 16] {
            let value = fbm2d(x, y, octaves);
            assert!(value >= -1.0 && value <= 1.0, "fbm out of range: {value}");
            assert!(value.is_finite());
        }
        assert_eq!(fbm2d(f32::NAN, 1.0, 4), 0.0);
        assert_eq!(fbm2d(1.0, f32::INFINITY, 4), 0.0);
    }

    /// PIN (REQ-453): `voronoi2d` is deterministic, bounded in `[0, sqrt(2)]`,
    /// and varies across samples. Neutering to a constant fails the variation
    /// check; returning the cell-center hash distance can exceed the bound.
    #[test]
    fn voronoi2d_is_bounded_and_deterministic() {
        let mut distinct = std::collections::BTreeSet::new();
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;

        for yi in -12..=12 {
            for xi in -12..=12 {
                let x = xi as f32 * 0.53;
                let y = yi as f32 * 0.47;
                let value = voronoi2d(x, y);
                assert_eq!(value, voronoi2d(x, y), "not deterministic at ({x}, {y})");
                assert!(
                    (0.0..=SQRT_2).contains(&value),
                    "voronoi distance out of [0, sqrt(2)]: {value} at ({x}, {y})"
                );
                min = min.min(value);
                max = max.max(value);
                distinct.insert(value.to_bits());
            }
        }
        assert!(min < 0.5, "no sample fell near a feature point: min={min}");
        assert!(
            max > 0.8,
            "no sample was far from a feature point: max={max}"
        );
        assert!(
            distinct.len() > 100,
            "voronoi distances must vary, only {} distinct values",
            distinct.len()
        );

        // Finite-safe fallback for degenerate inputs.
        for (x, y) in [
            (f32::NAN, 0.0),
            (0.0, f32::NAN),
            (f32::INFINITY, 1.0),
            (1.0, f32::NEG_INFINITY),
            (1.0e8, 0.0),
            (0.0, -1.0e8),
        ] {
            assert_eq!(voronoi2d(x, y), 0.0);
        }
    }
}
