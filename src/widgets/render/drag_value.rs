//! REQ-542: paint-side registration of a compact `DragValue`'s scrub target.
//!
//! The compact control reuses the already-painted TextField box. Registering
//! that same node in `slider_bounds` lets the existing pointer-down / drag /
//! release path drive it without adding a second visual Slider widget.

use super::*;
use crate::widgets::bounds::SliderBounds;

pub(super) fn register_scrub_target(
    renderer: &mut WidgetRenderer,
    node: &ViewNode,
    value_text: &str,
    x: f32,
    y: f32,
    size: &taffy::geometry::Size<f32>,
) {
    let Some(spec) = (match &node.kind {
        ViewKind::TextField { scrub, .. } => *scrub,
        _ => None,
    }) else {
        return;
    };
    if renderer.preserve_interaction_metadata {
        return;
    }
    let value = crate::view::parse_leading_number(value_text).unwrap_or(0.0);
    renderer.slider_bounds.push(SliderBounds {
        id: node.id,
        identity: node.identity.clone(),
        value,
        min: spec.min,
        max: spec.max,
        disabled: false,
        scrub: Some(spec),
        x,
        y,
        width: size.width,
        height: size.height,
        clips: renderer.active_clips.clone(),
        paint_transform: renderer.paint_transform,
    });
}
