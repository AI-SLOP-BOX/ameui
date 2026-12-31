//! Live canvas item culling / hit testing backed by `canvas_basis` (REQ-542).
//!
//! `crate::canvas` owns the 2-D camera (`Camera2D` / `CanvasTransform`) hosts
//! use for a real canvas slot, while `crate::canvas_basis` owns the pure 1-D
//! editing-axis algorithms. This module is the seam: it derives a real
//! [`ViewportTransform`] and [`CoordSpace`] from the camera, then delegates
//! every visible-range and pointer-hit decision to `canvas_basis` so a real
//! pointer pick on canvas items uses the same screen-space math as the pure
//! model — including a pixel tolerance that stays a pixel tolerance under zoom.

use crate::canvas::{CanvasTransform, Point2};
use crate::canvas_basis::{self, CanvasItem, CoordSpace, Span, ValueRange, ViewportTransform};

/// Camera-derived 1-D mapping of one editing axis, shared by culling and hit
/// testing so a ruler, content pane and pointer pick cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneMapping {
    /// Value domain currently covered by the canvas viewport.
    pub space: CoordSpace,
    /// Normalized-domain window projected onto the real viewport width.
    pub view: ViewportTransform,
    /// World-value range of the full axis-aligned visible viewport bounds.
    /// For an axis-aligned camera this equals the mapped window; for a rotated
    /// camera it is wider than the centerline window, so culling never drops
    /// items that are visible off the centerline.
    pub cull_range: ValueRange,
}

impl SceneMapping {
    /// Builds the mapping from a live camera transform.
    ///
    /// The domain endpoints are the world values under the left and right
    /// screen edges on the viewport's horizontal centerline. Because they come
    /// from the camera's own inverse mapping, `screen_x_at_value` and
    /// `value_at_screen_x` agree with `CanvasTransform::world_to_screen` /
    /// `screen_to_world` on that line for any zoom, pan and rotation.
    pub fn from_camera(camera: CanvasTransform) -> Self {
        let size = camera.viewport_size();
        let center_y = size.y * 0.5;
        let left = camera.screen_to_world(Point2::new(0.0, center_y));
        let right = camera.screen_to_world(Point2::new(size.x, center_y));
        let (min, max) = if left.x.is_finite() && right.x.is_finite() && right.x > left.x {
            (left.x, right.x)
        } else {
            (0.0, size.x.max(1.0))
        };
        let bounds = camera.visible_world_bounds();
        let (bx0, bx1) = (bounds.0.x.min(bounds.1.x), bounds.0.x.max(bounds.1.x));
        let cull_min = if bx0.is_finite() { bx0.min(min) } else { min };
        let cull_max = if bx1.is_finite() { bx1.max(max) } else { max };
        Self {
            space: CoordSpace::linear(min, max),
            view: ViewportTransform::new(size.x),
            cull_range: ValueRange::new(cull_min, cull_max),
        }
    }

    /// Builds the 1-D scene mapping from a [`crate::camera_2d::Camera2D`] and `[width, height]` viewport.
    pub fn from_camera_2d(camera: crate::camera_2d::Camera2D, viewport: [f32; 2]) -> Self {
        let vw = if viewport[0].is_finite() && viewport[0] > 0.0 {
            viewport[0]
        } else {
            1.0
        };
        let cy = if viewport[1].is_finite() {
            viewport[1] * 0.5
        } else {
            0.0
        };
        let [left_wx, _] = camera.screen_to_world(0.0, cy);
        let [right_wx, _] = camera.screen_to_world(vw, cy);
        let (min, max) = if left_wx.is_finite() && right_wx.is_finite() && right_wx > left_wx {
            (f64::from(left_wx), f64::from(right_wx))
        } else {
            (0.0, f64::from(vw))
        };
        Self {
            space: CoordSpace::linear(min, max),
            view: ViewportTransform::new(f64::from(vw)),
            cull_range: ValueRange::new(min, max),
        }
    }

    /// Screen pixel -> real world value on this axis.
    pub fn value_at_screen_x(&self, screen_x: f64) -> f64 {
        self.view.value_at_screen(screen_x, &self.space)
    }

    /// Real world value -> screen pixel on this axis.
    pub fn screen_x_at_value(&self, value: f64) -> f64 {
        self.view.screen_at_value(value, &self.space)
    }

    /// World-value window currently visible in the canvas viewport.
    pub fn visible_range(&self) -> ValueRange {
        self.view.visible_range(&self.space)
    }
}

/// Items whose world span intersects the camera's visible range, in draw order.
pub fn visible_scene_items<'a, T: Span>(items: &'a [T], mapping: &SceneMapping) -> Vec<&'a T> {
    canvas_basis::visible_items(items, mapping.cull_range)
}

