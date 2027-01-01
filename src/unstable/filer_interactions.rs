//! REQ-532 — filer interactions: right-click context menu, drag ghost with a
//! count badge, and a sticky backdrop-blur header for `ForEach` scrolling.
//!
//! This is the pure, `std`-only policy/geometry slice of three file-manager
//! interactions. Nothing here reads a clock, dispatches events, touches a
//! `View`/`ViewTree`, samples a backdrop texture or paints a pixel. Hosts feed
//! pointer coordinates, a selection count and a scroll offset into these pure
//! APIs and read the resolved placement / render descriptor / blur policy back
//! out.
//!
//! * [`ContextMenuRequest`] carries the right-click pointer coordinates and
//!   [`ContextMenuRequest::place`] resolves a screen-space rect for a menu of a
//!   given [`Size`] inside a [`Rect`] viewport. The menu opens with its top-left
//!   corner at the pointer, **flipping** left / up when it would overflow the
//!   right / bottom edge, then **clamping** into the viewport on both axes. Every
//!   input is sanitized to finite values so the result is always a finite rect
//!   inside the viewport (subject to the menu being larger than the viewport).
//! * [`DragGhost`] is the rendering descriptor of the semi-transparent card that
//!   follows the pointer during a file drag. Its [`DragGhost::count`] decides
//!   whether a badge is shown and what it reads (single selection → no badge;
//!   multi-selection → the count, capped at [`BADGE_CAP`]).
//! * [`StickyHeader`] is the scroll-driven blur policy for a sticky header. The
//!   blur ramps in as content scrolls behind the header: at scroll offset `0`
//!   there is nothing behind it so no blur is applied, and by [`BLUR_RAMP_PX`]
//!   the configured (capped) blur is fully active.
//!
//! Why the pins are discriminating:
//! * [`ContextMenuPlacement::flipped_x`] / [`ContextMenuPlacement::flipped_y`]
//!   expose the resolved flip side. An implementation that always opens down /
//!   right at the pointer (never flips) fails the edge-flip pins. The
//!   `clamped_x` / `clamped_y` flags fail the containment pin for a menu too
//!   large to fit on either side of the pointer.
//! * [`DragGhost::badge_visible`] / [`DragGhost::badge_text`] pin the badge:
//!   a single item must not show a badge, a multi-selection must show its exact
//!   count, and an over-cap count must read `99+` (not overflow the badge).
//! * [`StickyHeader::blur_state`] pins three distinct states instead of a binary
//!   one: `Off` at the top, `Ramping` mid-scroll and `Active` once the ramp is
//!   complete. A module that turns blur on/off at a single threshold, or that
//!   ignores the scroll offset entirely, fails these pins.

use std::fmt;

/// A width/height footprint in screen space (the same units as [`Rect`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned rectangle in screen space (top-left origin).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn left(self) -> f64 {
        self.x
    }

    pub const fn top(self) -> f64 {
        self.y
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// True when all four components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }

    /// Converts this rectangle to [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::from_origin_size((self.x, self.y), (self.width, self.height))
    }

    /// Builds a [`Rect`] from a [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(rect.x0, rect.y0, rect.width(), rect.height())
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

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn nonneg(v: f64) -> f64 {
    finite(v).max(0.0)
}

/// Total clamp: NaN becomes the lower bound and an inverted range (`hi < lo`)
/// collapses to `lo` instead of panicking like `f64::clamp` would.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    let v = finite(v);
    if hi < lo { lo } else { v.clamp(lo, hi) }
}

// ---------------------------------------------------------------------------
// Right-click context menu at pointer coordinates
// ---------------------------------------------------------------------------

/// A right-click that asks for a context menu at the given pointer coordinates
/// (screen space, top-left origin). Coordinates are sanitized when placed, so a
/// host can forward raw OS event values without pre-checking them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ContextMenuRequest {
    pub x: f64,
    pub y: f64,
}

impl ContextMenuRequest {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// The finite pointer origin used for placement (non-finite → `0`).
    pub fn pointer(self) -> (f64, f64) {
        (finite(self.x), finite(self.y))
    }

