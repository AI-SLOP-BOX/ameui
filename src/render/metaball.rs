//! REQ-455 — opt-in rubber / morphing metaball container (pure algorithm slice).
//!
//! This is the self-contained, deterministic, side-effect-free core of the
//! `MetaballGroup` feature. It is **opt-in**: nothing here is wired into the
//! widget tree, the Vello renderer, the `.ame` DSL or `amec check`. Those host
//! integrations (and any GPU shader implementing REQ-362 smooth union on the
//! GPU) are deliberately out of scope for this slice and remain pending.
//!
//! The model is the classic inverse-square metaball field: every ball
//! contributes `strength * radius^2 / distance^2` at a sample point and the
//! contributions **sum** (superposition). An iso-contour (`field >= iso`) is
//! classified on a rectangular pixel [`Grid`], and a flood fill counts the
//! 4-connected regions. Because the fields add, two nearby blobs grow a bridge
//! and read as one connected region; pulling them apart drops the field in the
//! gap below the iso threshold and the region splits in two. That merge/split
//! behaviour is pinned by `merge_when_close_split_when_far` below.
//!
//! All public inputs are sanitized (NaN -> `0`, infinities clamped), so every
//! emitted field / mask / alpha is finite and bounded even for hostile input.

/// Largest magnitude accepted for a world coordinate before clamping.
const MAX_COORD: f32 = 1.0e6;
/// Largest accepted ball radius before clamping.
const MAX_RADIUS: f32 = 1.0e6;
/// Largest accepted ball strength before clamping.
const MAX_STRENGTH: f32 = 1.0e6;
/// Largest emitted field value before clamping.
const MAX_FIELD: f32 = 1.0e12;
/// The squared-distance floor is `radius^2 * EPS_FACTOR`, keeping the inverse
/// square field finite at a ball's exact centre (max single contribution is
/// `strength / EPS_FACTOR = 1e4` per ball).
const EPS_FACTOR: f32 = 1.0e-4;

/// Clamp a scalar to `[-limit, limit]`, mapping NaN to `0.0`.
#[inline]
fn finite(value: f32, limit: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-limit, limit)
    }
}

/// Clamp a scalar to `[0, limit]`, mapping NaN to `0.0`.
#[inline]
fn finite_nonneg(value: f32, limit: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, limit)
    }
}

/// Monotone cubic smoothstep on `t` clamped to `0..=1`.
#[inline]
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A single circular metaball contributor in world space.
///
/// `radius` is the distance at which a lone ball of unit strength crosses the
/// default `iso = 1.0` contour (its field is `radius^2 / d^2`). `strength`
/// scales that contribution; it is sanitized to a finite non-negative value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metaball {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub strength: f32,
}

impl Metaball {
    /// Unit-strength ball at `(x, y)` with the given radius.
    pub fn new(x: f32, y: f32, radius: f32) -> Self {
        Self::with_strength(x, y, radius, 1.0)
    }

    /// Ball with an explicit contribution weight (sanitized on construction).
    pub fn with_strength(x: f32, y: f32, radius: f32, strength: f32) -> Self {
        Self {
            x: finite(x, MAX_COORD),
            y: finite(y, MAX_COORD),
            radius: finite_nonneg(radius, MAX_RADIUS),
            strength: finite_nonneg(strength, MAX_STRENGTH),
        }
    }

    /// Validate/sanitize a possibly hand-built ball into `(x, y, r^2, s)`.
    /// Returns `None` for degenerate balls (zero/negative radius or strength)
    /// so they contribute nothing to the field.
    #[inline]
    fn cleaned(&self) -> Option<(f32, f32, f32, f32)> {
        let x = finite(self.x, MAX_COORD);
        let y = finite(self.y, MAX_COORD);
        let radius = finite_nonneg(self.radius, MAX_RADIUS);
        let strength = finite_nonneg(self.strength, MAX_STRENGTH);
        if radius <= 0.0 || strength <= 0.0 {
            return None;
        }
        Some((x, y, radius * radius, strength))
    }
}

