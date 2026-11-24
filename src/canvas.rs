//! Coordinate and camera primitives for interactive 2D canvases.
//!
//! These types are renderer-independent so the same camera can drive Ame's
//! `Canvas` callback, hit testing, selection, and editor tools.
//!
//! The live item culling / pointer pick path lives in [`scene`] and delegates to
//! `crate::canvas_basis`, so a real camera drives the same deterministic
//! screen-space decisions as the pure editing-canvas model.

#[path = "canvas_scene.rs"]
pub mod scene;
pub use scene::{CanvasScene, SceneMapping};

/// A point or vector in two-dimensional logical coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// A reusable 2D affine transform for canvas objects and hit testing.
///
/// Points map as `x' = a*x + c*y + tx` and `y' = b*x + d*y + ty`.
/// Build transforms with the constructors and combine them with
/// [`Self::then`], which applies this transform first and `next` afterward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    coefficients: [f64; 6],
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    pub const IDENTITY: Self = Self {
        coefficients: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    pub fn from_translation(offset: Point2) -> Self {
        Self {
            coefficients: [
                1.0,
                0.0,
                0.0,
                1.0,
                finite_or_zero(offset.x),
                finite_or_zero(offset.y),
            ],
        }
    }

    pub fn from_scale(x: f64, y: f64) -> Self {
        Self {
            coefficients: [finite_or_zero(x), 0.0, 0.0, finite_or_zero(y), 0.0, 0.0],
        }
    }

    pub fn from_rotation(radians: f64) -> Self {
        let (sin, cos) = finite_rotation(radians).sin_cos();
        Self {
            coefficients: [cos, sin, -sin, cos, 0.0, 0.0],
        }
    }

    /// Applies `transform` around a point that should remain fixed.
    ///
    /// This is useful for rotating or scaling an object around its center or
    /// around a pointer anchor without manually building three translations.
    pub fn around(pivot: Point2, transform: Self) -> Self {
        let pivot = finite_point(pivot);
        Self::from_translation(Point2::new(-pivot.x, -pivot.y))
            .then(transform)
            .then(Self::from_translation(pivot))
    }

    /// Applies this transform and then `next`.
    pub fn then(self, next: Self) -> Self {
        let [a, b, c, d, tx, ty] = self.coefficients;
        let [na, nb, nc, nd, ntx, nty] = next.coefficients;
        Self {
            coefficients: [
                finite_add(finite_mul(na, a), finite_mul(nc, b)),
                finite_add(finite_mul(nb, a), finite_mul(nd, b)),
                finite_add(finite_mul(na, c), finite_mul(nc, d)),
                finite_add(finite_mul(nb, c), finite_mul(nd, d)),
                finite_add(finite_add(finite_mul(na, tx), finite_mul(nc, ty)), ntx),
                finite_add(finite_add(finite_mul(nb, tx), finite_mul(nd, ty)), nty),
            ],
        }
    }

    pub fn transform_point(self, point: Point2) -> Point2 {
        let [a, b, c, d, tx, ty] = self.coefficients;
        let point = finite_point(point);
        Point2::new(
            finite_add(
                finite_add(finite_mul(a, point.x), finite_mul(c, point.y)),
                tx,
            ),
            finite_add(
                finite_add(finite_mul(b, point.x), finite_mul(d, point.y)),
                ty,
            ),
        )
    }

    /// Maps a displacement without applying translation.
    pub fn transform_vector(self, vector: Point2) -> Point2 {
        let [a, b, c, d, _, _] = self.coefficients;
        let vector = finite_point(vector);
        Point2::new(
            finite_add(finite_mul(a, vector.x), finite_mul(c, vector.y)),
            finite_add(finite_mul(b, vector.x), finite_mul(d, vector.y)),
        )
    }

    /// Returns the inverse mapping, or `None` for singular or non-finite input.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, tx, ty] = self.coefficients;
        let determinant = a * d - b * c;
        if !determinant.is_finite() || determinant.abs() <= f64::MIN_POSITIVE {
            return None;
        }
        let inverse_determinant = 1.0 / determinant;
        let ia = finite_mul(d, inverse_determinant);
        let ib = finite_mul(-b, inverse_determinant);
        let ic = finite_mul(-c, inverse_determinant);
        let id = finite_mul(a, inverse_determinant);
        Some(Self {
            coefficients: [
                ia,
                ib,
                ic,
                id,
                finite_sub(0.0, finite_add(finite_mul(ia, tx), finite_mul(ic, ty))),
                finite_sub(0.0, finite_add(finite_mul(ib, tx), finite_mul(id, ty))),
            ],
        })
    }

    /// Returns an axis-aligned bounding box around the transformed rectangle.
    pub fn transform_rect_bounds(self, min: Point2, max: Point2) -> (Point2, Point2) {
        let min = finite_point(min);
        let max = finite_point(max);
        let points = [
            Point2::new(min.x.min(max.x), min.y.min(max.y)),
            Point2::new(min.x.min(max.x), min.y.max(max.y)),
            Point2::new(min.x.max(max.x), min.y.min(max.y)),
            Point2::new(min.x.max(max.x), min.y.max(max.y)),
        ]
        .map(|point| self.transform_point(point));
        let mut bounds_min = Point2::new(f64::INFINITY, f64::INFINITY);
        let mut bounds_max = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for point in points {
            bounds_min.x = bounds_min.x.min(point.x);
            bounds_min.y = bounds_min.y.min(point.y);
            bounds_max.x = bounds_max.x.max(point.x);
            bounds_max.y = bounds_max.y.max(point.y);
        }
        (bounds_min, bounds_max)
    }

    pub fn to_affine(self) -> vello::kurbo::Affine {
        vello::kurbo::Affine::new(self.coefficients)
    }
}