/// Topmost item under a real screen-x pixel, resolved by `canvas_basis::hit_test`.
pub fn hit_test_scene<'a, T: Span>(
    items: &'a [T],
    mapping: &SceneMapping,
    screen_x: f64,
    tolerance_px: f64,
) -> Option<&'a T> {
    canvas_basis::hit_test(items, mapping.view, &mapping.space, screen_x, tolerance_px)
}

/// Topmost item under a 2-D screen pixel, using `camera.screen_to_world` so rotated cameras pick accurately.
pub fn hit_test_scene_at<T: Span>(
    items: &[T],
    camera: CanvasTransform,
    screen_x: f64,
    screen_y: f64,
    tolerance_px: f64,
) -> Option<&T> {
    let world_x = camera.screen_to_world(Point2::new(screen_x, screen_y)).x;
    let tol = camera.screen_vector_to_world(Point2::new(tolerance_px.max(0.0), 0.0));
    let tol_world = (tol.x * tol.x + tol.y * tol.y).sqrt();
    items.iter().rev().find(|item| {
        let (s, e) = item.value_span();
        let (min_v, max_v) = if s <= e { (s, e) } else { (e, s) };
        world_x >= min_v - tol_world && world_x <= max_v + tol_world
    })
}

/// A stable-identity scene of 1-D canvas items that can be culled and picked
/// through the live camera. Hosts own the payload (note number, clip handle,
/// marker id, ...); this struct only routes geometry through `canvas_basis`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CanvasScene<T> {
    items: Vec<CanvasItem<T>>,
}

impl<T> CanvasScene<T> {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn with_items(items: Vec<CanvasItem<T>>) -> Self {
        Self { items }
    }

    pub fn items(&self) -> &[CanvasItem<T>] {
        &self.items
    }

    pub fn push(&mut self, id: u64, start: f64, end: f64, payload: T) {
        self.items.push(CanvasItem::new(id, start, end, payload));
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Culls this scene against a real camera via `canvas_basis::visible_items`.
    pub fn visible(&self, camera: CanvasTransform) -> Vec<&CanvasItem<T>> {
        visible_scene_items(&self.items, &SceneMapping::from_camera(camera))
    }

    /// Picks the topmost item under a screen pixel via `canvas_basis::hit_test`.
    pub fn hit_test(
        &self,
        camera: CanvasTransform,
        screen_x: f64,
        tolerance_px: f64,
    ) -> Option<&CanvasItem<T>> {
        hit_test_scene(
            &self.items,
            &SceneMapping::from_camera(camera),
            screen_x,
            tolerance_px,
        )
    }

    /// Stable ID of the item under a screen pixel, for hosts with opaque data.
    pub fn hit_id(&self, camera: CanvasTransform, screen_x: f64, tolerance_px: f64) -> Option<u64> {
        self.hit_test(camera, screen_x, tolerance_px)
            .map(|item| item.id)
    }
}

/// Deterministic 2D circle physics world backed by `physics_2d` that projects
/// into a `CanvasScene` for camera culling and pointer hit-testing.
#[derive(Debug, Clone)]
pub struct ScenePhysicsWorld {
    pub bodies: Vec<crate::physics_2d::CircleBody>,
    pub bounds: [f32; 4],
    pub gravity: [f32; 2],
    pub restitution: f32,
}

impl ScenePhysicsWorld {
    pub fn new(bounds: [f32; 4], gravity: [f32; 2], restitution: f32) -> Self {
        Self {
            bodies: Vec::new(),
            bounds,
            gravity,
            restitution,
        }
    }

    pub fn push_body(&mut self, body: crate::physics_2d::CircleBody) -> usize {
        let idx = self.bodies.len();
        self.bodies.push(body);
        idx
    }

    pub fn step(&mut self, dt_sec: f32) {
        crate::physics_2d::step_physics_world(
            &mut self.bodies,
            self.bounds,
            self.gravity,
            self.restitution,
            dt_sec,
        );
    }

