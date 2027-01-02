//! Platform native surface / embedded view slot contract (e.g. Android GeckoView) (#810).
//!
//! Provides a pure, deterministic geometry, lifecycle, and pointer-routing
//! contract so hosts can embed a native `SurfaceView` / `TextureView` / `UIView`
//! beneath AmeUI floating chrome (bottom pills, URL sheets, frosted menus)
//! while guaranteeing overlays receive pointer events first.

/// Stable identifier for a host-managed native surface slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeSurfaceId(pub u64);

/// Underlying OS surface technology used to host the embedded view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeSurfaceBackend {
    #[default]
    AndroidSurfaceView,
    AndroidTextureView,
    IosUiView,
    Other,
}

/// Z-order placement relative to AmeUI chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeSurfaceLayer {
    /// Positioned beneath AmeUI overlays so pills/sheets float cleanly above.
    #[default]
    Underlay,
    /// Positioned above AmeUI content.
    Overlay,
}

/// Coordinated visibility/lifecycle state across orientation changes and
/// foreground/background transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeSurfaceVisibility {
    #[default]
    Visible,
    Hidden,
    Suspended,
}

/// Logical-pixel rectangle for a native surface or overlay occlusion region.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NativeSurfaceRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl NativeSurfaceRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        if !self.is_valid() || !px.is_finite() || !py.is_finite() {
            return false;
        }
        px >= self.x && py >= self.y && px < self.x + self.width && py < self.y + self.height
    }

    /// Returns the rectangle area in square logical pixels, or `0.0` when invalid.
    #[must_use]
    pub fn area(&self) -> f32 {
        if self.is_valid() {
            self.width * self.height
        } else {
            0.0
        }
    }
}

/// Result of hit-testing a pointer coordinate against a native surface slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSurfacePointerTarget {
    /// An AmeUI overlay sitting above the surface claimed the event.
    Overlay,
    /// The embedded native surface should receive the event.
    NativeSurface(NativeSurfaceId),
    /// Neither an overlay nor the active clipped surface covers the point.
    Host,
}

/// Contract describing an embedded native surface slot, its clipping, lifecycle,
/// and floating AmeUI overlay occlusion regions.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeSurfaceSlot {
    pub id: NativeSurfaceId,
    pub backend: NativeSurfaceBackend,
    pub bounds: NativeSurfaceRect,
    pub layer: NativeSurfaceLayer,
    pub visibility: NativeSurfaceVisibility,
    pub clip_bounds: Option<NativeSurfaceRect>,
    pub corner_radius: f32,
    pub overlay_hit_regions: Vec<NativeSurfaceRect>,
}

impl NativeSurfaceSlot {
    pub fn new(
        id: NativeSurfaceId,
        backend: NativeSurfaceBackend,
        bounds: NativeSurfaceRect,
    ) -> Self {
        Self {
            id,
            backend,
            bounds,
            layer: NativeSurfaceLayer::Underlay,
            visibility: NativeSurfaceVisibility::Visible,
            clip_bounds: None,
            corner_radius: 0.0,
            overlay_hit_regions: Vec::new(),
        }
    }

    /// Returns the effective clipped visible bounds, or `None` when hidden,
    /// suspended, or degenerate.
    pub fn effective_bounds(&self) -> Option<NativeSurfaceRect> {
        if self.visibility != NativeSurfaceVisibility::Visible || !self.bounds.is_valid() {
            return None;
        }
        match self.clip_bounds {
            Some(clip) => intersect_surface_rects(self.bounds, clip),
            None => Some(self.bounds),
        }
    }

    /// Routes a pointer coordinate according to `self.layer`:
    /// - `Underlay`: AmeUI `overlay_hit_regions` take precedence over the surface.
    /// - `Overlay`: the visible clipped native surface takes precedence over
    ///   AmeUI `overlay_hit_regions` beneath it.
    pub fn route_pointer(&self, x: f32, y: f32) -> NativeSurfacePointerTarget {
        let in_surface = self
            .effective_bounds()
            .is_some_and(|bounds| bounds.contains(x, y));
        let in_overlay = self
            .overlay_hit_regions
            .iter()
            .any(|region| region.contains(x, y));
        match self.layer {
            NativeSurfaceLayer::Underlay => {
                if in_overlay {
                    NativeSurfacePointerTarget::Overlay
                } else if in_surface {
                    NativeSurfacePointerTarget::NativeSurface(self.id)
                } else {
                    NativeSurfacePointerTarget::Host
                }
            }
            NativeSurfaceLayer::Overlay => {
                if in_surface {
                    NativeSurfacePointerTarget::NativeSurface(self.id)
                } else if in_overlay {
                    NativeSurfacePointerTarget::Overlay
                } else {
                    NativeSurfacePointerTarget::Host
                }
            }
        }
    }

    /// Updates surface dimensions if both are finite and non-negative.
    pub fn resize(&mut self, width: f32, height: f32) -> bool {
        if !width.is_finite() || !height.is_finite() || width < 0.0 || height < 0.0 {
            return false;
        }
        self.bounds.width = width;
        self.bounds.height = height;
        true
    }

    /// Transitions visibility/lifecycle state (e.g. background pause/resume).
    pub fn set_visibility(&mut self, visibility: NativeSurfaceVisibility) {
        self.visibility = visibility;
    }

