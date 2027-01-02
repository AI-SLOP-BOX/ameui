//! REQ-529: pure client-side-decoration (CSD) window model.
//!
//! This is the policy half of two `.ame` features:
//!
//! * `WindowDragArea` / `.window_drag(true)` — a left press on a toolbar blank
//!   area produces a [`DragIntent::StartWindowDrag`], which a host turns into a
//!   single `window.drag_window()` (Wayland `xdg_toplevel::move`) call.
//!   Interactive controls and `.window_drag(false)` regions never do; controls
//!   win over an overlapping drag area regardless of declaration order, and an
//!   opt-out punches a hole in an enclosing drag strip.
//! * `window { corner_radius: N; shadow: bool }` — [`csd_spec`] validates the two
//!   declared fields and folds `shadow: true` into a shader-side blur/offset
//!   [`Shadow`]. The radius is clamped to half the shorter window side before a
//!   paint pass uses it, and the rounded-corner cutout is part of hit testing so
//!   the transparent corner pixels cannot start a window drag.
//!
//! ```
//! use ame_ui::csd_window::*;
//!
//! // A toolbar strip with a button inside it: the button swallows the press.
//! let mut hits = DragAreaSet::new();
//! hits.drag_area(Rect::new(0.0, 0.0, 320.0, 40.0));
//! hits.control(Rect::new(8.0, 4.0, 60.0, 28.0));
//! assert_eq!(
//!     hits.drag_at(200.0, 20.0),
//!     DragIntent::StartWindowDrag { area: AreaId(1) }
//! );
//! assert!(matches!(hits.drag_at(20.0, 12.0), DragIntent::Control { .. }));
//!
//! let spec = csd_spec(12.0, true).expect("valid CSD spec");
//! assert_eq!(spec.corner_radius, 12.0);
//! assert_eq!(spec.shadow.map(|s| s.blur), Some(16.0));
//! ```
//!
//! HONEST SCOPE / RESIDUAL: no winit `Window`, no Wayland/X11 surface, no Vello
//! paint pass and no `.ame` parser/lowering live here. This module only decides
//! *whether* a press starts a window drag and *what* a valid CSD spec is. A host
//! adapter must register its real hit regions, dispatch `drag_window()` on the
//! returned intent, and draw the rounded clip + shadow using [`CsdSpec`]. No
//! resize-handle edges, maximize/minimize buttons or drop-shadow colour are
//! modeled; corner anti-aliasing and GPU blur are renderer concerns.

/// Window-local logical-pixel rectangle. Containment is half-open:
/// `[x, x + width) × [y, y + height)`, so the left/top edges are inside and the
/// right/bottom edges are outside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Half-open hit test. Empty/negative/non-finite rectangles contain nothing,
    /// and a non-finite point never matches.
    pub fn contains(self, x: f32, y: f32) -> bool {
        if !(self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && x.is_finite()
            && y.is_finite())
        {
            return false;
        }
        let dx = x - self.x;
        let dy = y - self.y;
        self.width > 0.0
            && self.height > 0.0
            && dx >= 0.0
            && dx < self.width
            && dy >= 0.0
            && dy < self.height
    }

    /// Converts this rectangle to [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::from_origin_size(
            (f64::from(self.x), f64::from(self.y)),
            (f64::from(self.width), f64::from(self.height)),
        )
    }

    /// Builds a [`Rect`] from a [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(
            rect.x0 as f32,
            rect.y0 as f32,
            rect.width() as f32,
            rect.height() as f32,
        )
    }
}

impl From<Rect> for vello::kurbo::Rect {
    fn from(rect: Rect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for Rect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// The pointer button a press arrived on. Only [`PointerButton::Left`] may
/// start a window drag; right/middle presses keep their normal meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}

/// Stable identity of a declared hit region, assigned by [`DragAreaSet`] in
/// declaration order (starting at 1). Ids are never reused within a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AreaId(pub usize);

impl AreaId {
    pub fn get(self) -> usize {
        self.0
    }
}

impl std::fmt::Display for AreaId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "area-{}", self.0)
    }
}

/// A declared `.window_drag(true|false)` region. `new` defaults to `true` (a
/// blank toolbar area); calling `.window_drag(false)` opts the region out so a
/// press there falls through to normal hit testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowDragArea {
    /// Assigned by the owning [`DragAreaSet`]. A standalone descriptor keeps
    /// `AreaId(0)` until it is registered with [`WindowDragArea::with_id`].
    pub id: AreaId,
    pub rect: Rect,
    pub window_drag: bool,
}

impl WindowDragArea {
    /// A drag-enabled blank area (the `.window_drag(true)` default).
    pub fn new(rect: Rect) -> Self {
        Self {
            id: AreaId(0),
            rect,
            window_drag: true,
        }
    }