/// Rectangular pixel grid over world space. Each cell is sampled at its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub width: u32,
    pub height: u32,
    /// World-space coordinate of the grid's top-left cell corner.
    pub origin_x: f32,
    pub origin_y: f32,
    /// World-space size of one cell (sanitized to a positive finite value).
    pub cell: f32,
}

impl Grid {
    /// Grid with unit cells and origin `(0, 0)`.
    pub fn new(width: u32, height: u32) -> Self {
        Self::with_cell(width, height, 0.0, 0.0, 1.0)
    }

    /// Grid with an explicit world origin and cell size. A non-finite or
    /// non-positive `cell` falls back to `1.0` so sampling stays well-defined.
    pub fn with_cell(width: u32, height: u32, origin_x: f32, origin_y: f32, cell: f32) -> Self {
        let cell = finite(cell, MAX_COORD);
        let cell = if cell > 0.0 { cell } else { 1.0 };
        Self {
            width,
            height,
            origin_x: finite(origin_x, MAX_COORD),
            origin_y: finite(origin_y, MAX_COORD),
            cell,
        }
    }

    /// World-space coordinate of the centre of cell `(px, py)`.
    #[inline]
    pub fn world_at(&self, px: u32, py: u32) -> (f32, f32) {
        (
            self.origin_x + (px as f32 + 0.5) * self.cell,
            self.origin_y + (py as f32 + 0.5) * self.cell,
        )
    }

    /// Total number of cells (`width * height`, saturating).
    pub fn len(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    /// True when the grid has no cells.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Opt-in container bundling the balls, sampling grid, iso threshold and a
/// softness used only by the optional field-to-alpha raster helper.
#[derive(Debug, Clone, PartialEq)]
pub struct MetaballGroup {
    pub balls: Vec<Metaball>,
    pub grid: Grid,
    pub iso: f32,
    pub smoothness: f32,
}

impl MetaballGroup {
    /// Group over `grid` with the given iso threshold and default softness.
    pub fn new(grid: Grid, iso: f32) -> Self {
        Self::with_smoothness(grid, iso, 1.0)
    }

    /// Group with an explicit alpha-transition half-width (`smoothness`).
    pub fn with_smoothness(grid: Grid, iso: f32, smoothness: f32) -> Self {
        Self {
            balls: Vec::new(),
            grid,
            iso: finite_nonneg(iso, MAX_FIELD),
            smoothness: finite_nonneg(smoothness, MAX_FIELD),
        }
    }

    /// Append a ball to the group.
    pub fn add(&mut self, ball: Metaball) {
        self.balls.push(ball);
    }

    /// Field value at a world-space point.
    pub fn field(&self, world_x: f32, world_y: f32) -> f32 {
        field_at(world_x, world_y, &self.balls)
    }

    /// Classified inside-mask over the group's grid (row-major).
    pub fn mask(&self) -> Vec<bool> {
        classify(&self.grid, &self.balls, self.iso)
    }

    /// Connected components of the classified mask over the group's grid.
    pub fn components(&self) -> Vec<Component> {
        let mask = self.mask();
        connected_components(&mask, self.grid.width, self.grid.height)
    }

    /// Optional field-to-alpha raster (row-major) using the group's softness.
    pub fn alpha(&self) -> Vec<f32> {
        alpha_raster(&self.grid, &self.balls, self.iso, self.smoothness)
    }
}

/// Sum of inverse-square falloffs from every ball at a world-space point.
///
/// Each contribution is `strength * radius^2 / max(d^2, radius^2 * 1e-4)`;
/// degenerate balls are ignored. The result is finite and clamped to
/// `MAX_FIELD`, so superposition of many balls cannot overflow to infinity.
pub fn field_at(x: f32, y: f32, balls: &[Metaball]) -> f32 {
    let x = finite(x, MAX_COORD);
    let y = finite(y, MAX_COORD);
    let mut sum = 0.0f32;
    for ball in balls {
        let Some((bx, by, r2, strength)) = ball.cleaned() else {
            continue;
        };
        let dx = x - bx;
        let dy = y - by;
        if r2 <= 0.0 || !r2.is_finite() {
            continue;
        }
        let d2 = dx * dx + dy * dy;
        let denom = d2.max(r2 * EPS_FACTOR);
        if denom > 0.0 && denom.is_finite() {
            let contrib = strength * r2 / denom;
            if contrib.is_finite() {
                sum += contrib;
            }
        }
    }
    finite_nonneg(sum, MAX_FIELD)
}

/// Raw scalar field sampled at every cell centre of `grid` (row-major).
pub fn field_grid(grid: &Grid, balls: &[Metaball]) -> Vec<f32> {
    let mut out = Vec::with_capacity(grid.len());
    for py in 0..grid.height {
        for px in 0..grid.width {
            let (wx, wy) = grid.world_at(px, py);
            out.push(field_at(wx, wy, balls));
        }
    }
    out
}

/// Classify every cell of `grid` as inside (`field >= iso`) or outside.
/// Returns a row-major mask of length `grid.len()`.
pub fn classify(grid: &Grid, balls: &[Metaball], iso: f32) -> Vec<bool> {
    let iso = finite_nonneg(iso, MAX_FIELD);
    let mut mask = Vec::with_capacity(grid.len());
    for py in 0..grid.height {
        for px in 0..grid.width {
            let (wx, wy) = grid.world_at(px, py);
            mask.push(field_at(wx, wy, balls) >= iso);
        }
    }
    mask
}

/// A 4-connected region of inside cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    /// Number of inside cells in the region.
    pub size: usize,
    /// Inclusive bounding box, in grid-cell coordinates.
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}

/// Count and describe the 4-connected inside regions of a row-major mask.
///
/// Orthogonally adjacent inside cells belong to the same region; diagonally
/// touching cells do not. Uses an iterative flood fill (no recursion).
pub fn connected_components(mask: &[bool], width: u32, height: u32) -> Vec<Component> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || mask.is_empty() {
        return Vec::new();
    }
    let limit = w.saturating_mul(h).min(mask.len());
    let mut visited = vec![false; limit];
    let mut out = Vec::new();