    /// Projects each circle body's horizontal `[x - radius, x + radius]` span into a `CanvasScene`.
    pub fn to_canvas_scene(&self) -> CanvasScene<usize> {
        let items = self
            .bodies
            .iter()
            .enumerate()
            .map(|(i, b)| {
                CanvasItem::new(
                    i as u64,
                    f64::from(b.x - b.radius),
                    f64::from(b.x + b.radius),
                    i,
                )
            })
            .collect();
        CanvasScene::with_items(items)
    }
}

/// 2D particle emitter backed by `compute_fx::ParticlePool` that projects
/// active particles into a `CanvasScene`.
#[derive(Debug, Clone)]
pub struct SceneParticleEmitter {
    pub pool: crate::compute_fx::ParticlePool,
}

impl SceneParticleEmitter {
    pub fn new(capacity: usize) -> Self {
        Self {
            pool: crate::compute_fx::ParticlePool::new(capacity),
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
        self.pool
            .spawn(x, y, vx, vy, lifetime, start_size, end_size, color);
    }

    pub fn step(&mut self, dt_sec: f32) {
        self.pool.step(dt_sec);
    }

    pub fn to_canvas_scene(&self) -> CanvasScene<[f32; 4]> {
        let items = self
            .pool
            .iter_active()
            .enumerate()
            .map(|(i, (x, _y, size, color))| {
                let half = f64::from(size * 0.5);
                CanvasItem::new(i as u64, f64::from(x) - half, f64::from(x) + half, color)
            })
            .collect();
        CanvasScene::with_items(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Camera2D;

    fn close(got: f64, want: f64, label: &str) {
        assert!(
            (got - want).abs() < 1.0e-6,
            "{label}: got {got}, want {want}"
        );
    }

    fn camera() -> CanvasTransform {
        Camera2D::new(Point2::new(500.0, 0.0), 2.0).transform(800.0, 400.0)
    }

    fn scene() -> CanvasScene<&'static str> {
        CanvasScene::with_items(vec![
            CanvasItem::new(1, 0.0, 100.0, "left"),
            CanvasItem::new(2, 400.0, 600.0, "middle"),
            CanvasItem::new(3, 900.0, 1_000.0, "right"),
        ])
    }

    #[test]
    fn real_camera_coordinates_are_mapped_by_viewport_transform() {
        let transform = camera();
        let mapping = SceneMapping::from_camera(transform);
        // Center of a 800px viewport at zoom 2 maps to world x = 500.
        close(
            mapping.value_at_screen_x(400.0),
            500.0,
            "screen center value",
        );
        close(
            mapping.screen_x_at_value(500.0),
            400.0,
            "world center pixel",
        );
        close(
            mapping.screen_x_at_value(400.0),
            transform.world_to_screen(Point2::new(400.0, 200.0)).x,
            "camera/mapping agreement",
        );
        let range = mapping.visible_range();
        close(range.start, 300.0, "visible left edge");
        close(range.end, 700.0, "visible right edge");
    }

    #[test]
    fn rotated_camera_mapping_matches_centerline_inverse() {
        let transform = Camera2D::new(Point2::new(12.0, -7.0), 2.0)
            .with_rotation(0.6)
            .transform(800.0, 400.0);
        let mapping = SceneMapping::from_camera(transform);
        for px in [0.0, 125.0, 400.0, 799.0] {
            let expected = transform.screen_to_world(Point2::new(px, 200.0)).x;
            close(
                mapping.value_at_screen_x(px),
                expected,
                "rotated screen->world centerline",
            );
            close(
                mapping.screen_x_at_value(expected),
                px,
                "rotated world->screen centerline",
            );
        }
        let range = mapping.visible_range();
        close(
            range.start,
            transform.screen_to_world(Point2::new(0.0, 200.0)).x,
            "rotated visible left",
        );
        close(
            range.end,
            transform.screen_to_world(Point2::new(800.0, 200.0)).x,
            "rotated visible right",
        );
    }

    /// A rotated camera sees world-x values beyond the horizontal centerline
    /// window (the viewport corners). Culling must use the full visible bounds
    /// so items that are visible off the centerline are not dropped.
    #[test]
    fn rotated_camera_culls_against_the_full_visible_bounds() {
        let transform = Camera2D::default()
            .with_rotation(std::f64::consts::FRAC_PI_4)
            .transform(800.0, 400.0);
        let mapping = SceneMapping::from_camera(transform);
        let items = [CanvasItem::new(1_u64, 300.0, 420.0, ())];
        assert!(
            mapping.visible_range().end < 420.0,
            "the centerline window is narrower than the corner-reaching visible bounds"
        );
        assert_eq!(visible_scene_items(&items, &mapping).len(), 1);
        assert_eq!(transform.visible_scene_items(&items).len(), 1);
        close(
            mapping.value_at_screen_x(120.0),
            transform
                .screen_to_world(Point2::new(120.0, 200.0))
                .x,
            "centerline mapping stays exact after widening the cull range",
        );
    }

    #[test]
    fn real_pointer_hit_resolves_through_canvas_basis() {
        let transform = camera();
        let scene = scene();
        let mapping = SceneMapping::from_camera(transform);
        let middle_px = mapping.screen_x_at_value(500.0);

        // Through the standalone scene API and through the live camera method.
        assert_eq!(scene.hit_id(transform, middle_px, 0.0), Some(2));
        assert_eq!(
            transform
                .hit_test_scene(scene.items(), middle_px, 0.0)
                .map(|item| item.id),
            Some(2)
        );

        // A pixel tolerance is still a pixel tolerance on the real screen.
        let edge_px = mapping.screen_x_at_value(600.0);
        assert_eq!(scene.hit_id(transform, edge_px + 4.0, 4.0), Some(2));
        assert_eq!(scene.hit_id(transform, edge_px + 5.0, 4.0), None);
        // A visible gap between two items resolves to no hit.
        assert_eq!(
            scene.hit_id(transform, mapping.screen_x_at_value(350.0), 0.0),
            None
        );
    }

    #[test]
    fn visible_items_use_the_real_camera_range_and_defaults_stay_compatible() {
        let transform = camera();
        let scene = CanvasScene::with_items(vec![
            CanvasItem::new(1, 0.0, 100.0, "off-left"),
            CanvasItem::new(2, 200.0, 320.0, "straddles"),
            CanvasItem::new(3, 500.0, 550.0, "inside"),
            CanvasItem::new(4, 900.0, 1_000.0, "off-right"),
        ]);
        let ids: Vec<u64> = transform
            .visible_scene_items(scene.items())
            .iter()
            .map(|item| item.id)
            .collect();
        assert_eq!(ids, vec![2, 3]);

        // Anchored zoom keeps the picked value under the same real pixel.
        let zoomed = transform
            .zoom_at(Point2::new(400.0, 200.0), 2.0)
            .transform(800.0, 400.0);
        let zoom_mapping = SceneMapping::from_camera(zoomed);
        close(zoom_mapping.value_at_screen_x(400.0), 500.0, "zoom anchor");
        close(
            zoom_mapping.screen_x_at_value(zoom_mapping.value_at_screen_x(610.0)),
            610.0,
            "screen round-trip after zoom",
        );
        assert_eq!(
            zoomed
                .hit_test_scene(scene.items(), 400.0, 0.0)
                .map(|i| i.id),
            Some(3)
        );

        // Default camera keeps a world-origin item pickable at screen center.
        let default = Camera2D::default().transform(640.0, 480.0);
        let origin = CanvasScene::with_items(vec![CanvasItem::new(7, 0.0, 0.0, "origin")]);
        assert_eq!(
            default
                .hit_test_scene(origin.items(), 320.0, 0.0)
                .map(|i| i.id),
            Some(7)
        );
        assert_eq!(CanvasScene::<u8>::new().items().len(), 0);
    }

    #[test]
    fn from_camera_2d_tracks_pan_and_zoom() {
        let mut cam = crate::camera_2d::Camera2D::default();
        cam.pan_by(-100.0, 0.0);
        cam.zoom_at(400.0, 300.0, 2.0);
        let mapping = SceneMapping::from_camera_2d(cam, [800.0, 600.0]);
        let [wx, _] = cam.screen_to_world(250.0, 300.0);
        assert!((mapping.value_at_screen_x(250.0) - f64::from(wx)).abs() < 1e-3);
        assert!((mapping.screen_x_at_value(f64::from(wx)) - 250.0).abs() < 1e-3);
    }

    #[test]
    fn scene_physics_world_and_particle_emitter_project_into_canvas_scene() {
        let mut world = ScenePhysicsWorld::new([0.0, 0.0, 800.0, 400.0], [0.0, 0.0], 0.8);
        world.push_body(crate::physics_2d::CircleBody::new(490.0, 200.0, 20.0, 1.0));
        world.push_body(crate::physics_2d::CircleBody::new(505.0, 200.0, 20.0, 1.0));
        world.step(0.016);
        let phys_scene = world.to_canvas_scene();
        assert_eq!(phys_scene.visible(camera()).len(), 2);

        let mut emitter = SceneParticleEmitter::new(8);
        emitter.spawn(
            500.0,
            200.0,
            10.0,
            0.0,
            1.0,
            12.0,
            4.0,
            [1.0, 0.5, 0.0, 1.0],
        );
        emitter.step(0.1);
        let particle_scene = emitter.to_canvas_scene();
        assert_eq!(particle_scene.visible(camera()).len(), 1);
    }

    #[test]
    fn rotated_camera_keeps_pixel_tolerance_in_world_units() {
        let cam = Camera2D::new(Point2::new(0.0, 0.0), 1.0)
            .with_rotation(std::f64::consts::FRAC_PI_2)
            .transform(800.0, 400.0);
        let scene = CanvasScene::with_items(vec![CanvasItem::new(1, 10.0, 20.0, "item")]);
        let screen = cam.world_to_screen(Point2::new(9.5, 0.0));
        assert_eq!(
            hit_test_scene_at(scene.items(), cam, screen.x, screen.y, 1.0).map(|item| item.id),
            Some(1),
            "a click 0.5px outside the span must still hit with a 1px tolerance"
        );
    }
}