/// Camera position and orientation in world space.
///
/// `center` is the world point at the center of the canvas. `zoom` is the
/// number of logical screen pixels per world unit. Positive rotation rotates
/// the camera clockwise, so world content appears counterclockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2D {
    pub center: Point2,
    pub zoom: f64,
    pub rotation: f64,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            center: Point2::ZERO,
            zoom: 1.0,
            rotation: 0.0,
        }
    }
}

impl Camera2D {
    pub const MIN_ZOOM: f64 = 0.01;
    pub const MAX_ZOOM: f64 = 1000.0;

    pub fn new(center: Point2, zoom: f64) -> Self {
        Self {
            center: finite_point(center),
            zoom: finite_zoom(zoom),
            rotation: 0.0,
        }
    }

    pub fn with_rotation(mut self, radians: f64) -> Self {
        self.rotation = if radians.is_finite() { radians } else { 0.0 };
        self
    }

    /// Returns a camera that fits a world-space axis-aligned rectangle in the
    /// viewport while preserving this camera's rotation. `padding` is measured
    /// in logical screen pixels and is applied on every edge.
    pub fn fit_bounds(
        self,
        min: Point2,
        max: Point2,
        viewport_width: f64,
        viewport_height: f64,
        padding: f64,
    ) -> Self {
        let min = finite_point(min);
        let max = finite_point(max);
        let left = min.x.min(max.x);
        let right = min.x.max(max.x);
        let top = min.y.min(max.y);
        let bottom = min.y.max(max.y);
        let width = right - left;
        let height = bottom - top;
        let rotation = finite_rotation(self.rotation);
        let (sin, cos) = rotation.sin_cos();
        let rotated_width = finite_add(cos.abs() * width, sin.abs() * height);
        let rotated_height = finite_add(sin.abs() * width, cos.abs() * height);
        let available_width =
            (finite_nonnegative(viewport_width) - 2.0 * finite_nonnegative(padding)).max(0.0);
        let available_height =
            (finite_nonnegative(viewport_height) - 2.0 * finite_nonnegative(padding)).max(0.0);
        let fit_x = if rotated_width > 0.0 {
            available_width / rotated_width
        } else {
            Self::MAX_ZOOM
        };
        let fit_y = if rotated_height > 0.0 {
            available_height / rotated_height
        } else {
            Self::MAX_ZOOM
        };
        Self {
            // Halve before adding so two large finite bounds do not overflow
            // while computing their center.
            center: Point2::new(left * 0.5 + right * 0.5, top * 0.5 + bottom * 0.5),
            zoom: finite_zoom(fit_x.min(fit_y)),
            rotation,
        }
    }

    /// Builds a coordinate mapping for a canvas with the given logical size.
    pub fn transform(self, viewport_width: f64, viewport_height: f64) -> CanvasTransform {
        CanvasTransform {
            camera: Self {
                center: finite_point(self.center),
                zoom: finite_zoom(self.zoom),
                rotation: finite_rotation(self.rotation),
            },
            viewport_width: finite_nonnegative(viewport_width),
            viewport_height: finite_nonnegative(viewport_height),
        }
    }
}

