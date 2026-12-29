//! Deterministic 2D circle physics & impulse collision solver (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleBody {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub inv_mass: f32,
}

impl CircleBody {
    fn sanitize(&mut self) {
        if !self.x.is_finite() {
            self.x = 0.0;
        }
        if !self.y.is_finite() {
            self.y = 0.0;
        }
        if !self.vx.is_finite() {
            self.vx = 0.0;
        }
        if !self.vy.is_finite() {
            self.vy = 0.0;
        }
        if !self.radius.is_finite() {
            self.radius = 1.0;
        } else {
            self.radius = self.radius.max(1.0);
        }
        if !self.inv_mass.is_finite() || self.inv_mass <= 0.0 {
            self.inv_mass = 0.0;
        }
    }

    pub fn new(x: f32, y: f32, radius: f32, mass: f32) -> Self {
        Self {
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            radius: radius.max(1.0),
            inv_mass: if mass.is_finite() && mass > 0.0 {
                let inv = 1.0 / mass;
                if inv.is_finite() { inv } else { 0.0 }
            } else {
                0.0
            },
        }
    }
}

/// Steps 2D circle bodies with gravity, damping, pairwise collisions & viewport bounds.
pub fn step_physics_world(
    bodies: &mut [CircleBody],
    bounds: [f32; 4],
    gravity: [f32; 2],
    restitution: f32,
    dt_sec: f32,
) {
    if !dt_sec.is_finite() || dt_sec <= 0.0 {
        return;
    }
    let e = if restitution.is_finite() {
        restitution.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let gx = if gravity[0].is_finite() {
        gravity[0]
    } else {
        0.0
    };
    let gy = if gravity[1].is_finite() {
        gravity[1]
    } else {
        0.0
    };

    for b in bodies.iter_mut() {
        b.sanitize();
    }

    for b in bodies.iter_mut() {
        if b.inv_mass > 0.0 {
            b.vx += gx * dt_sec;
            b.vy += gy * dt_sec;
            b.x += b.vx * dt_sec;
            b.y += b.vy * dt_sec;
        }
    }

    // Pairwise circle-circle impulse & positional correction
    let len = bodies.len();
    for i in 0..len {
        for j in (i + 1)..len {
            let (left, right) = bodies.split_at_mut(j);
            let a = &mut left[i];
            let b = &mut right[0];
            let inv_sum = a.inv_mass + b.inv_mass;
            if inv_sum <= 0.0 {
                continue;
            }
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let dist_sq = dx * dx + dy * dy;
            let min_dist = a.radius + b.radius;
            if dist_sq >= min_dist * min_dist {
                continue;
            }
            let dist = dist_sq.sqrt();
            let (nx, ny) = if dist > 1e-5 {
                (dx / dist, dy / dist)
            } else {
                (1.0, 0.0)
            };
            let overlap = min_dist - dist;
            a.x -= nx * overlap * (a.inv_mass / inv_sum);
            a.y -= ny * overlap * (a.inv_mass / inv_sum);
            b.x += nx * overlap * (b.inv_mass / inv_sum);
            b.y += ny * overlap * (b.inv_mass / inv_sum);

            let rvx = b.vx - a.vx;
            let rvy = b.vy - a.vy;
            let vel_along_normal = rvx * nx + rvy * ny;
            if vel_along_normal < 0.0 {
                let j_imp = -(1.0 + e) * vel_along_normal / inv_sum;
                a.vx -= j_imp * a.inv_mass * nx;
                a.vy -= j_imp * a.inv_mass * ny;
                b.vx += j_imp * b.inv_mass * nx;
                b.vy += j_imp * b.inv_mass * ny;
            }
        }
    }

    // Clamp to container bounds [x, y, w, h]
    if !bounds.iter().all(|v| v.is_finite()) {
        return;
    }
    let min_x = bounds[0];
    let min_y = bounds[1];
    let max_x = bounds[0] + bounds[2].max(0.0);
    let max_y = bounds[1] + bounds[3].max(0.0);
    for b in bodies.iter_mut() {
        if 2.0 * b.radius >= max_x - min_x {
            b.x = (min_x + max_x) * 0.5;
            b.vx = 0.0;
        } else if b.x - b.radius < min_x {
            b.x = min_x + b.radius;
            b.vx = b.vx.abs() * e;
        } else if b.x + b.radius > max_x {
            b.x = max_x - b.radius;
            b.vx = -b.vx.abs() * e;
        }
        if 2.0 * b.radius >= max_y - min_y {
            b.y = (min_y + max_y) * 0.5;
            b.vy = 0.0;
        } else if b.y - b.radius < min_y {
            b.y = min_y + b.radius;
            b.vy = b.vy.abs() * e;
        } else if b.y + b.radius > max_y {
            b.y = max_y - b.radius;
            b.vy = -b.vy.abs() * e;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colliding_circles_separate_and_stay_within_bounds() {
        let mut bodies = vec![
            CircleBody::new(50.0, 50.0, 20.0, 1.0),
            CircleBody::new(65.0, 50.0, 20.0, 1.0),
        ];
        step_physics_world(
            &mut bodies,
            [0.0, 0.0, 200.0, 200.0],
            [0.0, 0.0],
            0.8,
            0.016,
        );
        let dist =
            ((bodies[1].x - bodies[0].x).powi(2) + (bodies[1].y - bodies[0].y).powi(2)).sqrt();
        assert!(dist >= 39.9);
    }

    #[test]
    fn non_finite_body_fields_are_sanitized() {
        let mut bodies = vec![CircleBody {
            x: f32::NAN,
            y: f32::INFINITY,
            vx: f32::NEG_INFINITY,
            vy: f32::NAN,
            radius: f32::NAN,
            inv_mass: f32::NAN,
        }];
        step_physics_world(
            &mut bodies,
            [0.0, 0.0, 200.0, 200.0],
            [0.0, 0.0],
            0.5,
            0.016,
        );
        let b = bodies[0];
        assert!(b.x.is_finite() && b.y.is_finite());
        assert!(b.vx.is_finite() && b.vy.is_finite());
        assert!(b.radius.is_finite() && b.radius >= 1.0);
        assert_eq!(b.inv_mass, 0.0);
    }

    #[test]
    fn non_finite_inputs_and_small_bounds_do_not_produce_nan() {
        let mut bodies = vec![
            CircleBody {
                vx: 100.0,
                vy: -50.0,
                ..CircleBody::new(10.0, 10.0, 20.0, 1.0)
            },
            CircleBody {
                vx: -80.0,
                vy: 40.0,
                ..CircleBody::new(15.0, 10.0, 20.0, 1.0)
            },
        ];
        step_physics_world(
            &mut bodies,
            [0.0, 0.0, 10.0, 10.0],
            [f32::NAN, f32::INFINITY],
            f32::NAN,
            0.016,
        );
        for b in &bodies {
            assert!(b.x.is_finite() && b.y.is_finite());
            assert!(b.vx.is_finite() && b.vy.is_finite());
            assert_eq!(b.x, 5.0);
            assert_eq!(b.y, 5.0);
            assert_eq!(b.vx, 0.0);
            assert_eq!(b.vy, 0.0);
        }
    }
}
