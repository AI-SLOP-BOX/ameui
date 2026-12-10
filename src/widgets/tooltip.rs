//! REQ-446: shared tooltip warmup and viewport-aware placement.
//!
//! The hover machine owns the per-target delay timer; this module owns the
//! renderer-wide state that decides *which* delay a new hover gets. Once a
//! tooltip has been shown for one control, its sibling controls (same parent
//! identity, or simply nearby bounds) are "warm" for [`TOOLTIP_WARMUP`]: a
//! hover that starts on one of them during that window is due immediately
//! instead of paying the historical 500 ms again.
//!
//! Placement is resolved from the hovered control's bounds and the last
//! painted viewport. The bubble is flipped above the control when there is no
//! room below, and shifted left/up whenever its right/bottom edge would leave
//! the viewport. The resolved rect is stored for headless pin tests.

use super::*;
use crate::wasm_time::Instant;
use std::time::Duration;

/// Length of the shared warmup window after a tooltip becomes visible.
pub(crate) const TOOLTIP_WARMUP: Duration = Duration::from_millis(500);
/// Gap (logical px) within which two controls count as adjacent when they do
/// not share a parent identity.
pub(crate) const TOOLTIP_ADJACENT_GAP: f32 = 64.0;
/// Margin kept between a tooltip bubble and the viewport edge.
const TOOLTIP_VIEWPORT_MARGIN: f32 = 4.0;
/// Gap between the hovered control and its tooltip bubble.
const TOOLTIP_CONTROL_GAP: f32 = 8.0;

/// Renderer-wide warmup record, captured when a tooltip turns visible.
#[derive(Debug, Clone)]
pub(crate) struct TooltipWarmup {
    /// Instant the tooltip became visible (renderer animation clock).
    pub(crate) shown_at: Instant,
    /// Identity of the control whose tooltip was shown.
    pub(crate) identity: crate::view::NodePath,
    /// `[x, y, width, height]` of that control at the time it was shown.
    pub(crate) rect: [f32; 4],
}

impl TooltipWarmup {
    /// Whether the warmup window is still open at `now`.
    pub(crate) fn is_active(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.shown_at) <= TOOLTIP_WARMUP
    }

    /// Whether `identity`/`rect` is part of the warmed control group.
    pub(crate) fn is_adjacent(&self, identity: &crate::view::NodePath, rect: [f32; 4]) -> bool {
        if same_parent(&self.identity, identity) {
            return true;
        }
        gap_between(self.rect, rect) <= TOOLTIP_ADJACENT_GAP
    }
}

/// Sibling controls share every identity segment but their own last one.
fn same_parent(a: &crate::view::NodePath, b: &crate::view::NodePath) -> bool {
    a.segments.len() > 1
        && b.segments.len() > 1
        && a.segments[..a.segments.len() - 1] == b.segments[..b.segments.len() - 1]
}

/// Shortest axis-aligned gap between two `[x, y, width, height]` rectangles.
fn gap_between(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dx = (b[0] - (a[0] + a[2])).max(a[0] - (b[0] + b[2])).max(0.0);
    let dy = (b[1] - (a[1] + a[3])).max(a[1] - (b[1] + b[3])).max(0.0);
    dx.hypot(dy)
}

/// Resolve a tooltip bubble's rect from the hovered control and viewport.
///
/// Returns `[left, top, right, bottom]` in logical pixels (the same corner
/// order as `kurbo::Rect`). The bubble is placed above the control when that
/// fits, otherwise below; both axes are then clamped so the whole bubble stays
/// inside the viewport, including when the control is at the right edge.
pub(crate) fn resolve_tooltip_rect(
    control: [f32; 4],
    bubble_width: f32,
    bubble_height: f32,
    viewport_width: f32,
    viewport_height: f32,
) -> [f32; 4] {
    let vw = if viewport_width.is_finite() {
        viewport_width
    } else {
        800.0
    };
    let vh = if viewport_height.is_finite() {
        viewport_height
    } else {
        600.0
    };
    let usable_width = (vw - 2.0 * TOOLTIP_VIEWPORT_MARGIN).max(1.0);
    let usable_height = (vh - 2.0 * TOOLTIP_VIEWPORT_MARGIN).max(1.0);
    let width = if bubble_width.is_finite() {
        bubble_width.clamp(1.0, usable_width)
    } else {
        1.0
    };
    let height = if bubble_height.is_finite() {
        bubble_height.clamp(1.0, usable_height)
    } else {
        1.0
    };
    let max_left = (vw - width - TOOLTIP_VIEWPORT_MARGIN).max(TOOLTIP_VIEWPORT_MARGIN);
    let max_top = (vh - height - TOOLTIP_VIEWPORT_MARGIN).max(TOOLTIP_VIEWPORT_MARGIN);

    // Prefer horizontal centering over the control, then shift it back in.
    let preferred_left = control[0] + (control[2] - width) * 0.5;
    let left = if preferred_left.is_finite() {
        preferred_left.clamp(TOOLTIP_VIEWPORT_MARGIN, max_left)
    } else {
        TOOLTIP_VIEWPORT_MARGIN
    };

    // Flip to the side that has room; clamp as a last resort for tiny
    // viewports where neither side fits whole.
    let above = control[1] - height - TOOLTIP_CONTROL_GAP;
    let below = control[1] + control[3] + TOOLTIP_CONTROL_GAP;
    let preferred_top = if above >= TOOLTIP_VIEWPORT_MARGIN {
        above
    } else if below + height <= vh - TOOLTIP_VIEWPORT_MARGIN {
        below
    } else {
        above
    };
    let top = if preferred_top.is_finite() {
        preferred_top.clamp(TOOLTIP_VIEWPORT_MARGIN, max_top)
    } else {
        TOOLTIP_VIEWPORT_MARGIN
    };

    [left, top, left + width, top + height]
}