    /// The `.window_drag(true|false)` modifier. `false` makes the region passive.
    pub fn window_drag(mut self, enabled: bool) -> Self {
        self.window_drag = enabled;
        self
    }

    pub fn with_id(mut self, id: AreaId) -> Self {
        self.id = id;
        self
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        self.rect.contains(x, y)
    }

    /// This area alone: a left press starts a window drag only when the point is
    /// inside a drag-enabled region. Interactive controls are considered by the
    /// owning [`DragAreaSet`], not by a standalone area.
    pub fn drag_at(self, x: f32, y: f32) -> DragIntent {
        if self.window_drag && self.contains(x, y) {
            DragIntent::StartWindowDrag { area: self.id }
        } else {
            DragIntent::NoDrag
        }
    }
}

/// An interactive widget inside (or near) a drag area — a button, text field,
/// etc. A press here belongs to the widget, never to the window manager.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlArea {
    pub id: AreaId,
    pub rect: Rect,
}

/// What a left press should do. A host calls `window.drag_window()` on exactly
/// [`DragIntent::StartWindowDrag`] and does nothing for the other two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragIntent {
    /// A `.window_drag(true)` blank area was hit: start the OS window drag.
    StartWindowDrag { area: AreaId },
    /// An interactive control was hit: let the widget own the gesture.
    Control { area: AreaId },
    /// No window drag: outside every area, on a `.window_drag(false)` area, on a
    /// rounded-corner cutout, or a non-left button.
    NoDrag,
}

impl DragIntent {
    pub fn starts_window_drag(self) -> bool {
        matches!(self, Self::StartWindowDrag { .. })
    }

    pub fn area(self) -> Option<AreaId> {
        match self {
            Self::StartWindowDrag { area } | Self::Control { area } => Some(area),
            Self::NoDrag => None,
        }
    }
}

/// Registry of drag areas and interactive controls for one window. Interactive
/// controls always beat drag areas, independent of declaration order.
#[derive(Clone, Debug)]
pub struct DragAreaSet {
    next_id: usize,
    drag_areas: Vec<WindowDragArea>,
    controls: Vec<ControlArea>,
}

impl Default for DragAreaSet {
    fn default() -> Self {
        Self {
            next_id: 1,
            drag_areas: Vec::new(),
            controls: Vec::new(),
        }
    }
}

impl DragAreaSet {
    pub fn new() -> Self {
        Self::default()
    }

    fn fresh_id(&mut self) -> AreaId {
        let id = AreaId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Declare a region with the `.window_drag(true|false)` modifier. `false`
    /// opts the region out and blocks any drag area underneath it.
    pub fn window_drag(&mut self, rect: Rect, enabled: bool) -> AreaId {
        let id = self.fresh_id();
        self.drag_areas
            .push(WindowDragArea::new(rect).with_id(id).window_drag(enabled));
        id
    }

    /// Shorthand for `.window_drag(true)`.
    pub fn drag_area(&mut self, rect: Rect) -> AreaId {
        self.window_drag(rect, true)
    }

    /// Declare an interactive control that swallows a press over its rect.
    pub fn control(&mut self, rect: Rect) -> AreaId {
        let id = self.fresh_id();
        self.controls.push(ControlArea { id, rect });
        id
    }

    pub fn drag_areas(&self) -> &[WindowDragArea] {
        &self.drag_areas
    }

    pub fn controls(&self) -> &[ControlArea] {
        &self.controls
    }

    pub fn len(&self) -> usize {
        self.drag_areas.len() + self.controls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Left-press hit test (the common case).
    pub fn drag_at(&self, x: f32, y: f32) -> DragIntent {
        self.drag_at_button(x, y, PointerButton::Left)
    }

    /// Hit test for a specific button. Only a left press can start a drag.
    ///
    /// Controls are checked first so a button stacked on a toolbar blank area
    /// always wins, regardless of which was declared first. An explicit
    /// `.window_drag(false)` region then punches a hole in any enclosing drag
    /// strip: an opt-out that could be overridden by a parent strip would be
    /// useless.
    pub fn drag_at_button(&self, x: f32, y: f32, button: PointerButton) -> DragIntent {
        if button != PointerButton::Left {
            return DragIntent::NoDrag;
        }
        for control in &self.controls {
            if control.rect.contains(x, y) {
                return DragIntent::Control { area: control.id };
            }
        }
        for area in &self.drag_areas {
            if !area.window_drag && area.rect.contains(x, y) {
                return DragIntent::NoDrag;
            }
        }
        for area in &self.drag_areas {
            if area.window_drag && area.rect.contains(x, y) {
                return DragIntent::StartWindowDrag { area: area.id };
            }
        }
        DragIntent::NoDrag
    }
}

// ---------------------------------------------------------------------------
// CSD spec: corner radius + shadow blur/offset, validated
// ---------------------------------------------------------------------------

/// Default soft drop shadow used when `.ame` declares only `shadow: true`.
pub const DEFAULT_SHADOW_BLUR: f32 = 16.0;
pub const DEFAULT_SHADOW_OFFSET_X: f32 = 0.0;
pub const DEFAULT_SHADOW_OFFSET_Y: f32 = 8.0;

/// Shader-side drop shadow: Gaussian blur radius and pixel offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub blur: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Shadow {
    pub fn new(blur: f32, offset_x: f32, offset_y: f32) -> Self {
        Self {
            blur,
            offset_x,
            offset_y,
        }
    }

    /// The default used for `window { shadow: true }`.
    pub fn default_drop_shadow() -> Self {
        Self::new(
            DEFAULT_SHADOW_BLUR,
            DEFAULT_SHADOW_OFFSET_X,
            DEFAULT_SHADOW_OFFSET_Y,
        )
    }

    pub fn validate(self) -> Result<(), CsdSpecError> {
        if !self.blur.is_finite() {
            return Err(CsdSpecError::NonFiniteShadowBlur);
        }
        if self.blur < 0.0 {
            return Err(CsdSpecError::NegativeShadowBlur);
        }
        if !self.offset_x.is_finite() || !self.offset_y.is_finite() {
            return Err(CsdSpecError::NonFiniteShadowOffset);
        }
        Ok(())
    }

    /// Transparent margin a renderer must reserve around the window so the
    /// blurred, offset shadow is not clipped. Finite and non-negative for every
    /// [`Shadow`] that passes [`Self::validate`].
    pub fn padding(self) -> f32 {
        let blur = self.blur.max(0.0);
        let offset = self.offset_x.abs().max(self.offset_y.abs());
        (blur + offset).ceil()
    }
}

impl Default for Shadow {
    fn default() -> Self {
        Self::default_drop_shadow()
    }
}

/// Validation failures for a CSD spec. Failed construction never yields a spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsdSpecError {
    NonFiniteCornerRadius,
    NegativeCornerRadius,
    NonFiniteShadowBlur,
    NegativeShadowBlur,
    NonFiniteShadowOffset,
    InvalidWindowSize,
}