/// Converts between world-space points and a canvas slot's local logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasTransform {
    camera: Camera2D,
    viewport_width: f64,
    viewport_height: f64,
}

impl CanvasTransform {
    pub fn camera(self) -> Camera2D {
        self.camera
    }

    pub fn viewport_size(self) -> Point2 {
        Point2::new(self.viewport_width, self.viewport_height)
    }

    /// Returns the axis-aligned world-space bounds currently visible in this
    /// canvas. Use this to cull scene items before recording drawing commands.
    /// The result includes all four viewport corners, including when the camera
    /// is rotated.
    pub fn visible_world_bounds(self) -> (Point2, Point2) {
        self.screen_rect_to_world_bounds(
            Point2::ZERO,
            Point2::new(self.viewport_width, self.viewport_height),
        )
    }

    pub fn world_to_screen(self, world: Point2) -> Point2 {
        let world = finite_point(world);
        let relative = Point2::new(
            finite_sub(world.x, self.camera.center.x),
            finite_sub(world.y, self.camera.center.y),
        );
        let rotated = rotate(relative, -self.camera.rotation);
        Point2::new(
            finite_add(
                self.viewport_width * 0.5,
                finite_mul(rotated.x, self.camera.zoom),
            ),
            finite_add(
                self.viewport_height * 0.5,
                finite_mul(rotated.y, self.camera.zoom),
            ),
        )
    }

    pub fn screen_to_world(self, screen: Point2) -> Point2 {
        let screen = finite_point(screen);
        let relative = Point2::new(
            finite_div(
                finite_sub(screen.x, self.viewport_width * 0.5),
                self.camera.zoom,
            ),
            finite_div(
                finite_sub(screen.y, self.viewport_height * 0.5),
                self.camera.zoom,
            ),
        );
        let world_relative = rotate(relative, self.camera.rotation);
        Point2::new(
            finite_add(self.camera.center.x, world_relative.x),
            finite_add(self.camera.center.y, world_relative.y),
        )
    }

    /// Converts a world-space displacement to screen space, without camera translation.
    pub fn world_vector_to_screen(self, vector: Point2) -> Point2 {
        let vector = finite_point(vector);
        let rotated = rotate(vector, -self.camera.rotation);
        Point2::new(
            finite_mul(rotated.x, self.camera.zoom),
            finite_mul(rotated.y, self.camera.zoom),
        )
    }

    /// Converts a screen-space displacement to world space, without camera translation.
    pub fn screen_vector_to_world(self, vector: Point2) -> Point2 {
        rotate(
            Point2::new(
                finite_div(finite_or_zero(vector.x), self.camera.zoom),
                finite_div(finite_or_zero(vector.y), self.camera.zoom),
            ),
            self.camera.rotation,
        )
    }

    /// Returns the axis-aligned screen-space bounds of a world-space rectangle.
    pub fn world_rect_to_screen_bounds(self, min: Point2, max: Point2) -> (Point2, Point2) {
        transform_bounds(self, min, max, Self::world_to_screen)
    }

    /// Returns the axis-aligned world-space bounds covered by a screen rectangle.
    pub fn screen_rect_to_world_bounds(self, min: Point2, max: Point2) -> (Point2, Point2) {
        transform_bounds(self, min, max, Self::screen_to_world)
    }

    /// Returns the world-to-local-screen affine transform for vector drawing.
    pub fn to_affine(self) -> vello::kurbo::Affine {
        let (sin, cos) = (-self.camera.rotation).sin_cos();
        let zoom = self.camera.zoom;
        let a = zoom * cos;
        let b = zoom * sin;
        let c = -zoom * sin;
        let d = zoom * cos;
        vello::kurbo::Affine::new([
            a,
            b,
            c,
            d,
            finite_sub(
                finite_sub(
                    self.viewport_width * 0.5,
                    finite_mul(a, self.camera.center.x),
                ),
                finite_mul(c, self.camera.center.y),
            ),
            finite_sub(
                finite_sub(
                    self.viewport_height * 0.5,
                    finite_mul(b, self.camera.center.x),
                ),
                finite_mul(d, self.camera.center.y),
            ),
        ])
    }

    /// Returns the camera mapping as a composable affine transform.
    pub fn to_transform2d(self) -> Transform2D {
        let affine = self.to_affine();
        Transform2D {
            coefficients: affine.as_coeffs(),
        }
    }