/// Paint the shared tooltip bubble for a hovered control.
///
/// Both `Button.tooltip` and the real `ViewKind::Tooltip` call this one helper,
/// so colour, corner radius, text offsets, clamping and viewport placement are
/// identical. `control` is `[x, y, width, height]` in logical pixels; the
/// resolved bubble rect is retained on the renderer for headless pins.
pub(crate) fn paint_tooltip_bubble(
    renderer: &mut WidgetRenderer,
    scene: &mut Scene,
    theme: &Theme,
    text: &str,
    control: [f32; 4],
) {
    let font_size = theme.caption_font_size;
    let (text_width, _) = renderer.measure_text(text, font_size);
    let bubble_width = (text_width + 20.0).clamp(96.0, 320.0);
    let viewport = renderer
        .last_painted_viewport
        .unwrap_or(crate::app::Viewport {
            width: u32::MAX,
            height: u32::MAX,
        });
    // Wrapping is determined by the clamped bubble width, so measure the
    // content at that same width before sizing the bubble; the intrinsic
    // one-line height clips long hints.
    let (_, wrapped_text_height) =
        renderer.measure_text_wrapped(text, font_size, (bubble_width - 20.0).max(1.0));
    let max_bubble_height = (viewport.height as f32 - 8.0).max(1.0);
    let bubble_height = (wrapped_text_height + 14.0).min(max_bubble_height);
    // REQ-446: resolve placement from the control and viewport, flipping
    // above / shifting inside when the bubble would overflow an edge.
    let rect = resolve_tooltip_rect(
        control,
        bubble_width,
        bubble_height,
        viewport.width as f32,
        viewport.height as f32,
    );
    renderer.painted_tooltip_rect_value = Some(rect);
    let bubble_x = rect[0];
    let bubble_y = rect[1];
    let bubble_width = rect[2] - rect[0];
    let bubble_height = rect[3] - rect[1];
    let bubble = RoundedRect::new(
        f64::from(bubble_x),
        f64::from(bubble_y),
        f64::from(bubble_x + bubble_width),
        f64::from(bubble_y + bubble_height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgba8(30, 32, 36, 248),
        None,
        &bubble,
    );
    renderer.draw_text(
        scene,
        text,
        bubble_x + 10.0,
        bubble_y + 7.0,
        bubble_width - 20.0,
        bubble_height - 10.0,
        font_size,
        theme.text,
        Wrap::WordOrGlyph,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_edge_bubble_is_shifted_inside_viewport() {
        let rect = resolve_tooltip_rect([440.0, 10.0, 40.0, 20.0], 160.0, 40.0, 480.0, 120.0);
        assert_eq!(rect[2], 476.0, "right edge keeps the 4px margin");
        assert!(rect[0] >= 4.0 && rect[1] >= 4.0 && rect[3] <= 116.0);
    }

    #[test]
    fn bubble_flips_below_when_above_does_not_fit() {
        let rect = resolve_tooltip_rect([40.0, 2.0, 40.0, 20.0], 120.0, 40.0, 480.0, 120.0);
        assert_eq!(rect[1], 30.0, "2 + 20 + 8 gap");
    }

    #[test]
    fn bubble_is_clamped_when_wider_than_viewport() {
        let rect = resolve_tooltip_rect([20.0, 20.0, 40.0, 20.0], 1000.0, 1000.0, 200.0, 60.0);
        assert_eq!(rect, [4.0, 4.0, 196.0, 56.0]);
    }

    #[test]
    fn shared_bubble_painter_records_a_rect_and_emits_ops() {
        let mut renderer = WidgetRenderer::new();
        renderer.last_painted_viewport = Some(crate::app::Viewport {
            width: 480,
            height: 120,
        });
        let theme = Theme::light();
        let mut short_scene = Scene::new();
        paint_tooltip_bubble(
            &mut renderer,
            &mut short_scene,
            &theme,
            "Hi",
            [100.0, 40.0, 40.0, 20.0],
        );
        let short_rect = renderer.painted_tooltip_rect_value.expect("rect recorded");
        assert!(!short_scene.encoding().draw_tags.is_empty());
        let mut long_scene = Scene::new();
        paint_tooltip_bubble(
            &mut renderer,
            &mut long_scene,
            &theme,
            "A much longer tooltip hint that needs a wider bubble",
            [100.0, 40.0, 40.0, 20.0],
        );
        let long_rect = renderer.painted_tooltip_rect_value.expect("rect recorded");
        assert!(
            long_rect[2] - long_rect[0] > short_rect[2] - short_rect[0],
            "text width feeds the shared bubble sizing"
        );
        assert!(!long_scene.encoding().draw_tags.is_empty());
    }
}