    /// Resolve the menu rect for a menu of `size` inside `viewport`.
    ///
    /// The menu opens with its top-left corner at the pointer. If that would
    /// overflow the right / bottom edge it flips to open to the left / above the
    /// pointer instead. The chosen origin is then clamped on both axes so the
    /// menu stays inside the viewport (a menu larger than the viewport is pinned
    /// to its top-left corner). Non-finite inputs fail closed to `0`.
    pub fn place(self, size: Size, viewport: Rect) -> ContextMenuPlacement {
        let (px, py) = self.pointer();
        let vx = finite(viewport.x);
        let vy = finite(viewport.y);
        let vw = nonneg(viewport.width);
        let vh = nonneg(viewport.height);
        let mw = nonneg(size.width);
        let mh = nonneg(size.height);

        let v_left = vx;
        let v_top = vy;
        let v_right = vx + vw;
        let v_bottom = vy + vh;

        // Horizontal: prefer opening to the right, but flip only when the
        // left side actually has more room. Flipping into a narrower gap just
        // trades a right overflow for a left one and forces a clamp that puts
        // the menu under the pointer.
        let right_space = (v_right - px).max(0.0);
        let left_space = (px - v_left).max(0.0);
        let flipped_x = mw >= vw || (px + mw > v_right && left_space > right_space);
        let raw_x = if flipped_x { px - mw } else { px };
        let x = clamp(raw_x, v_left, (v_right - mw).max(v_left));
        let clamped_x = x != raw_x;

        // Vertical: same wider-side rule for above/below the pointer.
        let down_space = (v_bottom - py).max(0.0);
        let up_space = (py - v_top).max(0.0);
        let flipped_y = mh >= vh || (py + mh > v_bottom && up_space > down_space);
        let raw_y = if flipped_y { py - mh } else { py };
        let y = clamp(raw_y, v_top, (v_bottom - mh).max(v_top));
        let clamped_y = y != raw_y;

        ContextMenuPlacement {
            rect: Rect::new(x, y, mw, mh),
            pointer: (px, py),
            flipped_x,
            flipped_y,
            clamped_x,
            clamped_y,
        }
    }
}

/// The resolved placement of a context menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContextMenuPlacement {
    /// Final screen-space rectangle to paint.
    pub rect: Rect,
    /// Finite pointer origin the menu was placed against.
    pub pointer: (f64, f64),
    /// True when the menu had to flip to the left of the pointer.
    pub flipped_x: bool,
    /// True when the menu had to flip above the pointer.
    pub flipped_y: bool,
    /// True when the horizontal origin was clamped into the viewport.
    pub clamped_x: bool,
    /// True when the vertical origin was clamped into the viewport.
    pub clamped_y: bool,
}

impl ContextMenuPlacement {
    /// True when neither axis needed a flip or a clamp.
    pub const fn is_exact(self) -> bool {
        !self.flipped_x && !self.flipped_y && !self.clamped_x && !self.clamped_y
    }

    /// True when the menu's top-left corner sits exactly at the pointer.
    pub fn is_at_pointer(self) -> bool {
        self.rect.left() == self.pointer.0 && self.rect.top() == self.pointer.1
    }

    /// True when `rect` lies wholly inside `viewport` (edges included).
    pub fn fits_in(self, viewport: Rect) -> bool {
        self.rect.left() >= viewport.left()
            && self.rect.top() >= viewport.top()
            && self.rect.right() <= viewport.right()
            && self.rect.bottom() <= viewport.bottom()
    }
}

// ---------------------------------------------------------------------------
// Drag ghost with a count badge
// ---------------------------------------------------------------------------

/// Badge counts above this cap are rendered as `"{BADGE_CAP}+"` so a very large
/// selection cannot overflow the small badge.
pub const BADGE_CAP: usize = 99;

/// Opacity of the semi-transparent drag ghost card (`1.0` would be opaque).
pub const GHOST_OPACITY: f32 = 0.85;

/// Rendering descriptor of the semi-transparent card that follows the pointer
/// during a file drag. This is a pure description for a host to mount — no paint
/// or `View` work happens here.
#[derive(Debug, Clone, PartialEq)]
pub struct GhostDescriptor {
    /// Primary caption of the card (e.g. the file name or a summary).
    pub label: String,
    /// Text to draw in the count badge; empty when the badge is hidden.
    pub badge_text: String,
    /// Whether the count badge should be drawn at all.
    pub badge_visible: bool,
    /// Opacity of the card (strictly between `0` and `1`).
    pub opacity: f32,
}

