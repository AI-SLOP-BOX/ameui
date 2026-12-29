//! Dual-Kawase blur pass planner & deterministic 2D particle system (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlurPassDirection {
    Downsample,
    Upsample,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurPassStep {
    pub direction: BlurPassDirection,
    pub src_size: [u32; 2],
    pub dst_size: [u32; 2],
    pub offset_px: f32,
}

/// Plans a Dual-Kawase downsample + upsample pyramid for backdrop blur.
pub fn plan_dual_kawase_passes(
    width: u32,
    height: u32,
    iterations: u32,
    offset_px: f32,
) -> Vec<BlurPassStep> {
    if width == 0 || height == 0 || iterations == 0 {
        return Vec::new();
    }
    let iters = iterations.min(6);
    let offset = if offset_px.is_finite() {
        offset_px.max(0.5)
    } else {
        1.0
    };
    let mut dims = vec![[width, height]];
    let mut w = width;
    let mut h = height;
    for _ in 0..iters.min(32) {
        if w <= 1 && h <= 1 {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        dims.push([w, h]);
    }

    let mut steps = Vec::with_capacity(dims.len().saturating_sub(1).saturating_mul(2));
    for pair in dims.windows(2) {
        steps.push(BlurPassStep {
            direction: BlurPassDirection::Downsample,
            src_size: pair[0],
            dst_size: pair[1],
            offset_px: offset,
        });
    }
    for pair in dims.windows(2).rev() {
        steps.push(BlurPassStep {
            direction: BlurPassDirection::Upsample,
            src_size: pair[1],
            dst_size: pair[0],
            offset_px: offset,
        });
    }
    steps
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub active: bool,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub lifetime: f32,
    pub start_size: f32,
    pub end_size: f32,
    pub color: [f32; 4],
}

impl Default for Particle {
    fn default() -> Self {
        Self {
            active: false,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            age: 0.0,
            lifetime: 1.0,
            start_size: 4.0,
            end_size: 0.0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Zero-allocation fixed-pool 2D particle system with gravity & drag.
#[derive(Debug, Clone)]
pub struct ParticlePool {
    particles: Vec<Particle>,
    spawn_seq: Vec<u64>,
    next_seq: u64,
    cursor: usize,
    pub gravity: [f32; 2],
    pub drag: f32,
}

impl ParticlePool {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            particles: vec![Particle::default(); cap],
            spawn_seq: vec![0; cap],
            next_seq: 1,
            cursor: 0,
            gravity: [0.0, 240.0],
            drag: 0.98,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &mut self,
        x: f32,
        y: f32,
        vx: f32,
        vy: f32,
        lifetime: f32,
        start_size: f32,
        end_size: f32,
        color: [f32; 4],
    ) {
        let life = if lifetime.is_finite() {
            lifetime.max(0.01)
        } else {
            0.01
        };
        let x = if x.is_finite() { x } else { 0.0 };
        let y = if y.is_finite() { y } else { 0.0 };
        let vx = if vx.is_finite() { vx } else { 0.0 };
        let vy = if vy.is_finite() { vy } else { 0.0 };
        let start_size = if start_size.is_finite() {
            start_size.max(0.0)
        } else {
            0.0
        };
        let end_size = if end_size.is_finite() {
            end_size.max(0.0)
        } else {
            0.0
        };
        let color = [
            if color[0].is_finite() { color[0] } else { 0.0 },
            if color[1].is_finite() { color[1] } else { 0.0 },
            if color[2].is_finite() { color[2] } else { 0.0 },
            if color[3].is_finite() { color[3] } else { 0.0 },
        ];
        let len = self.particles.len();
        for _ in 0..len {
            let idx = self.cursor;
            self.cursor = (self.cursor + 1) % len;
            if !self.particles[idx].active {
                self.spawn_seq[idx] = self.next_seq;
                self.next_seq = self.next_seq.wrapping_add(1);
                self.particles[idx] = Particle {
                    active: true,
                    x,
                    y,
                    vx,
                    vy,
                    age: 0.0,
                    lifetime: life,
                    start_size,
                    end_size,
                    color,
                };
                return;
            }
        }
        // Pool full: overwrite the oldest active particle by spawn sequence.
        let idx = self
            .spawn_seq
            .iter()
            .enumerate()
            .min_by_key(|(_, seq)| **seq)
            .map_or(self.cursor, |(i, _)| i);
        self.cursor = (idx + 1) % len;
        self.spawn_seq[idx] = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.particles[idx] = Particle {
            active: true,
            x,
            y,
            vx,
            vy,
            age: 0.0,
            lifetime: life,
            start_size,
            end_size,
            color,
        };
    }

    pub fn step(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        let drag = if self.drag.is_finite() {
            self.drag.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let damp = drag.powf(dt_sec * 60.0);
        for p in &mut self.particles {
            if !p.active {
                continue;
            }
            p.age += dt_sec;
            if !p.age.is_finite() || !p.lifetime.is_finite() || p.age >= p.lifetime {
                p.active = false;
                continue;
            }
            let gx = if self.gravity[0].is_finite() {
                self.gravity[0]
            } else {
                0.0
            };
            let gy = if self.gravity[1].is_finite() {
                self.gravity[1]
            } else {
                0.0
            };
            p.vx = (p.vx + gx * dt_sec) * damp;
            p.vy = (p.vy + gy * dt_sec) * damp;
            p.x += p.vx * dt_sec;
            p.y += p.vy * dt_sec;
            if !p.vx.is_finite() || !p.vy.is_finite() || !p.x.is_finite() || !p.y.is_finite() {
                p.active = false;
            }
        }
    }

    pub fn active_count(&self) -> usize {
        self.particles.iter().filter(|p| p.active).count()
    }

    pub fn capacity(&self) -> usize {
        self.particles.len()
    }

    /// Deactivates all particles immediately without reallocating the pool.
    pub fn clear(&mut self) {
        for p in &mut self.particles {
            p.active = false;
        }
        self.cursor = 0;
    }

    pub fn iter_active(&self) -> impl Iterator<Item = (f32, f32, f32, [f32; 4])> + '_ {
        self.particles.iter().filter(|p| p.active).map(|p| {
            let t = if p.lifetime.is_finite() && p.lifetime > 0.0 && p.age.is_finite() {
                (p.age / p.lifetime).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let size = p.start_size + (p.end_size - p.start_size) * t;
            let mut color = p.color;
            color[3] *= 1.0 - t;
            (p.x, p.y, size.max(0.0), color)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_kawase_plan_and_particle_pool_behave_deterministically() {
        let steps = plan_dual_kawase_passes(1920, 1080, 3, 1.5);
        assert_eq!(steps.len(), 6);
        assert_eq!(steps[0].dst_size, [960, 540]);
        assert_eq!(steps[5].dst_size, [1920, 1080]);

        let mut pool = ParticlePool::new(4);
        pool.spawn(
            10.0,
            20.0,
            100.0,
            -50.0,
            0.5,
            8.0,
            2.0,
            [1.0, 0.5, 0.0, 1.0],
        );
        assert_eq!(pool.active_count(), 1);
        pool.step(0.25);
        assert_eq!(pool.active_count(), 1);
        let (_, _, size, color) = pool.iter_active().next().unwrap();
        assert!((size - 5.0).abs() < 1e-4);
        assert!((color[3] - 0.5).abs() < 1e-4);
        pool.step(0.3);
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn non_finite_lifetime_and_drag_do_not_leak_or_poison() {
        let mut pool = ParticlePool::new(2);
        pool.drag = f32::NAN;
        pool.spawn(
            0.0,
            0.0,
            10.0,
            20.0,
            f32::NAN,
            4.0,
            0.0,
            [1.0, 1.0, 1.0, 1.0],
        );
        assert_eq!(pool.active_count(), 1);
        pool.step(0.005);
        let (x, y, size, color) = pool.iter_active().next().unwrap();
        assert!(x.is_finite() && y.is_finite() && size.is_finite() && color[3].is_finite());
        pool.step(0.02);
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn clear_deactivates_all_particles_preserving_capacity() {
        let mut pool = ParticlePool::new(8);
        pool.spawn(0.0, 0.0, 1.0, 1.0, 1.0, 4.0, 0.0, [1.0; 4]);
        pool.spawn(5.0, 5.0, 1.0, 1.0, 1.0, 4.0, 0.0, [1.0; 4]);
        assert_eq!(pool.active_count(), 2);
        pool.clear();
        assert_eq!(pool.active_count(), 0);
        assert_eq!(pool.capacity(), 8);
    }
}