    /// Camera-derived 1-D mapping shared by scene culling and hit testing.
    pub fn scene_mapping(self) -> SceneMapping {
        SceneMapping::from_camera(self)
    }

    /// Culls real canvas items to the visible range via `canvas_basis`.
    pub fn visible_scene_items<'a, T>(
        self,
        items: &'a [crate::canvas_basis::CanvasItem<T>],
    ) -> Vec<&'a crate::canvas_basis::CanvasItem<T>> {
        scene::visible_scene_items(items, &self.scene_mapping())
    }

    /// Resolves a real screen-x pixel to the topmost canvas item through
    /// `canvas_basis::hit_test`, with a pixel-space tolerance.
    pub fn hit_test_scene<'a, T>(
        self,
        items: &'a [crate::canvas_basis::CanvasItem<T>],
        screen_x: f64,
        tolerance_px: f64,
    ) -> Option<&'a crate::canvas_basis::CanvasItem<T>> {
        scene::hit_test_scene(items, &self.scene_mapping(), screen_x, tolerance_px)
    }

    /// Moves the camera by a screen-space drag delta, measured in logical pixels.
    pub fn pan_by(self, screen_delta: Point2) -> Camera2D {
        let world_delta = self.screen_vector_to_world(screen_delta);
        Camera2D {
            center: Point2::new(
                finite_sub(self.camera.center.x, world_delta.x),
                finite_sub(self.camera.center.y, world_delta.y),
            ),
            ..self.camera
        }
    }

    /// Changes zoom while keeping the world point under `screen_anchor` fixed.
    pub fn zoom_at(self, screen_anchor: Point2, factor: f64) -> Camera2D {
        let anchor = Point2::new(
            finite_or_zero(screen_anchor.x),
            finite_or_zero(screen_anchor.y),
        );
        let world_anchor = self.screen_to_world(anchor);
        let zoom = zoom_product(self.camera.zoom, finite_positive(factor, 1.0));
        let relative = Point2::new(
            finite_div(finite_sub(anchor.x, self.viewport_width * 0.5), zoom),
            finite_div(finite_sub(anchor.y, self.viewport_height * 0.5), zoom),
        );
        let camera_offset = rotate(relative, self.camera.rotation);
        Camera2D {
            center: Point2::new(
                finite_sub(world_anchor.x, camera_offset.x),
                finite_sub(world_anchor.y, camera_offset.y),
            ),
            zoom,
            ..self.camera
        }
    }
}

fn transform_bounds(
    transform: CanvasTransform,
    min: Point2,
    max: Point2,
    map: fn(CanvasTransform, Point2) -> Point2,
) -> (Point2, Point2) {
    let min = finite_point(min);
    let max = finite_point(max);
    let points = [
        Point2::new(min.x.min(max.x), min.y.min(max.y)),
        Point2::new(min.x.min(max.x), min.y.max(max.y)),
        Point2::new(min.x.max(max.x), min.y.min(max.y)),
        Point2::new(min.x.max(max.x), min.y.max(max.y)),
    ]
    .map(|point| map(transform, point));
    let mut bounds_min = Point2::new(f64::INFINITY, f64::INFINITY);
    let mut bounds_max = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for point in points {
        bounds_min.x = bounds_min.x.min(point.x);
        bounds_min.y = bounds_min.y.min(point.y);
        bounds_max.x = bounds_max.x.max(point.x);
        bounds_max.y = bounds_max.y.max(point.y);
    }
    (bounds_min, bounds_max)
}

fn rotate(point: Point2, radians: f64) -> Point2 {
    let (sin, cos) = radians.sin_cos();
    Point2::new(
        finite_sub(finite_mul(point.x, cos), finite_mul(point.y, sin)),
        finite_add(finite_mul(point.x, sin), finite_mul(point.y, cos)),
    )
}

fn finite_point(point: Point2) -> Point2 {
    Point2::new(finite_or_zero(point.x), finite_or_zero(point.y))
}

fn finite_rotation(rotation: f64) -> f64 {
    if rotation.is_finite() { rotation } else { 0.0 }
}

fn finite_result(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else if value.is_nan() {
        0.0
    } else if value.is_sign_negative() {
        -f64::MAX
    } else {
        f64::MAX
    }
}

fn finite_add(left: f64, right: f64) -> f64 {
    finite_result(left + right)
}

fn finite_sub(left: f64, right: f64) -> f64 {
    finite_result(left - right)
}