    for start_y in 0..h {
        for start_x in 0..w {
            let start = start_y * w + start_x;
            if start >= limit || !mask[start] || visited[start] {
                continue;
            }
            let mut stack = vec![start];
            visited[start] = true;
            let mut size = 0usize;
            let (mut min_x, mut min_y) = (start_x, start_y);
            let (mut max_x, mut max_y) = (start_x, start_y);

            while let Some(idx) = stack.pop() {
                size += 1;
                let cx = idx % w;
                let cy = idx / w;
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);

                // Left / right / up / down — 4-connectivity only.
                if cx > 0 {
                    push_if_inside(idx - 1, mask, &mut visited, &mut stack);
                }
                if cx + 1 < w {
                    push_if_inside(idx + 1, mask, &mut visited, &mut stack);
                }
                if cy > 0 {
                    push_if_inside(idx - w, mask, &mut visited, &mut stack);
                }
                if cy + 1 < h {
                    push_if_inside(idx + w, mask, &mut visited, &mut stack);
                }
            }

            out.push(Component {
                size,
                min_x: min_x as u32,
                min_y: min_y as u32,
                max_x: max_x as u32,
                max_y: max_y as u32,
            });
        }
    }
    out
}

#[inline]
fn push_if_inside(idx: usize, mask: &[bool], visited: &mut [bool], stack: &mut Vec<usize>) {
    if idx < visited.len() && !visited[idx] && mask.get(idx).copied().unwrap_or(false) {
        visited[idx] = true;
        stack.push(idx);
    }
}

/// Number of 4-connected inside regions in a row-major mask.
pub fn component_count(mask: &[bool], width: u32, height: u32) -> usize {
    connected_components(mask, width, height).len()
}

/// Optional renderer helper: map a field sample to an alpha in `0..=1`.
///
/// With `softness <= 0` this is a hard step at the iso contour. Otherwise the
/// transition is a smoothstep centred on `iso`: `0` at `iso - softness`,
/// `0.5` exactly at `iso`, and `1` at `iso + softness`. All inputs are
/// sanitized, so the result is always finite and bounded.
pub fn field_to_alpha(field: f32, iso: f32, softness: f32) -> f32 {
    let field = finite_nonneg(field, MAX_FIELD);
    let iso = finite_nonneg(iso, MAX_FIELD);
    let softness = finite_nonneg(softness, MAX_FIELD);
    if softness <= 0.0 {
        return if field >= iso { 1.0 } else { 0.0 };
    }
    // 0 at (iso - softness), 0.5 at iso, 1 at (iso + softness).
    let t = (field - iso + softness) / (2.0 * softness);
    smoothstep(t)
}

