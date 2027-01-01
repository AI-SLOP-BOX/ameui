//! Cubic Bezier curve evaluation, splitting, flattening & arc-length utilities (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    pub fn distance(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub p0: Vec2,
    pub p1: Vec2,
    pub p2: Vec2,
    pub p3: Vec2,
}

impl CubicBezier {
    pub const fn new(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> Self {
        Self { p0, p1, p2, p3 }
    }

    fn sanitized(self) -> Self {
        Self {
            p0: Vec2::new(
                if self.p0.x.is_finite() {
                    self.p0.x
                } else {
                    0.0
                },
                if self.p0.y.is_finite() {
                    self.p0.y
                } else {
                    0.0
                },
            ),
            p1: Vec2::new(
                if self.p1.x.is_finite() {
                    self.p1.x
                } else {
                    0.0
                },
                if self.p1.y.is_finite() {
                    self.p1.y
                } else {
                    0.0
                },
            ),
            p2: Vec2::new(
                if self.p2.x.is_finite() {
                    self.p2.x
                } else {
                    0.0
                },
                if self.p2.y.is_finite() {
                    self.p2.y
                } else {
                    0.0
                },
            ),
            p3: Vec2::new(
                if self.p3.x.is_finite() {
                    self.p3.x
                } else {
                    0.0
                },
                if self.p3.y.is_finite() {
                    self.p3.y
                } else {
                    0.0
                },
            ),
        }
    }

    pub fn eval(self, t: f32) -> Vec2 {
        let self_sanitized = self.sanitized();
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let u = 1.0 - t;
        let u2 = u * u;
        let t2 = t * t;
        let a = u2 * u;
        let b = 3.0 * u2 * t;
        let c = 3.0 * u * t2;
        let d = t2 * t;
        Vec2::new(
            a * self_sanitized.p0.x
                + b * self_sanitized.p1.x
                + c * self_sanitized.p2.x
                + d * self_sanitized.p3.x,
            a * self_sanitized.p0.y
                + b * self_sanitized.p1.y
                + c * self_sanitized.p2.y
                + d * self_sanitized.p3.y,
        )
    }

    /// De Casteljau subdivision at `t` into `(left, right)`.
    pub fn split(self, t: f32) -> (Self, Self) {
        let curve = self.sanitized();
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p01 = curve.p0.lerp(curve.p1, t);
        let p12 = curve.p1.lerp(curve.p2, t);
        let p23 = curve.p2.lerp(curve.p3, t);
        let p012 = p01.lerp(p12, t);
        let p123 = p12.lerp(p23, t);
        let mid = p012.lerp(p123, t);
        (
            Self::new(curve.p0, p01, p012, mid),
            Self::new(mid, p123, p23, curve.p3),
        )
    }

    /// Flattens the curve into a polyline with max chord deviation `tolerance`.
    pub fn flatten(self, tolerance: f32) -> Vec<Vec2> {
        let tol = if tolerance.is_finite() {
            tolerance.max(0.05)
        } else {
            0.05
        };
        let mut pts = vec![self.p0];
        flatten_rec(self, tol, 0, &mut pts);
        for point in &mut pts {
            if !point.x.is_finite() {
                point.x = 0.0;
            }
            if !point.y.is_finite() {
                point.y = 0.0;
            }
        }
        pts
    }

    /// First derivative (tangent vector) of the cubic Bezier at `t`.
    pub fn tangent(self, t: f32) -> Vec2 {
        let curve = self.sanitized();
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let u = 1.0 - t;
        let c0 = 3.0 * u * u;
        let c1 = 6.0 * u * t;
        let c2 = 3.0 * t * t;
        Vec2::new(
            c0 * (curve.p1.x - curve.p0.x)
                + c1 * (curve.p2.x - curve.p1.x)
                + c2 * (curve.p3.x - curve.p2.x),
            c0 * (curve.p1.y - curve.p0.y)
                + c1 * (curve.p2.y - curve.p1.y)
                + c2 * (curve.p3.y - curve.p2.y),
        )
    }

    pub fn approximate_length(self, tolerance: f32) -> f32 {
        let pts = self.flatten(tolerance);
        pts.windows(2).map(|w| w[0].distance(w[1])).sum()
    }
}

fn flatten_rec(curve: CubicBezier, tol: f32, depth: u8, out: &mut Vec<Vec2>) {
    let err = flatness_error(curve);
    if depth >= 10 || !err.is_finite() || err <= tol {
        out.push(curve.p3);
        return;
    }
    let (left, right) = curve.split(0.5);
    flatten_rec(left, tol, depth + 1, out);
    flatten_rec(right, tol, depth + 1, out);
}

fn flatness_error(c: CubicBezier) -> f32 {
    let dx = c.p3.x - c.p0.x;
    let dy = c.p3.y - c.p0.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-10 {
        return c.p0.distance(c.p1).max(c.p0.distance(c.p2));
    }
    let dist_to_segment = |p: Vec2| -> f32 {
        let u = (((p.x - c.p0.x) * dx + (p.y - c.p0.y) * dy) / len_sq).clamp(0.0, 1.0);
        let proj = Vec2::new(c.p0.x + u * dx, c.p0.y + u * dy);
        p.distance(proj)
    };
    dist_to_segment(c.p1).max(dist_to_segment(c.p2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_split_and_flatten_preserve_endpoints_and_length() {
        let c = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(30.0, 80.0),
            Vec2::new(70.0, 80.0),
            Vec2::new(100.0, 0.0),
        );
        let (l, r) = c.split(0.5);
        assert!((l.p3.x - r.p0.x).abs() < 1e-4);
        assert!((l.p3.y - r.p0.y).abs() < 1e-4);

        let poly = c.flatten(0.25);
        assert!(poly.len() >= 8);
        assert_eq!(poly.first().copied(), Some(c.p0));
        assert_eq!(poly.last().copied(), Some(c.p3));
        assert!(c.approximate_length(0.25) > 100.0);
    }

    #[test]
    fn non_finite_bezier_inputs_stay_finite() {
        let c = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(30.0, 80.0),
            Vec2::new(70.0, 80.0),
            Vec2::new(100.0, 0.0),
        );
        assert_eq!(c.eval(f32::NAN), c.p0);
        let (l, r) = c.split(f32::NAN);
        assert_eq!(l.p3, c.p0);
        assert_eq!(r.p0, c.p0);

        let poly_nan = c.flatten(f32::NAN);
        let poly_inf = c.flatten(f32::INFINITY);
        assert!(poly_nan.len() >= 8);
        assert_eq!(poly_nan.len(), poly_inf.len());

        let bad = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(f32::NAN, 10.0),
            Vec2::new(10.0, f32::INFINITY),
            Vec2::new(100.0, 0.0),
        );
        assert_eq!(bad.flatten(0.25).len(), 2);

        let tangent = bad.tangent(0.5);
        assert!(tangent.x.is_finite() && tangent.y.is_finite());
        let (left, right) = bad.split(0.5);
        for point in [
            left.p0, left.p1, left.p2, left.p3, right.p0, right.p1, right.p2, right.p3,
        ] {
            assert!(point.x.is_finite() && point.y.is_finite());
        }
    }

    #[test]
    fn tangent_matches_endpoint_derivatives() {
        let c = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 20.0),
            Vec2::new(40.0, 20.0),
            Vec2::new(50.0, 0.0),
        );
        let t0 = c.tangent(0.0);
        assert!((t0.x - 30.0).abs() < 1e-4);
        assert!((t0.y - 60.0).abs() < 1e-4);
        let t1 = c.tangent(1.0);
        assert!((t1.x - 30.0).abs() < 1e-4);
        assert!((t1.y + 60.0).abs() < 1e-4);
    }
}

#[cfg(test)]
mod collinear_backtrack_tests {
    use super::*;

    #[test]
    fn collinear_control_points_outside_chord_do_not_collapse() {
        let c = CubicBezier::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(-100.0, 0.0),
            Vec2::new(1.0, 0.0),
        );
        assert!(c.flatten(0.25).len() > 2);
        assert!(c.approximate_length(0.25) > 28.0);
    }
}