impl std::fmt::Display for CsdSpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::NonFiniteCornerRadius => "corner radius must be finite",
            Self::NegativeCornerRadius => "corner radius must be non-negative",
            Self::NonFiniteShadowBlur => "shadow blur must be finite",
            Self::NegativeShadowBlur => "shadow blur must be non-negative",
            Self::NonFiniteShadowOffset => "shadow offset must be finite",
            Self::InvalidWindowSize => "window size must be finite and positive",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for CsdSpecError {}

/// Validated CSD drawing spec. `shadow: None` means a square, shadowless window;
/// `shadow: Some(..)` carries the blur/offset a paint pass samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CsdSpec {
    pub corner_radius: f32,
    pub shadow: Option<Shadow>,
}

impl CsdSpec {
    /// Build from the two `.ame` fields, using the default drop shadow when
    /// `shadow` is true.
    pub fn new(corner_radius: f32, shadow: bool) -> Result<Self, CsdSpecError> {
        csd_spec(corner_radius, shadow)
    }

    /// Build with an explicit shader-side shadow (e.g. a theme override).
    pub fn with_shadow(corner_radius: f32, shadow: Shadow) -> Result<Self, CsdSpecError> {
        csd_spec_with_shadow(corner_radius, shadow)
    }

    pub fn validate(&self) -> Result<(), CsdSpecError> {
        if !self.corner_radius.is_finite() {
            return Err(CsdSpecError::NonFiniteCornerRadius);
        }
        if self.corner_radius < 0.0 {
            return Err(CsdSpecError::NegativeCornerRadius);
        }
        if let Some(shadow) = self.shadow {
            shadow.validate()?;
        }
        Ok(())
    }

    /// Radius a paint pass should actually use: clamped to half the shorter
    /// side so opposite corners can never overlap. A non-finite/degenerate size
    /// yields 0 (no rounding) rather than a NaN reaching the shader.
    pub fn effective_corner_radius(self, width: f32, height: f32) -> f32 {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return 0.0;
        }
        self.corner_radius.max(0.0).min(width.min(height) * 0.5)
    }

    /// True when `(x, y)` falls in a rounded-corner cutout or outside the
    /// window: transparent pixels that must not start a window drag.
    pub fn outside_visible_shape(self, x: f32, y: f32, width: f32, height: f32) -> bool {
        if !(x.is_finite() && y.is_finite())
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return true;
        }
        if x < 0.0 || y < 0.0 || x >= width || y >= height {
            return true;
        }
        let radius = self.effective_corner_radius(width, height);
        if radius <= 0.0 {
            return false;
        }
        let left = x < radius;
        let right = x > width - radius;
        let top = y < radius;
        let bottom = y > height - radius;
        if (left || right) && (top || bottom) {
            let cx = if left { radius } else { width - radius };
            let cy = if top { radius } else { height - radius };
            let dx = x - cx;
            let dy = y - cy;
            return dx * dx + dy * dy > radius * radius;
        }
        false
    }
}