fn finite_mul(left: f64, right: f64) -> f64 {
    finite_result(left * right)
}

fn finite_div(left: f64, right: f64) -> f64 {
    finite_result(left / right)
}

fn finite_zoom(zoom: f64) -> f64 {
    if zoom.is_finite() {
        zoom.clamp(Camera2D::MIN_ZOOM, Camera2D::MAX_ZOOM)
    } else {
        1.0
    }
}

fn finite_nonnegative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn finite_positive(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

fn zoom_product(zoom: f64, factor: f64) -> f64 {
    if factor >= Camera2D::MAX_ZOOM / zoom {
        Camera2D::MAX_ZOOM
    } else if factor <= Camera2D::MIN_ZOOM / zoom {
        Camera2D::MIN_ZOOM
    } else {
        zoom * factor
    }
}

fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} != {b}");
    }

    #[test]
    fn object_transforms_compose_in_order_and_round_trip_through_inverse() {
        let local_to_world = Transform2D::from_scale(2.0, 0.5)
            .then(Transform2D::from_rotation(0.37))
            .then(Transform2D::from_translation(Point2::new(120.0, -35.0)));
        let local = Point2::new(-18.5, 92.25);
        let world = local_to_world.transform_point(local);
        let restored = local_to_world.inverse().unwrap().transform_point(world);
        close(restored.x, local.x);
        close(restored.y, local.y);

        let vector = local_to_world.transform_vector(Point2::new(1.0, 0.0));
        let origin = local_to_world.transform_point(Point2::ZERO);
        let endpoint = local_to_world.transform_point(Point2::new(1.0, 0.0));
        close(vector.x, endpoint.x - origin.x);
        close(vector.y, endpoint.y - origin.y);
    }

    #[test]
    fn singular_object_transform_has_no_inverse() {
        assert!(Transform2D::from_scale(1.0, 0.0).inverse().is_none());
    }

    #[test]
    fn object_transform_around_pivot_keeps_anchor_fixed() {
        let pivot = Point2::new(24.0, -17.0);
        let transform = Transform2D::around(
            pivot,
            Transform2D::from_scale(1.8, 0.7).then(Transform2D::from_rotation(0.6)),
        );
        let mapped = transform.transform_point(pivot);
        close(mapped.x, pivot.x);
        close(mapped.y, pivot.y);
    }

    #[test]
    fn camera_affine_can_join_object_transforms() {
        let camera = Camera2D::new(Point2::new(10.0, -8.0), 1.75)
            .with_rotation(0.2)
            .transform(640.0, 480.0);
        let object = Transform2D::from_translation(Point2::new(45.0, 18.0))
            .then(Transform2D::from_rotation(-0.1));
        let world = Point2::new(12.0, 21.0);
        let expected = camera.world_to_screen(object.transform_point(world));
        let actual = camera
            .to_transform2d()
            .transform_point(object.transform_point(world));
        close(actual.x, expected.x);
        close(actual.y, expected.y);
    }

    #[test]
    fn world_and_screen_coordinates_round_trip_with_rotation_and_zoom() {
        let transform = Camera2D::new(Point2::new(120.0, -35.0), 2.75)
            .with_rotation(0.43)
            .transform(900.0, 600.0);
        let world = Point2::new(-18.5, 92.25);
        let restored = transform.screen_to_world(transform.world_to_screen(world));
        close(restored.x, world.x);
        close(restored.y, world.y);
        let affine = transform.to_affine() * vello::kurbo::Point::new(world.x, world.y);
        let screen = transform.world_to_screen(world);
        close(affine.x, screen.x);
        close(affine.y, screen.y);
    }

    #[test]
    fn anchored_zoom_keeps_the_world_point_under_the_cursor() {
        let transform = Camera2D::new(Point2::new(15.0, 40.0), 1.5)
            .with_rotation(-0.2)
            .transform(800.0, 500.0);
        let cursor = Point2::new(173.0, 411.0);
        let anchor_before = transform.screen_to_world(cursor);
        let zoomed = transform.zoom_at(cursor, 2.0).transform(800.0, 500.0);
        let anchor_after = zoomed.screen_to_world(cursor);
        close(anchor_before.x, anchor_after.x);
        close(anchor_before.y, anchor_after.y);
    }

    #[test]
    fn visible_world_bounds_follow_camera_zoom_and_rotation() {
        let camera = Camera2D::new(Point2::ZERO, 2.0);
        let unrotated = camera.transform(200.0, 100.0).visible_world_bounds();
        assert!((unrotated.0.x + 50.0).abs() < 1e-9);
        assert!((unrotated.0.y + 25.0).abs() < 1e-9);
        assert!((unrotated.1.x - 50.0).abs() < 1e-9);
        assert!((unrotated.1.y - 25.0).abs() < 1e-9);

        let rotated = camera
            .with_rotation(std::f64::consts::FRAC_PI_2)
            .transform(200.0, 100.0)
            .visible_world_bounds();
        assert!((rotated.0.x + 25.0).abs() < 1e-9);
        assert!((rotated.0.y + 50.0).abs() < 1e-9);
        assert!((rotated.1.x - 25.0).abs() < 1e-9);
        assert!((rotated.1.y - 50.0).abs() < 1e-9);
    }

    #[test]
    fn pan_tracks_screen_delta_and_zoom_is_bounded() {
        let transform = Camera2D::default().transform(500.0, 300.0);
        let panned = transform.pan_by(Point2::new(40.0, -25.0));
        assert_eq!(panned.center, Point2::new(-40.0, 25.0));
        assert_eq!(
            transform.zoom_at(Point2::ZERO, 1e9).zoom,
            Camera2D::MAX_ZOOM
        );
        assert_eq!(transform.zoom_at(Point2::ZERO, 0.0).zoom, 1.0);
    }

    #[test]
    fn anchored_zoom_saturates_at_limits_without_overflow_fallback() {
        let transform = Camera2D::new(Point2::ZERO, 2.0).transform(800.0, 500.0);
        assert_eq!(
            transform.zoom_at(Point2::ZERO, f64::MAX).zoom,
            Camera2D::MAX_ZOOM
        );
        assert_eq!(
            transform.zoom_at(Point2::ZERO, f64::MIN_POSITIVE).zoom,
            Camera2D::MIN_ZOOM
        );
    }

    #[test]
    fn extreme_finite_coordinates_keep_canvas_mappings_finite() {
        let transform = Camera2D::new(Point2::new(-f64::MAX, f64::MAX), Camera2D::MIN_ZOOM)
            .with_rotation(0.7)
            .transform(800.0, 600.0);
        let screen = transform.world_to_screen(Point2::new(f64::MAX, -f64::MAX));
        let world = transform.screen_to_world(Point2::new(f64::MAX, -f64::MAX));
        let panned = transform.pan_by(Point2::new(f64::MAX, -f64::MAX));
        for value in [
            screen.x,
            screen.y,
            world.x,
            world.y,
            panned.center.x,
            panned.center.y,
        ] {
            assert!(
                value.is_finite(),
                "non-finite camera mapping result: {value}"
            );
        }

        let fit = Camera2D {
            center: Point2::ZERO,
            zoom: 1.0,
            rotation: f64::NAN,
        }
        .fit_bounds(Point2::ZERO, Point2::new(100.0, 80.0), 800.0, 600.0, 16.0);
        assert_eq!(fit.rotation, 0.0);
        assert!(fit.zoom.is_finite());
    }

    #[test]
    fn non_finite_mapping_inputs_are_treated_as_zero_coordinates() {
        let transform = Camera2D::new(Point2::new(10.0, 20.0), 2.0).transform(100.0, 100.0);
        let invalid = Point2::new(f64::NAN, f64::INFINITY);
        assert_eq!(
            transform.world_to_screen(invalid),
            transform.world_to_screen(Point2::ZERO)
        );
        assert_eq!(
            transform.screen_to_world(invalid),
            transform.screen_to_world(Point2::ZERO)
        );
        assert_eq!(transform.world_vector_to_screen(invalid), Point2::ZERO);
        assert_eq!(transform.screen_vector_to_world(invalid), Point2::ZERO);
    }

    #[test]
    fn fit_bounds_keeps_center_finite_for_large_finite_coordinates() {
        let camera = Camera2D::default().fit_bounds(
            Point2::new(1.0e308, 1.0e308),
            Point2::new(1.2e308, 1.2e308),
            800.0,
            600.0,
            16.0,
        );
        assert!(camera.center.x.is_finite());
        assert!(camera.center.y.is_finite());
        assert!(camera.zoom.is_finite());
        assert!((camera.center.x / 1.0e308 - 1.1).abs() < 1e-12);
        assert!((camera.center.y / 1.0e308 - 1.1).abs() < 1e-12);
    }
}