/// Optional renderer helper: full row-major field-to-alpha raster for `grid`.
pub fn alpha_raster(grid: &Grid, balls: &[Metaball], iso: f32, softness: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(grid.len());
    for py in 0..grid.height {
        for px in 0..grid.width {
            let (wx, wy) = grid.world_at(px, py);
            out.push(field_to_alpha(field_at(wx, wy, balls), iso, softness));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISO: f32 = 1.0;
    const R: f32 = 8.0;

    /// PIN (REQ-455): the field obeys inverse-square falloff and superposition;
    /// two balls sum to twice a single ball at their midpoint (a `max`-based
    /// implementation cannot reproduce this).
    #[test]
    fn field_is_inverse_square_and_sums() {
        let a = Metaball::new(10.0, 10.0, 5.0);
        let b = Metaball::new(20.0, 10.0, 5.0);
        let single = field_at(15.0, 10.0, &[a]);
        let both = field_at(15.0, 10.0, &[a, b]);
        assert!(
            (single - 1.0).abs() < 1e-5,
            "lone field at r must be 1: {single}"
        );
        assert!(
            (both - 2.0).abs() < 1e-5,
            "fields must add at midpoint: {both}"
        );
        // Field decays with distance (inverse square) and is symmetric.
        let near = field_at(11.0, 10.0, &[a]);
        let far = field_at(13.0, 10.0, &[a]);
        assert!(near > far, "field must decay with distance");
        assert!((field_at(10.0, 14.0, &[a]) - field_at(10.0, 6.0, &[a])).abs() < 1e-5);
    }

    /// PIN (REQ-455) — the core completion condition. On a pixel grid, two
    /// circles moved close together produce ONE connected inside region (the
    /// summed fields bridge the gap); moved apart they produce TWO. `R = 8`,
    /// `iso = 1`: sum merges up to center distance `sqrt(8)*R ~= 22.6`, while a
    /// naive max-based field would already split before `2*R = 16`, so the near
    /// case at distance 20 is discriminating.
    #[test]
    fn merge_when_close_split_when_far() {
        let grid = Grid::new(96, 48);

        // Near: centers 20px apart (< sqrt(8)*R) -> fields bridge -> one blob.
        let near = [Metaball::new(30.0, 24.0, R), Metaball::new(50.0, 24.0, R)];
        let near_mask = classify(&grid, &near, ISO);
        let near_components = connected_components(&near_mask, grid.width, grid.height);
        assert_eq!(
            near_components.len(),
            1,
            "close circles must merge into a single region, got {}",
            near_components.len()
        );
        assert!(
            near_components[0].size > 2 * 100,
            "merged blob should include both cores and a bridge, size={}",
            near_components[0].size
        );
        assert!(
            near_components[0].min_x < 30 && near_components[0].max_x > 50,
            "merged bounding box must span both centers"
        );

        // Far: centers 48px apart -> gap field ~0.22 < iso -> two blobs.
        let far = [Metaball::new(24.0, 24.0, R), Metaball::new(72.0, 24.0, R)];
        let far_mask = classify(&grid, &far, ISO);
        let far_components = connected_components(&far_mask, grid.width, grid.height);
        assert_eq!(
            far_components.len(),
            2,
            "separated circles must split into two regions, got {:?}",
            far_components
        );
        assert!(
            far_components.iter().all(|c| c.size > 40),
            "each split blob must have a real core: {:?}",
            far_components
        );

        // Diagnostic samples at the gap midpoint make the cause explicit.
        let near_mid = field_at(40.0, 24.0, &near);
        let far_mid = field_at(48.0, 24.0, &far);
        assert!(near_mid >= ISO, "near gap must be inside: {near_mid}");
        assert!(far_mid < ISO, "far gap must be outside: {far_mid}");
    }

    /// PIN (REQ-455): connected components use 4-connectivity, so a diagonal
    /// touch stays split while an orthogonal bridge joins the cells.
    #[test]
    fn connected_components_use_four_connectivity() {
        // 2x2 with inside cells on the diagonal -> two components.
        let diagonal = [true, false, false, true];
        assert_eq!(component_count(&diagonal, 2, 2), 2);
        // Fill one diagonal cell's orthogonal neighbour -> single component.
        let bridged = [true, true, false, true];
        let comps = connected_components(&bridged, 2, 2);
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].size, 3);
        assert_eq!((comps[0].min_x, comps[0].max_x), (0, 1));
        // Empty / zero-sized masks.
        assert!(connected_components(&[], 0, 0).is_empty());
        assert!(connected_components(&[false; 6], 3, 2).is_empty());

        // Short masks treat omitted cells as outside without panicking.
        let short = [false, false, false, false, true];
        let comps = connected_components(&short, 3, 2);
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].size, 1);
    }

    /// PIN (REQ-455): group convenience API agrees with the free functions and
    /// the alpha raster is a bounded, monotone soft version of the mask.
    #[test]
    fn group_api_and_alpha_raster() {
        let grid = Grid::new(64, 32);
        let mut group = MetaballGroup::new(grid, ISO);
        group.add(Metaball::new(20.0, 16.0, R));
        group.add(Metaball::new(30.0, 16.0, R)); // distance 10 -> merged
        assert_eq!(group.components().len(), 1);

        let alpha = group.alpha();
        assert_eq!(alpha.len(), group.grid.len());
        assert!(
            alpha
                .iter()
                .all(|a| a.is_finite() && (0.0..=1.0).contains(a))
        );
        // Smooth transition: 0.5 exactly at iso, monotone across the band.
        let soft = MetaballGroup::with_smoothness(grid, 1.0, 2.0);
        assert!((field_to_alpha(1.0, soft.iso, soft.smoothness) - 0.5).abs() < 1e-5);
        assert!(field_to_alpha(0.0, 1.0, 2.0) < field_to_alpha(1.0, 1.0, 2.0));
        assert!(field_to_alpha(1.0, 1.0, 2.0) < field_to_alpha(2.0, 1.0, 2.0));
        assert_eq!(field_to_alpha(1.0, 1.0, 0.0), 1.0); // hard step at iso
        assert_eq!(field_to_alpha(0.9, 1.0, 0.0), 0.0);
    }

    /// PIN (REQ-455): hostile inputs (NaN / infinities / degenerate radii)
    /// never produce NaN or infinite fields, masks or alphas.
    #[test]
    fn hostile_inputs_stay_finite() {
        let raw = [
            Metaball {
                x: f32::NAN,
                y: f32::INFINITY,
                radius: f32::NAN,
                strength: f32::INFINITY,
            },
            Metaball {
                x: f32::NEG_INFINITY,
                y: 4.0,
                radius: -3.0,
                strength: f32::NAN,
            },
            Metaball {
                x: 2.0,
                y: 2.0,
                radius: f32::INFINITY,
                strength: -1.0,
            },
            Metaball::new(8.0, 8.0, R),
        ];
        for v in [-f32::INFINITY, f32::NAN, 0.0, 12.0, f32::INFINITY] {
            let f = field_at(v, v, &raw);
            assert!(f.is_finite() && (0.0..=MAX_FIELD).contains(&f), "field={f}");
        }
        let grid = Grid::with_cell(8, 8, f32::NAN, f32::INFINITY, f32::NAN);
        assert!(grid.cell > 0.0 && grid.cell.is_finite());
        let mask = classify(&grid, &raw, f32::INFINITY);
        assert_eq!(mask.len(), 64);
        let _ = connected_components(&mask, grid.width, grid.height);
        let raster = alpha_raster(&grid, &raw, f32::NAN, f32::NAN);
        assert!(
            raster
                .iter()
                .all(|a| a.is_finite() && (0.0..=1.0).contains(a))
        );
    }
}