/// Validate and build a CSD spec from `window { corner_radius: N; shadow: bool }`.
pub fn csd_spec(corner_radius: f32, shadow: bool) -> Result<CsdSpec, CsdSpecError> {
    let spec = CsdSpec {
        corner_radius,
        shadow: shadow.then(Shadow::default),
    };
    spec.validate()?;
    Ok(spec)
}

/// [`csd_spec`] with a theme-supplied shadow instead of the default.
pub fn csd_spec_with_shadow(corner_radius: f32, shadow: Shadow) -> Result<CsdSpec, CsdSpecError> {
    let spec = CsdSpec {
        corner_radius,
        shadow: Some(shadow),
    };
    spec.validate()?;
    Ok(spec)
}

/// One CSD window: its validated spec, its size, and its toolbar hit regions.
/// `drag_at` combines the two halves — a press in the rounded-corner cutout can
/// never start a window drag even if a drag area covers it.
#[derive(Clone, Debug)]
pub struct CsdWindow {
    width: f32,
    height: f32,
    drag_areas: DragAreaSet,
    spec: CsdSpec,
}

impl CsdWindow {
    pub fn new(
        width: f32,
        height: f32,
        corner_radius: f32,
        shadow: bool,
    ) -> Result<Self, CsdSpecError> {
        let spec = csd_spec(corner_radius, shadow)?;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(CsdSpecError::InvalidWindowSize);
        }
        Ok(Self {
            width,
            height,
            drag_areas: DragAreaSet::new(),
            spec,
        })
    }

    pub fn csd_spec(&self) -> &CsdSpec {
        &self.spec
    }

    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub fn drag_areas_mut(&mut self) -> &mut DragAreaSet {
        &mut self.drag_areas
    }

    pub fn drag_areas(&self) -> &DragAreaSet {
        &self.drag_areas
    }

    pub fn drag_at(&self, x: f32, y: f32) -> DragIntent {
        if self
            .spec
            .outside_visible_shape(x, y, self.width, self.height)
        {
            return DragIntent::NoDrag;
        }
        self.drag_areas.drag_at(x, y)
    }

    pub fn drag_at_button(&self, x: f32, y: f32, button: PointerButton) -> DragIntent {
        if button != PointerButton::Left {
            return DragIntent::NoDrag;
        }
        self.drag_at(x, y)
    }

    pub fn resize_edge_at(&self, x: f32, y: f32, border: f32) -> Option<ResizeEdge> {
        resize_edge_at(x, y, self.width, self.height, border)
    }
}

/// Default hit-test border thickness in logical pixels for CSD edge resizing.
pub const DEFAULT_RESIZE_BORDER: f32 = 6.0;

/// Edge or corner resize handle for an undecorated CSD window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// Classify a window-local logical point against the outer `border` strip.
///
/// Returns `None` when coordinates, dimensions, or `border` are non-finite or
/// non-positive, or when `(x, y)` lies outside the window or inside the client
/// interior. Corner strips take precedence over straight edges.
pub fn resize_edge_at(x: f32, y: f32, width: f32, height: f32, border: f32) -> Option<ResizeEdge> {
    if !(x.is_finite()
        && y.is_finite()
        && width.is_finite()
        && height.is_finite()
        && border.is_finite())
        || width <= 0.0
        || height <= 0.0
        || border <= 0.0
        || x < 0.0
        || y < 0.0
        || x >= width
        || y >= height
    {
        return None;
    }
    let effective = border.min(width * 0.5).min(height * 0.5);
    let west = x < effective;
    let east = x >= width - effective;
    let north = y < effective;
    let south = y >= height - effective;
    match (north, south, west, east) {
        (true, _, true, _) => Some(ResizeEdge::NorthWest),
        (true, _, _, true) => Some(ResizeEdge::NorthEast),
        (_, true, true, _) => Some(ResizeEdge::SouthWest),
        (_, true, _, true) => Some(ResizeEdge::SouthEast),
        (true, _, _, _) => Some(ResizeEdge::North),
        (_, true, _, _) => Some(ResizeEdge::South),
        (_, _, true, _) => Some(ResizeEdge::West),
        (_, _, _, true) => Some(ResizeEdge::East),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Pins (REQ-529 completion condition)
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/csd_window_tests.rs"]
mod csd_window_tests;