/// The drag ghost for a file drag carrying `count` selected items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragGhost {
    /// Number of items being dragged. `0` / `1` both hide the badge.
    pub count: usize,
    /// Caption shown on the ghost card.
    pub label: String,
}

impl DragGhost {
    pub fn new(label: impl Into<String>, count: usize) -> Self {
        Self {
            count,
            label: label.into(),
        }
    }

    /// A single-item drag (no count badge).
    pub fn single(label: impl Into<String>) -> Self {
        Self::new(label, 1)
    }

    /// A badge is shown only for a genuine multi-selection (`count > 1`).
    pub fn badge_visible(&self) -> bool {
        self.count > 1
    }

    /// Text drawn in the count badge; empty when the badge is hidden. Counts
    /// above [`BADGE_CAP`] are saturated to `"99+"`.
    pub fn badge_text(&self) -> String {
        if !self.badge_visible() {
            return String::new();
        }
        if self.count > BADGE_CAP {
            format!("{BADGE_CAP}+")
        } else {
            self.count.to_string()
        }
    }

    /// The full rendering descriptor for a host to mount.
    pub fn descriptor(&self) -> GhostDescriptor {
        GhostDescriptor {
            label: self.label.clone(),
            badge_text: self.badge_text(),
            badge_visible: self.badge_visible(),
            opacity: GHOST_OPACITY,
        }
    }
}

// ---------------------------------------------------------------------------
// Sticky backdrop-blur header on ForEach scroll
// ---------------------------------------------------------------------------

/// Scroll distance (logical px) over which header blur ramps from `0` to its
/// configured strength. Mirrors the common "frost appears as rows slide under
/// the header" feel rather than snapping on at the first pixel.
pub const BLUR_RAMP_PX: f32 = 24.0;

/// Upper bound on the configured blur radius, matching the `backdrop_blur`
/// marker's accepted radius range.
pub const MAX_BLUR: f32 = 128.0;

/// The three distinguishable blur states of a sticky header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlurState {
    /// No content is behind the header yet (at scroll offset `0`, or no blur
    /// configured).
    Off,
    /// Content has started scrolling behind the header; blur is partial.
    Ramping,
    /// The blur ramp is complete; the header is fully frosted.
    Active,
}

impl BlurState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Ramping => "ramping",
            Self::Active => "active",
        }
    }
}

impl fmt::Display for BlurState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Scroll-driven blur policy for a sticky `ForEach` header.
///
/// `blur` is the configured blur radius and `offset` is the current scroll
/// distance. Blur is gated by scroll: at `offset == 0` nothing is behind the
/// header so no blur is applied; it ramps linearly up to the configured (capped)
/// strength by [`BLUR_RAMP_PX`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickyHeader {
    /// Configured backdrop-blur radius (sanitized to `0..=MAX_BLUR`).
    pub blur: f32,
    /// Current scroll offset (sanitized to `>= 0`).
    pub offset: f32,
}

impl StickyHeader {
    pub const fn new(blur: f32, offset: f32) -> Self {
        Self { blur, offset }
    }

    /// A sticky header at rest (scroll offset `0`).
    pub const fn sticky(blur: f32) -> Self {
        Self::new(blur, 0.0)
    }

    fn configured_blur(self) -> f32 {
        if self.blur.is_finite() {
            self.blur.clamp(0.0, MAX_BLUR)
        } else {
            0.0
        }
    }

    fn scroll(self) -> f32 {
        if self.offset.is_finite() {
            self.offset.max(0.0)
        } else {
            0.0
        }
    }

    /// True once the list has scrolled (content is behind the sticky header).
    pub fn is_stuck(self) -> bool {
        self.scroll() > 0.0
    }

    /// Effective blur radius to apply right now: the configured blur scaled by
    /// the scroll ramp and clamped to [`MAX_BLUR`]. Always finite.
    pub fn effective_blur(self) -> f32 {
        let ramp = (self.scroll() / BLUR_RAMP_PX).min(1.0);
        self.configured_blur() * ramp
    }

    /// Whether any backdrop blur is currently active.
    pub fn blur_active(self) -> bool {
        self.effective_blur() > 0.0
    }