    /// Returns `true` when the surface is currently in the `Visible` lifecycle state.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        matches!(self.visibility, NativeSurfaceVisibility::Visible)
    }

    /// Clears all registered AmeUI overlay hit-test regions.
    /// Shrinks the visible slot height by a non-negative software-keyboard / IME inset.
    pub fn with_bottom_ime_inset(&self, inset_px: f32) -> NativeSurfaceRect {
        if !self.bounds.is_valid() || !inset_px.is_finite() || inset_px <= 0.0 {
            return self.bounds;
        }
        let height = (self.bounds.height - inset_px).max(0.0);
        NativeSurfaceRect::new(self.bounds.x, self.bounds.y, self.bounds.width, height)
    }

    pub fn clear_overlay_hit_regions(&mut self) {
        self.overlay_hit_regions.clear();
    }
}

/// Intersection of two surface rectangles, returning `None` for non-finite,
/// degenerate, or disjoint inputs.
pub fn intersect_surface_rects(
    a: NativeSurfaceRect,
    b: NativeSurfaceRect,
) -> Option<NativeSurfaceRect> {
    if !a.is_valid() || !b.is_valid() {
        return None;
    }
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    let rect = NativeSurfaceRect::new(left, top, right - left, bottom - top);
    rect.is_valid().then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underlay_surface_routes_overlays_first_and_respects_clipping() {
        let mut slot = NativeSurfaceSlot::new(
            NativeSurfaceId(7),
            NativeSurfaceBackend::AndroidSurfaceView,
            NativeSurfaceRect::new(0.0, 0.0, 400.0, 800.0),
        );
        // Clip to safe content area below status bar.
        slot.clip_bounds = Some(NativeSurfaceRect::new(0.0, 48.0, 400.0, 700.0));
        // Floating bottom URL pill overlaps the lower region.
        slot.overlay_hit_regions
            .push(NativeSurfaceRect::new(24.0, 680.0, 352.0, 56.0));

        assert_eq!(
            slot.route_pointer(200.0, 700.0),
            NativeSurfacePointerTarget::Overlay
        );
        assert_eq!(
            slot.route_pointer(200.0, 300.0),
            NativeSurfacePointerTarget::NativeSurface(NativeSurfaceId(7))
        );
        // Clipped out region above y=48 goes to host.
        assert_eq!(
            slot.route_pointer(200.0, 20.0),
            NativeSurfacePointerTarget::Host
        );

        // Background/suspended surface stops receiving pointer events.
        slot.set_visibility(NativeSurfaceVisibility::Suspended);
        assert_eq!(slot.effective_bounds(), None);
        assert_eq!(
            slot.route_pointer(200.0, 300.0),
            NativeSurfacePointerTarget::Host
        );
    }

    #[test]
    fn overlay_layer_surface_claims_pointer_before_overlay_regions() {
        let mut slot = NativeSurfaceSlot::new(
            NativeSurfaceId(9),
            NativeSurfaceBackend::IosUiView,
            NativeSurfaceRect::new(0.0, 0.0, 320.0, 240.0),
        );
        slot.layer = NativeSurfaceLayer::Overlay;
        slot.overlay_hit_regions
            .push(NativeSurfaceRect::new(0.0, 0.0, 400.0, 400.0));

        assert_eq!(
            slot.route_pointer(100.0, 100.0),
            NativeSurfacePointerTarget::NativeSurface(NativeSurfaceId(9))
        );
        assert_eq!(
            slot.route_pointer(350.0, 100.0),
            NativeSurfacePointerTarget::Overlay
        );
        slot.set_visibility(NativeSurfaceVisibility::Hidden);
        assert_eq!(
            slot.route_pointer(100.0, 100.0),
            NativeSurfacePointerTarget::Overlay
        );
    }

    #[test]
    fn resize_and_intersection_fail_closed_on_invalid_inputs() {
        let mut slot = NativeSurfaceSlot::new(
            NativeSurfaceId(1),
            NativeSurfaceBackend::AndroidTextureView,
            NativeSurfaceRect::new(0.0, 0.0, 300.0, 600.0),
        );
        assert!(!slot.resize(-10.0, 400.0));
        assert!(!slot.resize(f32::NAN, 400.0));
        assert!(slot.resize(390.0, 844.0));
        assert_eq!(slot.bounds.width, 390.0);
        assert_eq!(slot.bounds.height, 844.0);

        let a = NativeSurfaceRect::new(0.0, 0.0, 100.0, 100.0);
        let disjoint = NativeSurfaceRect::new(120.0, 0.0, 50.0, 50.0);
        assert_eq!(intersect_surface_rects(a, disjoint), None);
        assert_eq!(
            intersect_surface_rects(a, NativeSurfaceRect::new(20.0, 30.0, 100.0, 50.0)),
            Some(NativeSurfaceRect::new(20.0, 30.0, 80.0, 50.0))
        );
        assert_eq!(a.area(), 10_000.0);
        assert_eq!(NativeSurfaceRect::new(0.0, 0.0, -5.0, 10.0).area(), 0.0);

        assert!(slot.is_visible());
        slot.set_visibility(NativeSurfaceVisibility::Hidden);
        assert!(!slot.is_visible());
        slot.overlay_hit_regions.push(a);
        slot.clear_overlay_hit_regions();
        assert!(slot.overlay_hit_regions.is_empty());
    }
}
