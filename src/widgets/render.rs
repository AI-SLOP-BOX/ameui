use super::*;

pub(crate) struct ContainerPaintArgs<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) layout: &'a crate::layout::LayoutTree,
    pub(crate) node: &'a ViewNode,
    pub(crate) bounds: &'a crate::layout::LayoutBox,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) states: &'a mut ViewStateStore,
    pub(crate) theme: &'a Theme,
    pub(crate) assets: &'a AssetStore,
    pub(crate) state_context: &'a StateContext,
    pub(crate) canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

/// Parse a card colour token. Both `#RRGGBB` (opaque, the original contract)
/// and `#RRGGBBAA` (explicit alpha) are accepted. The returned `Color` is
/// handed straight to `scene.fill`, so the alpha byte really composites over
/// whatever was painted behind the card — that is what makes a translucent
/// Control-Center-style panel possible. Malformed tokens fail closed to `None`
/// and the callers fall back to the opaque theme colour.
fn card_hover_color(value: Option<&str>) -> Option<Color> {
    let value = value?.trim();
    if let Some(inner) = value
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.split(',');
        let r = parts.next()?.trim().parse::<u8>().ok()?;
        let g = parts.next()?.trim().parse::<u8>().ok()?;
        let b = parts.next()?.trim().parse::<u8>().ok()?;
        let a = parts.next()?.trim().parse::<f32>().ok()?;
        if parts.next().is_some() || !a.is_finite() || !(0.0..=1.0).contains(&a) {
            return None;
        }
        return Some(Color::from_rgba8(r, g, b, (a * 255.0).round() as u8));
    }
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    match hex.len() {
        6 => Some(Color::from_rgb8(byte(0..2)?, byte(2..4)?, byte(4..6)?)),
        8 => Some(Color::from_rgba8(
            byte(0..2)?,
            byte(2..4)?,
            byte(4..6)?,
            byte(6..8)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod card_color_tests {
    use super::*;

    #[test]
    fn six_digit_colour_is_opaque() {
        let rgba = card_hover_color(Some("#112233"))
            .expect("6-digit token parses")
            .to_rgba8();
        assert_eq!((rgba.r, rgba.g, rgba.b, rgba.a), (0x11, 0x22, 0x33, 255));
    }

    #[test]
    fn eight_digit_colour_keeps_alpha() {
        let rgba = card_hover_color(Some("#11223380"))
            .expect("8-digit token parses")
            .to_rgba8();
        assert_eq!((rgba.r, rgba.g, rgba.b), (0x11, 0x22, 0x33));
        assert!(
            (i32::from(rgba.a) - 128).abs() <= 1,
            "alpha byte must survive parsing, got {}",
            rgba.a
        );
        let quarter = card_hover_color(Some("#10182040"))
            .expect("40 token parses")
            .to_rgba8();
        assert!(
            (i32::from(quarter.a) - 64).abs() <= 1,
            "alpha byte 0x40 must stay 64/255, not 255: got {}",
            quarter.a
        );
        let almost = card_hover_color(Some("#0f1011cc"))
            .expect("cc token parses")
            .to_rgba8();
        assert!(
            (i32::from(almost.a) - 204).abs() <= 1,
            "cc alpha, got {}",
            almost.a
        );
    }

    #[test]
    fn hostile_colour_tokens_fail_closed() {
        for bad in [
            "",
            "#",
            "#1122338",
            "#112233800",
            "#11223g",
            "11223380",
            "##112233",
        ] {
            assert!(
                card_hover_color(Some(bad)).is_none(),
                "hostile token {bad:?} must fail closed"
            );
        }
        assert!(card_hover_color(None).is_none());
    }
}

fn markdown_font_size(spans: &[TextSpan], theme: &Theme) -> f32 {
    match spans.iter().find_map(|span| span.role) {
        Some(TextRole::Title) => theme.title_font_size,
        Some(TextRole::Caption) => theme.caption_font_size,
        Some(TextRole::Body | TextRole::Low | TextRole::Accent) | None => theme.body_font_size,
    }
}

fn compact_control_height(font_size: f32) -> f32 {
    // Keep text controls dense at the default 16px body size while allowing
    // larger theme typography enough room for its full line box. CJK glyphs
    // measure ~1em ascent + descent; the extra padding keeps their ink clear
    // of the clip rect at the default size (REQ-366).
    (font_size * 1.35 + 10.0).max(28.0)
}

fn text_weight(kind: &ViewKind) -> TextWeight {
    match kind {
        ViewKind::TextWeighted { weight, .. } => *weight,
        _ => TextWeight::Regular,
    }
}

fn vertical_flex_grow_weight(node: &ViewNode) -> f32 {
    match &node.kind {
        ViewKind::Grow { weight } => *weight as f32,
        ViewKind::Spacer => 1.0,
        ViewKind::ScrollView {
            height: 0,
            auto_height: false,
            ..
        } => 1.0,
        ViewKind::VStack
        | ViewKind::Stack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::AlignedStack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::Card
        | ViewKind::CardStyled { .. }
        | ViewKind::DragSource { .. }
        | ViewKind::DropTarget { .. }
        | ViewKind::GestureSurface { .. }
        | ViewKind::BackdropBlur { .. }
        | ViewKind::PaintEffect { .. }
        | ViewKind::Lottie { .. }
        | ViewKind::LevelMeter { .. }
        | ViewKind::ContextMenu { .. }
        | ViewKind::SelectionItem { .. }
        | ViewKind::ForEach
        | ViewKind::Conditional { .. } => node.children.iter().map(vertical_flex_grow_weight).sum(),
        // Responsive branches are alternatives, not simultaneous children.
        // Reserve the largest branch weight so changing width does not leave
        // a selected branch's Grow without the height it was declared to use.
        ViewKind::Responsive { .. }
        | ViewKind::ZoomLod { .. }
        | ViewKind::KeepAlive { .. }
        | ViewKind::AnimatedVisibility => node
            .children
            .iter()
            .map(vertical_flex_grow_weight)
            .fold(0.0, f32::max),
        ViewKind::Center => 1.0,
        // These wrappers have no fixed height of their own. Passing the
        // weight through lets an inner Grow receive the ancestor's free space.
        ViewKind::Padding { .. }
        | ViewKind::LayoutLimits { .. }
        | ViewKind::Opacity { .. }
        | ViewKind::Cursor { .. }
        | ViewKind::Tooltip { .. }
        | ViewKind::Offset { .. }
        | ViewKind::Material { .. }
        | ViewKind::PointerLighting { .. }
        | ViewKind::PressScale { .. }
        | ViewKind::Ripple { .. }
        | ViewKind::DragInertia { .. }
        | ViewKind::HoverAction { .. }
        | ViewKind::AccessibleHitArea { .. }
        | ViewKind::Static
        | ViewKind::Frame { height: None, .. } => {
            node.children.first().map_or(0.0, vertical_flex_grow_weight)
        }
        _ => 0.0,
    }
}

/// Detects vertical fill demand (`ScrollView(fill)` or vertical `Grow` inside a
/// vertical container) beneath a horizontal stack child, ignoring `Center` and
/// direct horizontal `Grow` wrappers so ordinary rows stay compact.
pub(super) fn horizontal_child_vertical_fill_weight(node: &ViewNode) -> f32 {
    match &node.kind {
        ViewKind::ScrollView {
            height: 0,
            auto_height: false,
            ..
        } => 1.0,
        ViewKind::VStack
        | ViewKind::Stack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::AlignedStack {
            axis: StackAxis::Vertical,
            ..
        } => node
            .children
            .iter()
            .map(vertical_flex_grow_weight_no_center)
            .sum(),
        ViewKind::Grow { .. }
        | ViewKind::Padding { .. }
        | ViewKind::LayoutLimits { .. }
        | ViewKind::Opacity { .. }
        | ViewKind::Cursor { .. }
        | ViewKind::Tooltip { .. }
        | ViewKind::Offset { .. }
        | ViewKind::Material { .. }
        | ViewKind::PointerLighting { .. }
        | ViewKind::PressScale { .. }
        | ViewKind::Ripple { .. }
        | ViewKind::DragInertia { .. }
        | ViewKind::HoverAction { .. }
        | ViewKind::AccessibleHitArea { .. }
        | ViewKind::Static
        | ViewKind::Frame { height: None, .. } => node
            .children
            .first()
            .map_or(0.0, horizontal_child_vertical_fill_weight),
        ViewKind::HStack
        | ViewKind::Stack {
            axis: StackAxis::Horizontal,
            ..
        }
        | ViewKind::AlignedStack {
            axis: StackAxis::Horizontal,
            ..
        }
        | ViewKind::Card
        | ViewKind::CardStyled { .. }
        | ViewKind::ForEach
        | ViewKind::Conditional { .. } => node
            .children
            .iter()
            .map(horizontal_child_vertical_fill_weight)
            .fold(0.0, f32::max),
        ViewKind::Responsive { .. }
        | ViewKind::ZoomLod { .. }
        | ViewKind::KeepAlive { .. }
        | ViewKind::AnimatedVisibility => node
            .children
            .iter()
            .map(horizontal_child_vertical_fill_weight)
            .fold(0.0, f32::max),
        _ => 0.0,
    }
}

fn vertical_flex_grow_weight_no_center(node: &ViewNode) -> f32 {
    match &node.kind {
        ViewKind::Center => 0.0,
        ViewKind::Grow { weight } => *weight as f32,
        _ => horizontal_child_vertical_fill_weight(node),
    }
}

#[path = "render/part01.rs"]
mod part01;
#[path = "render/part02.rs"]
mod part02;

fn grid_item_placement(
    start: Option<u32>,
    span: u32,
) -> taffy::prelude::Line<taffy::prelude::GridPlacement> {
    if let Some(start) = start {
        let mut placement = taffy::prelude::line::<
            taffy::prelude::Line<taffy::prelude::GridPlacement>,
        >(start as i16);
        placement.end = taffy::prelude::GridPlacement::Span(span as u16);
        placement
    } else {
        taffy::prelude::span(span as u16)
    }
}

#[path = "render/material.rs"]
pub(super) mod material;

#[path = "render/content_bounds.rs"]
pub(crate) mod content_bounds;

#[path = "render/responsive.rs"]
pub(crate) mod responsive;

#[path = "render/timeline.rs"]
pub(crate) mod timeline;

#[path = "render/layout_nodes.rs"]
pub(crate) mod layout_nodes;

#[path = "render/measure.rs"]
pub(crate) mod measure;

#[path = "render/remeasure.rs"]
pub(super) mod remeasure;

#[path = "render/text.rs"]
pub(crate) mod text;
#[cfg(test)]
pub(crate) use text::TextDrawRequest;

// REQ-709: outline glyphs painted straight into the Vello scene (plain text
// only), with a per-renderer face cache and a CPU-raster fallback for
// colour/bitmap faces.
#[path = "render/gpu_glyph.rs"]
pub(crate) mod gpu_glyph;

// REQ-416 kin-soku line breaking, split out of `render/text.rs` so that file
// stays inside the 800-line budget.
#[path = "render/kinsoku.rs"]
pub(crate) mod kinsoku;

// REQ-540 / REQ-414 pure text metrics, split out of `render/text.rs` for the
// same 800-line budget.
#[path = "render/text_metrics.rs"]
pub(crate) mod text_metrics;

// Pure style-computation helpers for REQ-457 (gradient text fill / text
// stroke). The Vello text-paint wiring is pending, so only tests consume these
// today.
#[path = "render/text_decoration_cpu.rs"]
pub(crate) mod text_decoration_cpu;
#[path = "render/text_ink_center.rs"]
pub(crate) mod text_ink_center;
// Pure (token, ordinal) matcher for REQ-360 reflow; paint interpolation is
// not wired up yet, so the module currently serves the algorithm + its pins.
#[path = "text_reflow.rs"]
pub(crate) mod text_reflow;

#[path = "render/table.rs"]
pub(crate) mod table;
pub(crate) use table::{collect_table_focus_paths, paint_table_cell_focus_ring};

#[path = "render/menu.rs"]
pub(super) mod menu;

#[path = "render/color.rs"]
pub(crate) mod color;
pub(crate) use color::{hsv_to_rgb, rgb_to_hsv};

#[path = "render/drop_preview.rs"]
pub(super) mod drop_preview;
pub(super) use drop_preview::paint_drop_preview;

#[path = "render/diagnostics.rs"]
pub(crate) mod diagnostics;

#[path = "render/sdf.rs"]
pub(crate) mod sdf;

#[path = "render/concentric.rs"]
pub(crate) mod concentric;

#[path = "render/squircle.rs"]
pub(crate) mod squircle;

#[path = "render/refraction.rs"]
pub(crate) mod refraction;

#[path = "render/dither.rs"]
pub(crate) mod dither;

// Pure CPU reference noise math for REQ-453 (shaders/materials). The WGSL
// port is pending, so only tests consume this today.
#[path = "render/noise.rs"]
pub(crate) mod noise;

// Pure CPU inner-shadow parameter math for REQ-449; `shadow_paint` is the
// Vello adapter that consumes it.
#[path = "render/inner_shadow.rs"]
pub(crate) mod inner_shadow;

#[path = "render/shadow_paint.rs"]
pub(super) mod shadow_paint;

// Pure CPU gradient alpha-mask math for REQ-443 (scroll-edge fade). The Vello
// clip/paint wiring is pending, so only tests consume this today.
#[path = "render/alpha_mask.rs"]
pub(crate) mod alpha_mask;

#[path = "render/button.rs"]
pub(super) mod button;
#[path = "render/controls_palette.rs"]
pub(super) mod controls_palette;
#[path = "render/diff.rs"]
pub(super) mod diff;
#[path = "render/drag_value.rs"]
pub(super) mod drag_value;
#[path = "render/images.rs"]
pub(super) mod images;
#[path = "render/indicators.rs"]
pub(super) mod indicators;
#[path = "render/input_controls.rs"]
pub(super) mod input_controls;
#[path = "render/input_controls_preedit.rs"]
pub(super) mod input_controls_preedit;
#[path = "render/input_controls_switch.rs"]
pub(super) mod input_controls_switch;
#[path = "render/leading_icon.rs"]
pub(super) mod leading_icon;
#[path = "render/pickers.rs"]
pub(super) mod pickers;
#[path = "render/scroll.rs"]
pub(super) mod scroll;
#[path = "render/stacks.rs"]
pub(super) mod stacks;
#[path = "render/text_leaf.rs"]
pub(super) mod text_leaf;
#[path = "render/viewport_containers.rs"]
pub(super) mod viewport_containers;

impl WidgetRenderer {
    /// Push the inspector/a11y record for a painted node. Shared by every
    /// paint path so AccessibleHitArea (an early-paint shortcut) and the
    /// generic uncached path record identical metadata.
    fn record_inspector_node(
        &mut self,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
    ) {
        if !(self.inspector_enabled || self.accessibility_enabled) {
            return;
        }
        let (clip_left, clip_top, clip_right, clip_bottom) = self.active_clips.iter().fold(
            (x, y, x + bounds.size.width, y + bounds.size.height),
            |rect, clip| {
                (
                    rect.0.max(clip.x),
                    rect.1.max(clip.y),
                    rect.2.min(clip.x + clip.width),
                    rect.3.min(clip.y + clip.height),
                )
            },
        );
        let clip_width = (clip_right - clip_left).max(0.0);
        let clip_height = (clip_bottom - clip_top).max(0.0);
        let corners = [
            (f64::from(x), f64::from(y)),
            (f64::from(x + bounds.size.width), f64::from(y)),
            (f64::from(x), f64::from(y + bounds.size.height)),
            (
                f64::from(x + bounds.size.width),
                f64::from(y + bounds.size.height),
            ),
        ];
        let transformed = corners.map(|(corner_x, corner_y)| {
            let mapped = self.paint_transform * vello::kurbo::Point::new(corner_x, corner_y);
            (mapped.x as f32, mapped.y as f32)
        });
        let paint_left = transformed
            .iter()
            .map(|point| point.0)
            .fold(f32::INFINITY, f32::min);
        let paint_top = transformed
            .iter()
            .map(|point| point.1)
            .fold(f32::INFINITY, f32::min);
        let paint_right = transformed
            .iter()
            .map(|point| point.0)
            .fold(f32::NEG_INFINITY, f32::max);
        let paint_bottom = transformed
            .iter()
            .map(|point| point.1)
            .fold(f32::NEG_INFINITY, f32::max);
        self.inspector_nodes.push(super::InspectorNodeBounds {
            id: node.id,
            identity: node.identity.clone(),
            kind: inspector_kind_name(&node.kind),
            label: inspector_node_label(node),
            layout: inspector_layout_summary(&node.kind),
            accessibility: node.accessibility.as_ref().and_then(|properties| {
                let values = [
                    properties.role.map(|role| format!("role: {role:?}")),
                    properties.name.as_ref().map(|name| format!("name: {name}")),
                    properties
                        .description
                        .as_ref()
                        .map(|description| format!("description: {description}")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
                (!values.is_empty()).then(|| values.join("  ·  "))
            }),
            depth: node.identity.segments.len().saturating_sub(1),
            x,
            y,
            width: bounds.size.width,
            height: bounds.size.height,
            paint_x: paint_left,
            paint_y: paint_top,
            paint_width: paint_right - paint_left,
            paint_height: paint_bottom - paint_top,
            clip_x: clip_left,
            clip_y: clip_top,
            clip_width,
            clip_height,
            is_clipped: clip_left > x
                || clip_top > y
                || clip_right < x + bounds.size.width
                || clip_bottom < y + bounds.size.height,
            clips: self.active_clips.clone(),
        });
    }
}