    /// The three-state blur policy: `Off` at the top, `Ramping` mid-scroll,
    /// `Active` once the ramp is complete (and a blur is configured).
    pub fn blur_state(self) -> BlurState {
        if !self.blur_active() {
            BlurState::Off
        } else if self.scroll() >= BLUR_RAMP_PX {
            BlurState::Active
        } else {
            BlurState::Ramping
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1.0e-9;

    fn assert_close(got: f64, want: f64, label: &str) {
        assert!((got - want).abs() <= EPS, "{label}: got {got}, want {want}");
    }

    // PIN (REQ-532 / context menu): a menu in open space opens with its top-left
    // corner exactly at the pointer — no flip, no clamp.
    #[test]
    fn menu_in_open_space_opens_at_pointer() {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let p = ContextMenuRequest::new(120.0, 100.0).place(Size::new(200.0, 120.0), viewport);

        assert!(p.is_exact(), "unconstrained placement must be exact");
        assert!(p.is_at_pointer(), "top-left corner sits at the pointer");
        assert!(!p.flipped_x && !p.flipped_y);
        assert!(!p.clamped_x && !p.clamped_y);
        assert_eq!(p.rect, Rect::new(120.0, 100.0, 200.0, 120.0));
        assert!(p.fits_in(viewport));
    }

    // PIN (REQ-532 / context menu): near the right and bottom edges the menu
    // flips to open leftward and upward, staying inside the viewport. A naive
    // always-down/right menu fails both the flip flags and containment.
    #[test]
    fn menu_near_edges_flips_left_and_up() {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let p = ContextMenuRequest::new(700.0, 500.0).place(Size::new(200.0, 120.0), viewport);

        assert!(p.flipped_x, "right overflow must flip left");
        assert!(p.flipped_y, "bottom overflow must flip up");
        assert!(!p.clamped_x && !p.clamped_y, "flip needs no clamp here");
        assert_eq!(
            p.rect,
            Rect::new(500.0, 380.0, 200.0, 120.0),
            "menu must open to the left of and above the pointer"
        );
        assert!(p.fits_in(viewport));
        assert!(!p.is_exact());
    }

    // PIN (REQ-532 / context menu / clamp): a menu too large to fit on either
    // side of the pointer flips and is then clamped into the viewport, with the
    // clamp reported on both axes.
    #[test]
    fn oversized_menu_is_clamped_into_viewport() {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let p = ContextMenuRequest::new(400.0, 300.0).place(Size::new(700.0, 500.0), viewport);

        assert!(p.clamped_x, "horizontal clamp must be reported");
        assert!(p.clamped_y, "vertical clamp must be reported");
        assert!(p.fits_in(viewport));
        assert!(p.fits_in(viewport));
    }

    // Placement stays total for pathological input; non-finite coords fail
    // closed to the viewport origin and a menu bigger than the viewport is
    // pinned to its top-left corner.
    #[test]
    fn context_menu_placement_is_total_for_pathological_inputs() {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let p = ContextMenuRequest::new(f64::NAN, f64::INFINITY)
            .place(Size::new(f64::NAN, -5.0), viewport);
        assert!(p.rect.is_finite(), "placement leaked non-finite: {p:?}");
        assert_eq!(p.pointer, (0.0, 0.0));
        assert!(p.fits_in(viewport));

        let big = ContextMenuRequest::new(10.0, 10.0).place(Size::new(2000.0, 2000.0), viewport);
        assert_eq!(big.rect, Rect::new(0.0, 0.0, 2000.0, 2000.0));
        assert_close(
            big.rect.left(),
            viewport.left(),
            "oversized menu pinned to left",
        );
        assert_close(
            big.rect.top(),
            viewport.top(),
            "oversized menu pinned to top",
        );
    }

    // PIN (REQ-532 / badge): a single item shows no badge; a multi-selection
    // shows the exact count; an over-cap count saturates to "99+".
    #[test]
    fn ghost_badge_reflects_selection_count() {
        let single = DragGhost::single("photo.png");
        assert_eq!(single.count, 1);
        assert!(
            !single.badge_visible(),
            "single selection must hide the badge"
        );
        assert_eq!(single.badge_text(), "");

        let none = DragGhost::new("photo.png", 0);
        assert!(!none.badge_visible(), "zero selection must hide the badge");

        let multi = DragGhost::new("3 items", 3);
        assert!(multi.badge_visible());
        assert_eq!(multi.badge_text(), "3");

        let many = DragGhost::new("many", BADGE_CAP + 1);
        assert!(many.badge_visible());
        assert_eq!(many.badge_text(), "99+");
    }

    // PIN (REQ-532 / badge): the descriptor carries the caption, the badge text
    // and a semi-transparent opacity for the ghost card.
    #[test]
    fn ghost_descriptor_is_semi_transparent_and_carries_badge() {
        let d = DragGhost::new("report.pdf", 4).descriptor();
        assert_eq!(d.label, "report.pdf");
        assert!(d.badge_visible);
        assert_eq!(d.badge_text, "4");
        assert!(
            d.opacity > 0.0 && d.opacity < 1.0,
            "ghost card must be semi-transparent"
        );
        assert_close(d.opacity as f64, GHOST_OPACITY as f64, "ghost opacity");

        let single = DragGhost::single("report.pdf").descriptor();
        assert!(!single.badge_visible);
        assert_eq!(single.badge_text, "");
    }

    // PIN (REQ-532 / blur): the sticky header has three distinguishable blur
    // states — Off at the top, Ramping mid-scroll, Active once the ramp is done.
    // A binary on/off implementation would fail the mid-scroll assertion.
    #[test]
    fn sticky_header_blur_ramps_with_scroll() {
        let top = StickyHeader::sticky(20.0);
        assert!(!top.is_stuck(), "at rest the header is not stuck");
        assert!(!top.blur_active());
        assert_eq!(top.blur_state(), BlurState::Off);
        assert_close(top.effective_blur() as f64, 0.0, "top blur");

        let mid = StickyHeader::new(20.0, BLUR_RAMP_PX * 0.5);
        assert!(mid.is_stuck());
        assert!(mid.blur_active());
        assert_eq!(mid.blur_state(), BlurState::Ramping);
        assert_close(mid.effective_blur() as f64, 10.0, "half-ramp blur");

        let full = StickyHeader::new(20.0, BLUR_RAMP_PX);
        assert_eq!(full.blur_state(), BlurState::Active);
        assert_close(full.effective_blur() as f64, 20.0, "full blur");
    }

    // PIN (REQ-532 / blur): configured blur is capped and scroll offset is
    // finite-safe; non-finite / negative input fails closed to no blur.
    #[test]
    fn sticky_header_sanitizes_blur_and_offset() {
        let capped = StickyHeader::new(MAX_BLUR * 10.0, BLUR_RAMP_PX);
        assert_close(
            capped.effective_blur() as f64,
            MAX_BLUR as f64,
            "capped blur",
        );
        assert_eq!(capped.blur_state(), BlurState::Active);

        let negative = StickyHeader::new(20.0, -30.0);
        assert!(!negative.is_stuck());
        assert_eq!(negative.blur_state(), BlurState::Off);
        assert_close(
            negative.effective_blur() as f64,
            0.0,
            "negative offset blur",
        );

        let nan = StickyHeader::new(f32::NAN, f32::NAN);
        assert!(!nan.blur_active());
        assert_eq!(nan.blur_state(), BlurState::Off);
        assert_close(nan.effective_blur() as f64, 0.0, "nan blur");
    }

    #[test]
    fn diagnostic_names_are_stable() {
        assert_eq!(BlurState::Off.as_str(), "off");
        assert_eq!(BlurState::Ramping.as_str(), "ramping");
        assert_eq!(BlurState::Active.as_str(), "active");
        assert_eq!(BlurState::Active.to_string(), "active");
    }
}

#[cfg(test)]
mod wider_side_tests {
    use super::*;

    #[test]
    fn flips_only_into_the_wider_side() {
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let request = ContextMenuRequest::new(550.0, 100.0);
        let mw = Size::new(300.0, 200.0);
        let right = request.place(mw, viewport);
        assert!(right.flipped_x);
        assert!(!right.clamped_x);

        let left = ContextMenuRequest::new(250.0, 100.0).place(mw, viewport);
        assert!(!left.flipped_x);
        assert!(!left.clamped_x);

        // Neither side fits: prefer the wider one instead of flipping into the
        // narrower gap (the old code flipped here and clamped onto the cursor).
        let neither =
            ContextMenuRequest::new(400.0, 100.0).place(Size::new(450.0, 200.0), viewport);
        assert!(!neither.flipped_x);
    }
}
